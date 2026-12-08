//! Stage 06, discovery: what Roblox is serving, and the budget it takes to ask.
//!
//! Four facts shape this module, all measured on 2026-11-18 rather than assumed:
//!
//! - The home feed is `POST discovery-api/omni-recommendation` with the session
//!   cookie. It answers six sorts and about 250 KB, and **each item is only an
//!   id**: no name, no thumbnail, no player count. A grid therefore costs one
//!   feed call plus one hydration call per fifty ids.
//! - `games?universeIds=` refuses 100 ids with `400 Too many universe IDs were
//!   requested.` and accepts 50, so the cap is a constant here, not a guess.
//! - Search is the tightest budget on the whole surface: `search-api/omni-search`
//!   answers `x-ratelimit-limit: 4, 4;w=1`, four calls a minute. A search box
//!   that queries per keystroke spends that in one word.
//! - Thumbnails are effectively free by comparison (1500 a minute for game icons,
//!   500 for headshots), so the grid may be as visual as it likes.
//!
//! So there are two budgets and one cache, and nothing here issues a request that
//! the budget has not paid for. A refused call is a named error with the reason,
//! never a silent empty grid that reads as "Roblox has no games".

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{FailureCode, LaunchError};
use crate::http;

const FEED: &str = "https://apis.roblox.com/discovery-api/omni-recommendation";
const SEARCH: &str = "https://apis.roblox.com/search-api/omni-search";
const GAMES: &str = "https://games.roblox.com/v1/games?universeIds=";
const ICONS: &str = "https://thumbnails.roblox.com/v1/games/icons?universeIds=";
const HEADS: &str = "https://thumbnails.roblox.com/v1/users/avatar-headshot?userIds=";
const SITE: &str = "https://www.roblox.com";

/// Measured: 50 is accepted, 100 answers `Too many universe IDs were requested`.
const GAMES_PER_CALL: usize = 50;
/// How many ids one section of the feed is allowed to show.
const PER_SECTION: usize = 20;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|seconds| seconds.as_secs())
        .unwrap_or(0)
}

// ---- the budget ----

/// The endpoint classes, each with its own published ceiling per minute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Class {
    Feed,
    /// The shelf catalogue behind Home and the charts. Measured 2026-12-07:
    /// `x-ratelimit-limit: 120, 120;w=60`, and it answers without a session.
    Explore,
    /// A game's badges and their icons. Measured 2026-12-07 on both hosts:
    /// `x-ratelimit-limit: 100, 100;w=60`, anonymously. `limit` only accepts
    /// 10, 25, 50 or 100, so twenty-five is the shape a page can ask for.
    Badges,
    Search,
    Games,
    Servers,
    /// The private servers one account owns for a place, and whether the game
    /// allows them. Measured 2026-12-07 from the 401: `x-ratelimit-limit: 9, 9;w=60`,
    /// the tightest ceiling in the app, which is why this sits behind its own tab.
    Private,
    Thumbs,
    Library,
    Friends,
    Presence,
    Users,
}

impl Class {
    /// `x-ratelimit-limit`, measured. The window on all four is 60 seconds.
    fn per_minute(self) -> usize {
        match self {
            Class::Feed => 30,
            Class::Explore => 120,
            Class::Badges => 100,
            Class::Search => 4,
            Class::Games => 60,
            // Measured: the public server list is the most expensive call on the
            // surface, three a minute. A page that fetches it on mount spends the
            // minute before anyone asks for it.
            Class::Servers => 3,
            Class::Private => 9,
            Class::Thumbs => 500,
            // Measured on `favorite/games`: `x-ratelimit-limit: 200, 200;w=60`.
            Class::Library => 200,
            // Measured on `friends`: `x-ratelimit-limit: 20, 20;w=60, 20;w=60`. The
            // tightest budget in the app, tighter than search, which is why the friend
            // list is cached for two minutes and only presence is asked again.
            Class::Friends => 20,
            // Measured on `presence/users`: `60, 60;w=60, 100;w=60`.
            Class::Presence => 60,
            // Measured on `users` (POST, the name hydrator): `100, 1000;w=1`.
            Class::Users => 600,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Class::Feed => "the home feed",
            Class::Explore => "the shelf catalogue",
            Class::Badges => "badges",
            Class::Search => "search",
            Class::Games => "game details",
            Class::Servers => "the server list",
            Class::Private => "private servers",
            Class::Thumbs => "thumbnails",
            Class::Library => "your favourites",
            Class::Friends => "your friend list",
            Class::Presence => "presence",
            Class::Users => "names",
        }
    }
}

/// A sliding-minute allowance per class.
///
/// Keyed per class rather than per host on purpose: `games.roblox.com` serves both
/// a 60 a minute call and a 3 a minute one, and one host-wide bucket would throttle
/// the cheap call to the expensive one's ceiling.
#[derive(Default)]
pub struct Budget {
    calls: Mutex<HashMap<Class, Vec<Instant>>>,
}

impl Budget {
    /// Spends one allowance, or explains why not. The refusal is local and costs
    /// nothing: it is what keeps a rate-limited endpoint from being hammered into
    /// a longer ban.
    pub(crate) fn spend(&self, class: Class) -> Result<(), LaunchError> {
        let window = Duration::from_secs(60);
        let mut guard = self.calls.lock().map_err(|_| {
            LaunchError::new(FailureCode::Internal, "The request budget was poisoned.")
        })?;
        let list = guard.entry(class).or_default();
        list.retain(|at| at.elapsed() < window);

        if list.len() >= class.per_minute() {
            let oldest = list.first().copied().unwrap_or_else(Instant::now);
            let wait = window.saturating_sub(oldest.elapsed()).as_secs().max(1);
            return Err(LaunchError::new(
                FailureCode::TicketThrottled,
                format!(
                    "{} allows {} requests a minute and that is spent. About {} seconds to go.",
                    class.name(),
                    class.per_minute(),
                    wait
                ),
            )
            .with_action("Wait a moment"));
        }

        list.push(Instant::now());
        Ok(())
    }

    /// What the budget looks like right now, for a screen that wants to say so.
    pub fn head_room(&self, classes: &[Class]) -> Vec<(String, usize, usize)> {
        let window = Duration::from_secs(60);
        let guard = self.calls.lock().ok();
        classes
            .iter()
            .map(|class| {
                let used = guard
                    .as_ref()
                    .and_then(|map| map.get(class))
                    .map(|list| list.iter().filter(|at| at.elapsed() < window).count())
                    .unwrap_or(0);
                (class.name().to_string(), used, class.per_minute())
            })
            .collect()
    }
}

// ---- the cache ----

/// Answers kept for a few minutes, keyed by the request that produced them.
///
/// The feed is 250 KB and changes slowly; search at four calls a minute cannot be
/// asked twice for the same word. Caching is what makes the budget survivable
/// rather than a decoration.
#[derive(Default)]
pub struct Cache {
    entries: Mutex<HashMap<String, (Instant, String)>>,
}

impl Cache {
    pub(crate) fn get(&self, key: &str) -> Option<String> {
        let guard = self.entries.lock().ok()?;
        let (expires, value) = guard.get(key)?;
        if expires.elapsed() > Duration::ZERO {
            return None;
        }
        Some(value.clone())
    }

    pub(crate) fn put(&self, key: &str, value: &str, ttl: Duration) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.insert(key.to_string(), (Instant::now() + ttl, value.to_string()));
        }
    }
}

// ---- the shapes on the wire ----

#[derive(Deserialize)]
struct RawFeed {
    #[serde(default)]
    sorts: Vec<RawSort>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSort {
    #[serde(default)]
    topic: Option<String>,
    #[serde(default)]
    treatment_type: Option<String>,
    #[serde(default)]
    recommendation_list: Option<Vec<RawItem>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawItem {
    #[serde(default)]
    content_type: Option<String>,
    #[serde(default)]
    content_id: Option<u64>,
}

#[derive(Deserialize)]
struct RawGames {
    #[serde(default)]
    data: Vec<RawGame>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct RawGame {
    id: u64,
    #[serde(default)]
    root_place_id: Option<u64>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    playing: u64,
    #[serde(default)]
    creator: Option<RawCreator>,
    /// Present and non-zero only for paid access. `games?universeIds=` carries it.
    #[serde(default)]
    price: Option<u64>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct RawCreator {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct RawThumbs {
    #[serde(default)]
    data: Vec<RawThumb>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawThumb {
    target_id: u64,
    #[serde(default)]
    image_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSearch {
    #[serde(default)]
    search_results: Vec<RawGroup>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawGroup {
    #[serde(default)]
    contents: Vec<RawResult>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawResult {
    #[serde(default)]
    universe_id: Option<u64>,
    #[serde(default)]
    root_place_id: Option<u64>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    player_count: Option<u64>,
    #[serde(default)]
    creator_name: Option<String>,
    #[serde(default)]
    content_id: Option<u64>,
    #[serde(default)]
    has_verified_badge: bool,
}

#[derive(Deserialize)]
struct RawOne {
    #[serde(default)]
    data: Vec<RawDetail>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDetail {
    id: u64,
    #[serde(default)]
    price: Option<u64>,
    #[serde(default)]
    root_place_id: Option<u64>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    creator: Option<RawCreator>,
    #[serde(default)]
    playing: u64,
    #[serde(default)]
    visits: u64,
    #[serde(default)]
    max_players: u64,
    #[serde(default)]
    genre: String,
    #[serde(default)]
    created: String,
    #[serde(default)]
    updated: String,
}

#[derive(Deserialize)]
struct RawVotes {
    #[serde(default)]
    data: Vec<RawVote>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawVote {
    #[serde(default)]
    up_votes: u64,
    #[serde(default)]
    down_votes: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawServers {
    #[serde(default)]
    data: Vec<RawServer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawServer {
    #[serde(default)]
    id: String,
    #[serde(default)]
    playing: u32,
    #[serde(default)]
    max_players: u32,
    #[serde(default)]
    ping: u32,
    #[serde(default)]
    fps: f32,
}

// ---- the shapes on screen ----

/// What hydration adds to an id: the words and numbers the tile needs.
#[derive(Debug, Clone)]
struct Detail {
    name: String,
    creator: String,
    place: u64,
    players: u64,
    price: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameCard {
    pub universe: u64,
    pub place: u64,
    pub name: String,
    pub players: u64,
    pub creator: String,
    pub icon: Option<String>,
    /// Paid access in Robux. `None` or zero is free, which most of them are.
    pub price: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub topic: String,
    pub treatment: String,
    pub games: Vec<GameCard>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Feed {
    pub sections: Vec<Section>,
    pub fetched: u64,
    /// True when the answer came from the cache, which the screen says rather
    /// than pretending it is live.
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub user: u64,
    pub name: String,
    pub display: String,
    pub verified: bool,
    pub headshot: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDetail {
    pub universe: u64,
    pub place: u64,
    pub name: String,
    pub creator: String,
    pub description: String,
    pub players: u64,
    pub visits: u64,
    pub max_players: u64,
    pub genre: String,
    pub created: String,
    pub updated: String,
    pub up_votes: u64,
    pub down_votes: u64,
    pub icon: Option<String>,
    /// Paid access in Robux, when the game has one.
    pub price: Option<u64>,
    /// Roblox's own count for the star. Anonymous, and absent when the count call
    /// failed: a zero from a failure must not be printed as a zero the game earned.
    #[serde(default)]
    pub favourites: Option<u64>,
    pub fetched: u64,
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    /// The instance id a launch needs, handed to `roblox://…&gameInstanceId=`.
    pub id: String,
    pub playing: u32,
    pub max_players: u32,
    pub ping: u32,
    pub fps: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Servers {
    pub place: u64,
    pub list: Vec<Server>,
    pub fetched: u64,
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Search {
    pub games: Vec<GameCard>,
    pub people: Vec<Person>,
    pub fetched: u64,
    pub cached: bool,
}

// ---- calls ----

fn session_error(answer: &http::Answer) -> LaunchError {
    LaunchError::new(
        FailureCode::SessionExpired,
        format!(
            "Roblox will not answer without a session: {}. The home feed is the one page that needs one.",
            answer.reason()
        ),
    )
    .with_action("Check the account")
}

fn network_error(e: LaunchError) -> LaunchError {
    LaunchError::new(
        FailureCode::Network,
        format!("Roblox could not be reached for discovery: {}.", e.message),
    )
    .with_action("Retry")
}

/// The shelf catalogue: Home and every chart page, in one paginated list.
///
/// Measured 2026-12-07. It answers with **no session at all**, and unlike the home feed it
/// needs no hydration call: each entry already carries the name, the player count, the
/// votes and the maturity label. Twenty-seven shelves across five pages, seventeen of them
/// the genre charts the website puts on its own chart pages.
const EXPLORE: &str = "https://apis.roblox.com/explore-api/v1/get-sorts";

/// How much of a shelf is kept. Roblox renders about this many before it asks for more,
/// and a hundred icons per row would spend the thumbnail budget on tiles nobody scrolls to.
const PER_SHELF: usize = 24;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelfRow {
    pub id: String,
    pub title: String,
    /// The sentence Roblox writes about the shelf, when it writes one.
    pub info: Option<String>,
    pub treatment: String,
    pub games: Vec<GameCard>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Explore {
    pub shelves: Vec<ShelfRow>,
    /// The token for the next page of shelves, or `None` on the last one.
    pub next: Option<String>,
    pub fetched: u64,
    pub cached: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCatalogue {
    #[serde(default)]
    sorts: Vec<RawShelf>,
    #[serde(default)]
    next_sorts_page_token: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawShelf {
    #[serde(default)]
    sort_id: String,
    #[serde(default)]
    sort_display_name: String,
    #[serde(default)]
    treatment_type: String,
    #[serde(default)]
    topic_layout_data: Option<RawShelfTopic>,
    /// `filters_v5` carries a filter list instead of games, and has no title.
    #[serde(default)]
    games: Vec<RawShelfCard>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawShelfTopic {
    #[serde(default)]
    info_text: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawShelfCard {
    universe_id: u64,
    #[serde(default)]
    root_place_id: Option<u64>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    player_count: u64,
    #[serde(default)]
    is_sponsored: bool,
    #[serde(default)]
    native_ad_data: String,
}

/// One page of the shelf catalogue, with icons, and no sponsored rows.
///
/// A sponsored entry is dropped rather than drawn: this window has no ad slot, and a paid
/// tile that looks like a chart position is the one thing the website does that this app
/// will not. The rows keep their order, so the shelf still means what it says.
pub fn explore(
    budget: &Budget,
    cache: &Cache,
    cursor: Option<&str>,
) -> Result<Explore, LaunchError> {
    let key = format!("explore:{}", cursor.unwrap_or("first"));
    let cached = cache.get(&key).is_some();
    let body = match cache.get(&key) {
        Some(body) => body,
        None => {
            budget.spend(Class::Explore)?;
            let mut url = format!("{EXPLORE}?sessionId={}", uuid_like());
            if let Some(cursor) = cursor {
                url.push_str("&sortsPageToken=");
                url.push_str(&urlencode(cursor));
            }
            let answer = http::get(&url).map_err(network_error)?;
            if !answer.ok() {
                return Err(LaunchError::new(
                    FailureCode::Network,
                    format!("The shelf catalogue answered {}.", answer.status),
                )
                .with_action("Retry"));
            }
            // Three minutes: the charts move in hours, and every page of the catalogue
            // costs one of the hundred and twenty calls a minute it allows.
            cache.put(&key, &answer.body, Duration::from_secs(180));
            answer.body
        }
    };

    let raw: RawCatalogue = serde_json::from_str(&body).map_err(|e| {
        LaunchError::new(
            FailureCode::Internal,
            format!("The shelf catalogue was not the shape it documents: {e}."),
        )
    })?;

    let mut shelves: Vec<ShelfRow> = Vec::new();
    let mut wanted: Vec<u64> = Vec::new();
    let mut sponsored = 0usize;

    for sort in raw.sorts {
        if sort.games.is_empty() {
            // `filters_v5` and the music shelves: a filter list, or no games yet.
            continue;
        }
        let mut games = Vec::new();
        for card in sort.games {
            if card.is_sponsored || !card.native_ad_data.trim().is_empty() {
                sponsored += 1;
                continue;
            }
            if games.len() >= PER_SHELF {
                break;
            }
            if !wanted.contains(&card.universe_id) {
                wanted.push(card.universe_id);
            }
            games.push(GameCard {
                universe: card.universe_id,
                place: card.root_place_id.unwrap_or(card.universe_id),
                name: card.name,
                players: card.player_count,
                // The catalogue does not carry a creator name. The game page reads it.
                creator: String::new(),
                icon: None,
                price: None,
            });
        }
        if games.is_empty() {
            continue;
        }
        shelves.push(ShelfRow {
            id: sort.sort_id,
            title: sort.sort_display_name,
            info: sort
                .topic_layout_data
                .and_then(|topic| topic.info_text)
                .filter(|text| !text.trim().is_empty()),
            treatment: sort.treatment_type,
            games,
        });
    }

    let images = icons(budget, cache, &wanted).unwrap_or_default();
    for shelf in &mut shelves {
        for card in &mut shelf.games {
            card.icon = images.get(&card.universe).cloned();
        }
    }

    Ok(Explore {
        next: raw.next_sorts_page_token.filter(|token| !token.is_empty()),
        fetched: now(),
        cached,
        note: (sponsored > 0).then(|| {
            format!(
                "{sponsored} sponsored {} left out of these shelves.",
                if sponsored == 1 {
                    "tile was"
                } else {
                    "tiles were"
                },
            )
        }),
        shelves,
    })
}

/// The feed, hydrated: sections of game cards with names and icons.
pub fn home(budget: &Budget, cache: &Cache, cookie: Option<&str>) -> Result<Feed, LaunchError> {
    let Some(cookie) = cookie else {
        return Err(LaunchError::new(
            FailureCode::SessionExpired,
            "The home feed is built for the signed-in account, and this machine has none.",
        )
        .with_action("Add an account"));
    };

    let cached = cache.get("feed").is_some();
    let body = match cache.get("feed") {
        Some(body) => body,
        None => {
            budget.spend(Class::Feed)?;
            let header = format!(".ROBLOSECURITY={cookie}");
            let request = serde_json::json!({
                "pageToken": "",
                "sessionId": uuid_like(),
                "device": "computer",
            });
            let answer = http::post_json(
                FEED,
                &request.to_string(),
                &[("Cookie", header.as_str()), ("Referer", SITE)],
            )
            .map_err(network_error)?;

            if !answer.ok() {
                return Err(session_error(&answer));
            }
            cache.put("feed", &answer.body, Duration::from_secs(120));
            answer.body
        }
    };

    let raw: RawFeed = serde_json::from_str(&body).map_err(|e| {
        LaunchError::new(
            FailureCode::Internal,
            format!("The home feed was not the shape Roblox documents: {e}."),
        )
    })?;

    // Collect the ids per section, in order, without asking for more than the
    // screen will show.
    let mut wanted: Vec<u64> = Vec::new();
    let mut sections: Vec<Section> = Vec::new();
    for sort in raw.sorts {
        let Some(topic) = sort.topic.filter(|topic| !topic.trim().is_empty()) else {
            continue;
        };
        let ids: Vec<u64> = sort
            .recommendation_list
            .unwrap_or_default()
            .into_iter()
            .filter(|item| item.content_type.as_deref() == Some("Game"))
            .filter_map(|item| item.content_id)
            .take(PER_SECTION)
            .collect();
        if ids.is_empty() {
            continue;
        }
        for id in &ids {
            if !wanted.contains(id) {
                wanted.push(*id);
            }
        }
        sections.push(Section {
            topic,
            treatment: sort.treatment_type.unwrap_or_default(),
            games: ids
                .into_iter()
                .map(|universe| GameCard {
                    universe,
                    place: universe,
                    name: String::new(),
                    players: 0,
                    creator: String::new(),
                    icon: None,
                    price: None,
                })
                .collect(),
        });
    }

    // One hydration call per fifty ids, and the icons in parallel with it.
    let details = hydrate(budget, cache, &wanted, Some(cookie))?;
    let icons = icons(budget, cache, &wanted)?;

    for section in &mut sections {
        for card in &mut section.games {
            if let Some(found) = details.get(&card.universe) {
                card.name = found.name.clone();
                card.creator = found.creator.clone();
                card.place = found.place;
                card.players = found.players;
                card.price = found.price;
            }
            card.icon = icons.get(&card.universe).cloned();
        }
    }

    Ok(Feed {
        sections,
        fetched: now(),
        cached,
    })
}

/// Names, player counts and creators for a list of universe ids.
fn hydrate(
    budget: &Budget,
    cache: &Cache,
    ids: &[u64],
    cookie: Option<&str>,
) -> Result<BTreeMap<u64, Detail>, LaunchError> {
    let mut out = BTreeMap::new();
    let mut missing: Vec<u64> = Vec::new();

    for id in ids {
        match cache.get(&format!("game:{id}")) {
            Some(body) => {
                if let Ok(game) = serde_json::from_str::<RawGame>(&body) {
                    out.insert(*id, detail_of(&game));
                }
            }
            None => missing.push(*id),
        }
    }

    for chunk in missing.chunks(GAMES_PER_CALL) {
        budget.spend(Class::Games)?;
        let url = format!(
            "{GAMES}{}",
            chunk
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(",")
        );
        let mut request = http::agent(Duration::from_secs(15)).get(&url);
        if let Some(cookie) = cookie {
            request = request.header("Cookie", &format!(".ROBLOSECURITY={cookie}"));
        }
        let answer = request.call().map_err(|e| {
            LaunchError::new(
                FailureCode::Network,
                format!("Game details could not be read: {e}."),
            )
        })?;
        let status = answer.status().as_u16();
        let body = answer.into_body().read_to_string().unwrap_or_default();
        if status >= 400 {
            return Err(LaunchError::new(
                FailureCode::Network,
                format!("Game details answered {status}: {body:.160}"),
            )
            .with_action("Retry"));
        }
        let parsed: RawGames = serde_json::from_str(&body).map_err(|e| {
            LaunchError::new(
                FailureCode::Internal,
                format!("Game details were not the documented shape: {e}."),
            )
        })?;
        for game in parsed.data {
            cache.put(
                &format!("game:{}", game.id),
                &serde_json::to_string(&game).unwrap_or_default(),
                Duration::from_secs(300),
            );
            out.insert(game.id, detail_of(&game));
        }
    }

    Ok(out)
}

fn detail_of(game: &RawGame) -> Detail {
    Detail {
        name: game.name.clone(),
        creator: game
            .creator
            .as_ref()
            .map(|c| c.name.clone())
            .unwrap_or_default(),
        place: game.root_place_id.unwrap_or(game.id),
        players: game.playing,
        price: game.price.filter(|price| *price > 0),
    }
}

/// The wide art behind a game.
///
/// Every icon is a square, and a spotlight built from a stretched square is a blur, not a
/// picture. Roblox renders each game page at sixteen by nine and serves it anonymously, so
/// the one place with room for key art asks for it once and keeps it for an hour.
const HEROES: &str = "https://thumbnails.roblox.com/v1/games/multiget/thumbnails";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawHeroes {
    #[serde(default)]
    data: Vec<RawHero>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawHero {
    #[serde(default)]
    thumbnails: Vec<RawHeroShot>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawHeroShot {
    #[serde(default)]
    state: String,
    #[serde(default)]
    image_url: String,
}

/// The first finished screenshot for a universe, or nothing.
///
/// A game with no rendered art is not a failure: the caller falls back to the icon, and
/// every square in the catalogue has one of those.
pub fn hero(budget: &Budget, cache: &Cache, universe: u64) -> Option<String> {
    let key = format!("hero:{universe}");
    if let Some(url) = cache.get(&key) {
        return Some(url);
    }

    budget.spend(Class::Thumbs).ok()?;
    let url = format!(
        "{HEROES}?universeIds={universe}&size=768x432&format=Png&isCircular=false&countPerUniverse=1"
    );
    let answer = http::get(&url).ok()?;
    if !answer.ok() {
        return None;
    }

    let parsed: RawHeroes = serde_json::from_str(&answer.body).ok()?;
    let shot = parsed
        .data
        .first()?
        .thumbnails
        .first()
        .filter(|shot| shot.state == "Completed" && !shot.image_url.is_empty())?;

    cache.put(&key, &shot.image_url, Duration::from_secs(3600));
    Some(shot.image_url.clone())
}

/// Icons are cheap (1500 a minute), so they are not cached per section, only per id.
pub(crate) fn icons(
    budget: &Budget,
    cache: &Cache,
    ids: &[u64],
) -> Result<BTreeMap<u64, String>, LaunchError> {
    let mut out = BTreeMap::new();
    let mut missing = Vec::new();
    for id in ids {
        match cache.get(&format!("icon:{id}")) {
            Some(url) => {
                out.insert(*id, url);
            }
            None => missing.push(*id),
        }
    }
    if missing.is_empty() {
        return Ok(out);
    }

    // A hundred ids per call: the service refuses more, and one shelf stack can easily
    // want several hundred. Chunking is what keeps a full catalogue page from being a
    // single malformed URL.
    for chunk in missing.chunks(PER_CALL_ICONS) {
        budget.spend(Class::Thumbs)?;
        let url = format!(
            "{ICONS}{}&size=150x150&format=Png&isCircular=false",
            chunk
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(",")
        );
        let Ok(answer) = http::get(&url) else {
            break;
        };
        if !answer.ok() {
            // A missing icon is not a failed page: the tile draws without it and the
            // grid keeps its shape.
            break;
        }
        icons_into(&answer.body, cache, &mut out);
    }

    Ok(out)
}

/// How many ids one icon call takes. Measured: 100 are accepted, and four of a hundred
/// can come back empty for games whose icon was never rendered.
const PER_CALL_ICONS: usize = 100;

fn icons_into(body: &str, cache: &Cache, out: &mut BTreeMap<u64, String>) {
    let Ok(parsed) = serde_json::from_str::<RawThumbs>(body) else {
        return;
    };
    for thumb in parsed.data {
        if thumb.image_url.is_empty() {
            continue;
        }
        cache.put(
            &format!("icon:{}", thumb.target_id),
            &thumb.image_url,
            Duration::from_secs(600),
        );
        out.insert(thumb.target_id, thumb.image_url);
    }
}

/// Games and people for one query. One call, because the budget is four a minute.
pub fn search(
    budget: &Budget,
    cache: &Cache,
    cookie: Option<&str>,
    term: &str,
    people: bool,
) -> Result<Search, LaunchError> {
    let term = term.trim();
    if term.len() < 2 {
        return Err(LaunchError::new(
            FailureCode::NotFound,
            "Type at least two characters, and search spends one of four calls a minute.",
        ));
    }

    let key = format!("search:{people}:{}", term.to_lowercase());
    let cached = cache.get(&key).is_some();

    let body = match cache.get(&key) {
        Some(body) => body,
        None => {
            budget.spend(Class::Search)?;
            let url = format!(
                "{SEARCH}?searchQuery={}&pageToken=&sessionId={}&verticalType={}",
                urlencode(term),
                uuid_like(),
                if people { "user" } else { "game" }
            );
            let mut request = http::agent(Duration::from_secs(15)).get(&url);
            if let Some(cookie) = cookie {
                request = request.header("Cookie", &format!(".ROBLOSECURITY={cookie}"));
            }
            request = request.header("Referer", SITE);
            let answer = request.call().map_err(|e| {
                LaunchError::new(
                    FailureCode::Network,
                    format!("Search could not be reached: {e}."),
                )
            })?;
            let status = answer.status().as_u16();
            let body = answer.into_body().read_to_string().unwrap_or_default();
            if status == 429 {
                return Err(LaunchError::new(
                    FailureCode::TicketThrottled,
                    "Roblox is rate limiting search for this machine. It allows four calls a minute.",
                )
                .with_action("Wait a moment"));
            }
            if status >= 400 {
                return Err(LaunchError::new(
                    FailureCode::Network,
                    format!("Search answered {status}: {body:.160}"),
                ));
            }
            cache.put(&key, &body, Duration::from_secs(180));
            body
        }
    };

    let raw: RawSearch = serde_json::from_str(&body).map_err(|e| {
        LaunchError::new(
            FailureCode::Internal,
            format!("Search was not the documented shape: {e}."),
        )
    })?;

    let results: Vec<RawResult> = raw
        .search_results
        .into_iter()
        .flat_map(|group| group.contents)
        .collect();

    if people {
        let ids: Vec<u64> = results.iter().filter_map(|r| r.content_id).collect();
        let heads = headshots(budget, cache, &ids).unwrap_or_default();
        let people: Vec<Person> = results
            .into_iter()
            .filter_map(|r| {
                let user = r.content_id?;
                Some(Person {
                    user,
                    name: r.username.unwrap_or_default(),
                    display: r.display_name.unwrap_or_default(),
                    verified: r.has_verified_badge,
                    headshot: heads.get(&user).cloned(),
                })
            })
            .collect();
        return Ok(Search {
            games: Vec::new(),
            people,
            fetched: now(),
            cached,
        });
    }

    let mut games: Vec<GameCard> = results
        .into_iter()
        .filter_map(|r| {
            let universe = r.universe_id?;
            Some(GameCard {
                universe,
                place: r.root_place_id.unwrap_or(universe),
                name: r.name,
                players: r.player_count.unwrap_or(0),
                creator: r.creator_name.unwrap_or_default(),
                icon: None,
                price: None,
            })
        })
        .collect();

    let ids: Vec<u64> = games.iter().map(|game| game.universe).collect();
    let icons = icons(budget, cache, &ids).unwrap_or_default();

    // A search result is a card too, and a paid game has to say so here as well: this is
    // where a person looks for a game they heard about by name, and finding out about the
    // price after the client opens is the exact thing this build is stopping.
    let details = hydrate(budget, cache, &ids, cookie).unwrap_or_default();

    for game in &mut games {
        game.icon = icons.get(&game.universe).cloned();
        if let Some(found) = details.get(&game.universe) {
            game.price = found.price;
        }
    }

    Ok(Search {
        games,
        people: Vec::new(),
        fetched: now(),
        cached,
    })
}

/// One game, with the numbers a detail page needs.
///
/// Two calls: the game payload (60 a minute) and votes (200). Both are cached for
/// five minutes, because a detail page is a place people go back to.
pub fn game(
    budget: &Budget,
    cache: &Cache,
    cookie: Option<&str>,
    universe: u64,
) -> Result<GameDetail, LaunchError> {
    let key = format!("detail:{universe}");
    let cached = cache.get(&key).is_some();

    if let Some(body) = cache.get(&key) {
        if let Ok(detail) = serde_json::from_str::<GameDetail>(&body) {
            return Ok(GameDetail { cached, ..detail });
        }
    }

    budget.spend(Class::Games)?;
    let mut request = http::agent(Duration::from_secs(15)).get(&format!("{GAMES}{universe}"));
    if let Some(cookie) = cookie {
        request = request.header("Cookie", &format!(".ROBLOSECURITY={cookie}"));
    }
    let answer = request.call().map_err(|e| {
        LaunchError::new(
            FailureCode::Network,
            format!("That game could not be read: {e}."),
        )
    })?;
    let status = answer.status().as_u16();
    let body = answer.into_body().read_to_string().unwrap_or_default();
    if status >= 400 {
        return Err(LaunchError::new(
            FailureCode::NotFound,
            format!("Roblox answered {status} for that game."),
        )
        .with_action("Back to Home"));
    }

    let parsed: RawOne = serde_json::from_str(&body).map_err(|e| {
        LaunchError::new(
            FailureCode::Internal,
            format!("The game payload was not the documented shape: {e}."),
        )
    })?;
    let Some(raw) = parsed.data.into_iter().next() else {
        return Err(LaunchError::new(
            FailureCode::NotFound,
            "That game id is not one Roblox serves.",
        )
        .with_action("Back to Home"));
    };

    let (up_votes, down_votes) = votes(budget, cache, universe);
    let icons = icons(budget, cache, &[universe]).unwrap_or_default();
    let favourites = favourites_count(budget, cache, universe);

    let detail = GameDetail {
        universe,
        place: raw.root_place_id.unwrap_or(raw.id),
        name: raw.name,
        creator: raw.creator.map(|c| c.name).unwrap_or_default(),
        description: raw.description,
        players: raw.playing,
        visits: raw.visits,
        max_players: raw.max_players,
        genre: raw.genre,
        created: raw.created,
        updated: raw.updated,
        up_votes,
        down_votes,
        icon: icons.get(&universe).cloned(),
        price: raw.price.filter(|price| *price > 0),
        favourites,
        fetched: now(),
        cached,
    };
    cache.put(
        &key,
        &serde_json::to_string(&detail).unwrap_or_default(),
        Duration::from_secs(300),
    );
    Ok(detail)
}

/// Up and down votes. A failure here leaves the game visible with zeros, because
/// a rating is not worth hiding a page over.
fn votes(budget: &Budget, cache: &Cache, universe: u64) -> (u64, u64) {
    let key = format!("votes:{universe}");
    if let Some(body) = cache.get(&key) {
        if let Ok(parsed) = serde_json::from_str::<RawVotes>(&body) {
            if let Some(vote) = parsed.data.into_iter().next() {
                return (vote.up_votes, vote.down_votes);
            }
        }
        return (0, 0);
    }

    if budget.spend(Class::Games).is_err() {
        return (0, 0);
    }
    let Ok(answer) = http::get(&format!(
        "https://games.roblox.com/v1/games/votes?universeIds={universe}"
    )) else {
        return (0, 0);
    };
    if !answer.ok() {
        return (0, 0);
    }
    cache.put(&key, &answer.body, Duration::from_secs(300));
    serde_json::from_str::<RawVotes>(&answer.body)
        .ok()
        .and_then(|parsed| parsed.data.into_iter().next())
        .map(|vote| (vote.up_votes, vote.down_votes))
        .unwrap_or((0, 0))
}

/// The public server list for one place.
///
/// Three calls a minute, so this is never fetched on mount: the page asks when the
/// Servers tab is opened, and the answer is kept for two minutes.
pub fn servers(budget: &Budget, cache: &Cache, place: u64) -> Result<Servers, LaunchError> {
    let key = format!("servers:{place}");
    let cached = cache.get(&key).is_some();

    if let Some(body) = cache.get(&key) {
        if let Ok(list) = serde_json::from_str::<Vec<Server>>(&body) {
            return Ok(Servers {
                place,
                list,
                fetched: now(),
                cached,
            });
        }
    }

    budget.spend(Class::Servers)?;
    let url =
        format!("https://games.roblox.com/v1/games/{place}/servers/Public?limit=10&sortOrder=Desc");
    let answer = http::get(&url)?;
    if !answer.ok() {
        return Err(LaunchError::new(
            FailureCode::NotFound,
            format!(
                "The server list answered {}: {}",
                answer.status,
                answer.reason()
            ),
        )
        .with_action("Try again"));
    }

    let parsed: RawServers = serde_json::from_str(&answer.body).map_err(|e| {
        LaunchError::new(
            FailureCode::Internal,
            format!("The server list was not the documented shape: {e}."),
        )
    })?;

    let list: Vec<Server> = parsed
        .data
        .into_iter()
        .map(|server| Server {
            id: server.id,
            playing: server.playing,
            max_players: server.max_players,
            ping: server.ping,
            fps: server.fps,
        })
        .collect();

    cache.put(
        &key,
        &serde_json::to_string(&list).unwrap_or_default(),
        Duration::from_secs(120),
    );

    Ok(Servers {
        place,
        list,
        fetched: now(),
        cached,
    })
}

fn headshots(
    budget: &Budget,
    cache: &Cache,
    ids: &[u64],
) -> Result<BTreeMap<u64, String>, LaunchError> {
    let mut out = BTreeMap::new();
    let mut missing = Vec::new();
    for id in ids {
        match cache.get(&format!("head:{id}")) {
            Some(url) => {
                out.insert(*id, url);
            }
            None => missing.push(*id),
        }
    }
    if missing.is_empty() {
        return Ok(out);
    }

    for chunk in missing.chunks(GAMES_PER_CALL) {
        budget.spend(Class::Thumbs)?;
        let url = format!(
            "{HEADS}{}&size=150x150&format=Png&isCircular=false",
            chunk
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(",")
        );
        let answer = http::get(&url)?;
        if !answer.ok() {
            continue;
        }
        let Ok(parsed) = serde_json::from_str::<RawThumbs>(&answer.body) else {
            continue;
        };
        for thumb in parsed.data {
            if thumb.image_url.is_empty() {
                continue;
            }
            cache.put(
                &format!("head:{}", thumb.target_id),
                &thumb.image_url,
                Duration::from_secs(600),
            );
            out.insert(thumb.target_id, thumb.image_url);
        }
    }
    Ok(out)
}

/// Percent-encodes a query term. Small on purpose: a dependency for this would be
/// a dependency in the launcher's most sensitive crate.
fn urlencode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// A session id for the discovery endpoints. They want one and do not check it.
fn uuid_like() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        nanos as u32,
        (nanos >> 32) as u16,
        (nanos >> 48) as u16,
        pid as u16,
        (nanos >> 16) as u64 & 0xffff_ffff_ffff
    )
}

// ---- the library ----

/// Roblox's own favourite list for one account.
///
/// Measured on 2026-11-18: `v2/users/{id}/favorite/games` answers an anonymous GET
/// with `x-ratelimit-limit: 200, 200;w=60`, each entry's `id` **is** the universe id
/// (hydrating it through `games?universeIds=` returns the same name), and
/// `rootPlace.id` is the place a launch actually needs. So a page of fifty costs one
/// call plus the hydration and icon calls every grid already makes, and the names
/// arrive even when hydration does not.
const FAVORITES: &str = "https://games.roblox.com/v2/users/";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFavourite {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    root_place: Option<RootPlace>,
}

#[derive(Debug, Clone, Deserialize)]
struct RootPlace {
    id: u64,
}

#[derive(Debug, Clone, Deserialize)]
struct RawFavourites {
    #[serde(default)]
    data: Vec<RawFavourite>,
    #[serde(default, rename = "nextPageCursor")]
    next: Option<String>,
}

/// One page of favourites, in Roblox's own order.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shelf {
    pub games: Vec<GameCard>,
    /// The cursor Roblox gave for the following page, or none on the last one.
    pub next: Option<String>,
    pub fetched: u64,
    pub cached: bool,
    /// Set when the page arrived and something smaller inside it did not, so the
    /// screen can name what is missing instead of drawing a blank tile and letting
    /// it read as a game with no name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Percent-encodes a cursor. The value is opaque base64 that can carry `+`, `/` and
/// `=`, and an unescaped `+` arrives as a space, which Roblox answers with a 400.
fn percent(value: &str) -> String {
    let mut out = String::with_capacity(value.len() * 2);
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Favourites for one account. The page is cached for a couple of minutes because it
/// changes when somebody clicks a star, not when somebody clicks Refresh.
pub fn favorites(
    budget: &Budget,
    cache: &Cache,
    user: u64,
    cursor: Option<&str>,
) -> Result<Shelf, LaunchError> {
    let key = format!("fav:{user}:{}", cursor.unwrap_or("-"));
    let held = cache.get(&key);
    let cached = held.is_some();

    let body = match held {
        Some(body) => body,
        None => {
            budget.spend(Class::Library)?;
            let mut url = format!(
                "{FAVORITES}{user}/favorite/games?accessFilter=Public&limit=50&sortOrder=Desc"
            );
            if let Some(cursor) = cursor {
                url.push_str("&cursor=");
                url.push_str(&percent(cursor));
            }

            let answer = http::agent(Duration::from_secs(15))
                .get(&url)
                .header("Accept", "application/json")
                .call()
                .map_err(|e| {
                    LaunchError::new(
                        FailureCode::Network,
                        format!("Your favourites could not be read: {e}."),
                    )
                    .with_action("Retry")
                })?;

            let status = answer.status().as_u16();
            let body = answer.into_body().read_to_string().unwrap_or_default();
            if status >= 400 {
                return Err(LaunchError::new(
                    FailureCode::Network,
                    format!("The favourite list answered {status}: {body:.160}"),
                )
                .with_action("Retry"));
            }

            cache.put(&key, &body, Duration::from_secs(120));
            body
        }
    };

    let parsed: RawFavourites = serde_json::from_str(&body).map_err(|e| {
        LaunchError::new(
            FailureCode::Internal,
            format!("The favourite list was not the documented shape: {e}."),
        )
    })?;

    let ids: Vec<u64> = parsed.data.iter().map(|favourite| favourite.id).collect();
    let mut note: Option<String> = None;

    let details = match hydrate(budget, cache, &ids, None) {
        Ok(details) => details,
        Err(failure) => {
            note = Some(format!("Player counts are missing: {}", failure.message));
            BTreeMap::new()
        }
    };
    let icons = match icons(budget, cache, &ids) {
        Ok(icons) => icons,
        Err(failure) => {
            note = Some(match note {
                Some(existing) => format!("{existing} Icons are missing too: {}", failure.message),
                None => format!("Icons are missing: {}", failure.message),
            });
            BTreeMap::new()
        }
    };

    let games = parsed
        .data
        .into_iter()
        .map(|favourite| {
            let detail = details.get(&favourite.id);
            GameCard {
                universe: favourite.id,
                place: favourite
                    .root_place
                    .map(|place| place.id)
                    .or_else(|| detail.map(|detail| detail.place))
                    .unwrap_or(favourite.id),
                name: detail
                    .map(|detail| detail.name.clone())
                    .filter(|name| !name.is_empty())
                    .unwrap_or(favourite.name),
                players: detail.map(|detail| detail.players).unwrap_or(0),
                creator: detail
                    .map(|detail| detail.creator.clone())
                    .unwrap_or_default(),
                icon: icons.get(&favourite.id).cloned(),
                price: detail.and_then(|detail| detail.price),
            }
        })
        .collect();

    Ok(Shelf {
        games,
        next: parsed.next,
        fetched: now(),
        cached,
        note,
    })
}

// ---- the rest of a game's page ----

/// A game's badges and their icons.
///
/// Measured 2026-12-07: `badges.roblox.com/v1/universes/{id}/badges` answers
/// anonymously at `100, 100;w=60`, and its `limit` accepts only 10, 25, 50 or 100 —
/// anything else is a 400 naming the allowed values. Twenty-five is one call and
/// fills a strip; the icons are a second call to the thumbnail host, keyed by badge
/// id rather than by image id, and the same hundred a minute covers it.
const BADGES: &str = "https://badges.roblox.com/v1/universes/";
const BADGE_ICONS: &str = "https://thumbnails.roblox.com/v1/badges/icons?badgeIds=";

/// Recommendations. Measured 2026-12-07: this answers `200` with an empty `games`
/// array to anyone without a session, which is why the section is never drawn
/// signed out — an empty row would read as "no games resemble this one".
const RECOMMEND: &str = "https://games.roblox.com/v1/games/recommendations/game/";

/// The servers one account owns, and whether the game offers them at all.
const PRIVATE: &str = "https://games.roblox.com/v1/games/";
const PRIVATE_ON: &str = "https://games.roblox.com/v1/private-servers/enabled-in-universe/";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameBadge {
    pub id: u64,
    pub name: String,
    pub description: String,
    pub icon: Option<String>,
    pub awarded: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Badges {
    pub universe: u64,
    pub list: Vec<GameBadge>,
    /// True when the game has more badges than the strip asked for. A site with a
    /// page per badge list would page; this page says how many it is showing.
    pub more: bool,
    pub fetched: u64,
    pub cached: bool,
}

#[derive(Deserialize)]
struct RawBadges {
    #[serde(default)]
    data: Vec<RawBadge>,
    #[serde(default, rename = "nextPageCursor")]
    next: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawBadge {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    display_description: Option<String>,
    #[serde(default)]
    statistics: Option<RawBadgeStats>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawBadgeStats {
    #[serde(default)]
    awarded_count: u64,
}

/// The badges for one universe, newest first.
pub fn badges(budget: &Budget, cache: &Cache, universe: u64) -> Result<Badges, LaunchError> {
    let key = format!("badges:{universe}");
    let cached = cache.get(&key).is_some();

    if let Some(body) = cache.get(&key) {
        if let Ok(held) = serde_json::from_str::<Badges>(&body) {
            return Ok(Badges { cached, ..held });
        }
    }

    budget.spend(Class::Badges)?;
    let url = format!("{BADGES}{universe}/badges?limit=25&sortOrder=Desc&languageCode=en_us");
    let answer = http::get(&url).map_err(|e| {
        LaunchError::new(
            FailureCode::Network,
            format!("The badge list could not be read: {e}."),
        )
        .with_action("Try again")
    })?;
    if !answer.ok() {
        return Err(LaunchError::new(
            FailureCode::Network,
            format!(
                "The badge list answered {}: {}",
                answer.status,
                answer.reason()
            ),
        )
        .with_action("Try again"));
    }

    let parsed: RawBadges = serde_json::from_str(&answer.body).map_err(|e| {
        LaunchError::new(
            FailureCode::Internal,
            format!("The badge list was not the documented shape: {e}."),
        )
    })?;

    let ids: Vec<u64> = parsed.data.iter().map(|badge| badge.id).collect();
    let icons = badge_icons(budget, cache, &ids).unwrap_or_default();

    let list: Vec<GameBadge> = parsed
        .data
        .into_iter()
        .map(|badge| {
            let name = badge
                .display_name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(badge.name);
            let description = badge
                .display_description
                .filter(|text| !text.trim().is_empty())
                .or(badge.description)
                .unwrap_or_default();
            let awarded = badge
                .statistics
                .map(|statistics| statistics.awarded_count)
                .unwrap_or(0);
            GameBadge {
                icon: icons.get(&badge.id).cloned(),
                id: badge.id,
                name,
                description,
                awarded,
            }
        })
        .collect();

    let answer = Badges {
        universe,
        more: parsed.next.is_some(),
        list,
        fetched: now(),
        cached,
    };
    cache.put(
        &key,
        &serde_json::to_string(&answer).unwrap_or_default(),
        Duration::from_secs(300),
    );
    Ok(answer)
}

/// Badge icons, one call for the whole strip, each URL kept for an hour.
fn badge_icons(
    budget: &Budget,
    cache: &Cache,
    ids: &[u64],
) -> Result<BTreeMap<u64, String>, LaunchError> {
    let mut out = BTreeMap::new();
    let mut missing = Vec::new();
    for id in ids {
        match cache.get(&format!("badgeicon:{id}")) {
            Some(url) => {
                out.insert(*id, url);
            }
            None => missing.push(*id),
        }
    }
    if missing.is_empty() {
        return Ok(out);
    }

    for chunk in missing.chunks(GAMES_PER_CALL) {
        budget.spend(Class::Badges)?;
        let url = format!(
            "{BADGE_ICONS}{}&size=150x150&format=Png",
            chunk
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(",")
        );
        let answer = http::get(&url)?;
        if !answer.ok() {
            continue;
        }
        let Ok(parsed) = serde_json::from_str::<RawThumbs>(&answer.body) else {
            continue;
        };
        for thumb in parsed.data {
            if thumb.image_url.is_empty() {
                continue;
            }
            cache.put(
                &format!("badgeicon:{}", thumb.target_id),
                &thumb.image_url,
                Duration::from_secs(3600),
            );
            out.insert(thumb.target_id, thumb.image_url);
        }
    }
    Ok(out)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFavouriteCount {
    #[serde(default)]
    favorites_count: u64,
}

/// How many accounts have starred this game.
///
/// Unknown rather than zero when the call fails: "0 favourites" is a statement
/// about the game, and a failed request is not entitled to make it.
pub fn favourites_count(budget: &Budget, cache: &Cache, universe: u64) -> Option<u64> {
    let key = format!("favcount:{universe}");
    if let Some(body) = cache.get(&key) {
        return body.parse::<u64>().ok();
    }

    if budget.spend(Class::Games).is_err() {
        return None;
    }
    let Ok(answer) = http::get(&format!("{PRIVATE}{universe}/favorites/count")) else {
        return None;
    };
    if !answer.ok() {
        return None;
    }
    let parsed: RawFavouriteCount = serde_json::from_str(&answer.body).ok()?;
    cache.put(
        &key,
        &parsed.favorites_count.to_string(),
        Duration::from_secs(300),
    );
    Some(parsed.favorites_count)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Similar {
    pub universe: u64,
    pub games: Vec<GameCard>,
    pub fetched: u64,
    pub cached: bool,
}

/// What Roblox recommends after this game.
///
/// The route is `recommendations/game/{universe}` — the one the website itself
/// calls on a game page. It is answerable without a session but empty without one,
/// so the list is filled in only for a signed-in account and the page leaves the
/// section out otherwise. The payload is read for ids alone and hydrated through
/// the same path as every other grid, so a change in its naming cannot blank the
/// row: whatever it calls the id, the name comes from `games?universeIds=`.
pub fn similar(
    budget: &Budget,
    cache: &Cache,
    cookie: Option<&str>,
    universe: u64,
) -> Result<Similar, LaunchError> {
    let key = format!("similar:{universe}");
    let cached = cache.get(&key).is_some();

    if let Some(body) = cache.get(&key) {
        if let Ok(held) = serde_json::from_str::<Similar>(&body) {
            return Ok(Similar { cached, ..held });
        }
    }

    let Some(cookie) = cookie else {
        return Err(LaunchError::new(
            FailureCode::SessionExpired,
            "Recommendations are chosen by the signed-in account, and this machine has none.",
        )
        .with_action("Add an account"));
    };

    budget.spend(Class::Games)?;
    let url = format!("{RECOMMEND}{universe}?maxRows=12");
    let session = format!(".ROBLOSECURITY={cookie}");
    let answer = http::get_with(
        &url,
        &[("Cookie", session.as_str()), ("Accept", "application/json")],
    )?;
    if !answer.ok() {
        return Err(LaunchError::new(
            FailureCode::Network,
            format!(
                "Roblox's recommendations answered {}: {}",
                answer.status,
                answer.reason()
            ),
        )
        .with_action("Try again"));
    }

    let parsed: Value = serde_json::from_str(&answer.body).unwrap_or(Value::Null);
    let mut ids: Vec<u64> = Vec::new();
    for id in parsed
        .get("games")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|game| number_at(game, &["id", "universeId", "universe_id"]))
    {
        if id != universe && !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids.truncate(12);

    let details = hydrate(budget, cache, &ids, Some(cookie)).unwrap_or_default();
    let icons = icons(budget, cache, &ids).unwrap_or_default();

    let games: Vec<GameCard> = ids
        .iter()
        .map(|id| {
            let detail = details.get(id);
            GameCard {
                universe: *id,
                place: detail.map(|detail| detail.place).unwrap_or(*id),
                name: detail.map(|detail| detail.name.clone()).unwrap_or_default(),
                players: detail.map(|detail| detail.players).unwrap_or(0),
                creator: detail
                    .map(|detail| detail.creator.clone())
                    .unwrap_or_default(),
                icon: icons.get(id).cloned(),
                price: detail.and_then(|detail| detail.price),
            }
        })
        .collect();

    let answer = Similar {
        universe,
        games,
        fetched: now(),
        cached,
    };
    cache.put(
        &key,
        &serde_json::to_string(&answer).unwrap_or_default(),
        Duration::from_secs(300),
    );
    Ok(answer)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivateServer {
    pub id: String,
    pub name: Option<String>,
    pub owner: Option<String>,
    pub playing: u64,
    pub max_players: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Privates {
    pub place: u64,
    /// Roblox's own answer to "does this game offer private servers at all".
    /// `None` when the check itself failed, so the page can stay quiet instead of
    /// saying "this game does not" on the strength of a timeout.
    pub enabled: Option<bool>,
    pub list: Vec<PrivateServer>,
    pub fetched: u64,
    pub cached: bool,
}

/// Whether a game offers private servers.
///
/// Measured 2026-12-07: anonymous, `{"privateServersEnabled":false}`, and it is a
/// setting rather than a moving number, so it is kept for an hour. This also saves
/// the tight nine-a-minute list call for games that do not have the feature.
fn private_enabled(budget: &Budget, cache: &Cache, universe: u64) -> Option<bool> {
    let key = format!("pvton:{universe}");
    if let Some(body) = cache.get(&key) {
        return body.parse::<bool>().ok();
    }
    if budget.spend(Class::Private).is_err() {
        return None;
    }
    let Ok(answer) = http::get(&format!("{PRIVATE_ON}{universe}")) else {
        return None;
    };
    if !answer.ok() {
        return None;
    }
    let parsed: Value = serde_json::from_str(&answer.body).ok()?;
    let enabled = parsed.get("privateServersEnabled")?.as_bool()?;
    cache.put(
        &key,
        if enabled { "true" } else { "false" },
        Duration::from_secs(3600),
    );
    Some(enabled)
}

/// The private servers this account owns or can join for a place.
///
/// Nine calls a minute, so the answer is cached for two and a game that does not
/// offer the feature never spends the list call at all. The payload has no
/// published schema beyond `data`, so it is read leniently: every field except the
/// id is allowed to be missing, and an id under any of the three names Roblox has
/// used is enough for a row. A private server can only be joined with the access
/// code its own page carries, so this list informs; it does not launch.
pub fn private_servers(
    budget: &Budget,
    cache: &Cache,
    cookie: Option<&str>,
    universe: u64,
    place: u64,
) -> Result<Privates, LaunchError> {
    let Some(cookie) = cookie else {
        return Err(LaunchError::new(
            FailureCode::SessionExpired,
            "Private servers belong to a signed-in account, and this machine has none.",
        )
        .with_action("Add an account"));
    };

    let key = format!("private:{place}");
    let cached = cache.get(&key).is_some();
    if let Some(body) = cache.get(&key) {
        if let Ok(held) = serde_json::from_str::<Privates>(&body) {
            return Ok(Privates { cached, ..held });
        }
    }

    let enabled = private_enabled(budget, cache, universe);
    if enabled == Some(false) {
        let answer = Privates {
            place,
            enabled,
            list: Vec::new(),
            fetched: now(),
            cached,
        };
        cache.put(
            &key,
            &serde_json::to_string(&answer).unwrap_or_default(),
            Duration::from_secs(120),
        );
        return Ok(answer);
    }

    budget.spend(Class::Private)?;
    let url = format!("{PRIVATE}{place}/private-servers?limit=10&sortOrder=Desc");
    let session = format!(".ROBLOSECURITY={cookie}");
    let answer = http::get_with(
        &url,
        &[("Cookie", session.as_str()), ("Accept", "application/json")],
    )?;
    if !answer.ok() {
        return Err(LaunchError::new(
            FailureCode::Network,
            format!(
                "Your private servers answered {}: {}",
                answer.status,
                answer.reason()
            ),
        )
        .with_action("Try again"));
    }

    let parsed: Value = serde_json::from_str(&answer.body).map_err(|e| {
        LaunchError::new(
            FailureCode::Internal,
            format!("The private server list was not JSON: {e}."),
        )
    })?;
    let list: Vec<PrivateServer> = parsed
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(parse_private)
        .collect();

    let answer = Privates {
        place,
        enabled,
        list,
        fetched: now(),
        cached,
    };
    cache.put(
        &key,
        &serde_json::to_string(&answer).unwrap_or_default(),
        Duration::from_secs(120),
    );
    Ok(answer)
}

/// Whether the signed-in account has starred a game, and the switch that changes it.
///
/// Measured 2026-12-08: `GET /v1/games/{u}/favorites` answers `401` without a session
/// and is the documented "was this game marked favorite for the authenticated user";
/// `POST` on the same route is documented as "favors (or unfavors)" and carries the
/// answer in its body. `DELETE` on that route does not exist (404), so the toggle is
/// one POST with `{"isFavorited": bool}` and the CSRF dance `post_json` already runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Favourite {
    pub universe: u64,
    pub starred: bool,
}

fn favourite_bool(value: &Value) -> Option<bool> {
    for key in ["isFavorited", "favorited", "isFavorite"] {
        if let Some(found) = value.get(key).and_then(Value::as_bool) {
            return Some(found);
        }
    }
    None
}

pub fn favourite_state(
    budget: &Budget,
    cache: &Cache,
    cookie: Option<&str>,
    universe: u64,
) -> Result<Favourite, LaunchError> {
    let Some(cookie) = cookie else {
        return Err(LaunchError::new(
            FailureCode::SessionExpired,
            "The star belongs to a signed-in account, and this machine has none.",
        )
        .with_action("Add an account"));
    };
    let _ = cache;

    budget.spend(Class::Games)?;
    let session = format!(".ROBLOSECURITY={cookie}");
    let answer = http::get_with(
        &format!("{PRIVATE}{universe}/favorites"),
        &[("Cookie", session.as_str()), ("Accept", "application/json")],
    )?;
    if !answer.ok() {
        return Err(LaunchError::new(
            FailureCode::Network,
            format!("The star could not be read: {}", answer.reason()),
        )
        .with_action("Try again"));
    }
    let parsed: Value = serde_json::from_str(&answer.body).unwrap_or(Value::Null);
    let starred = favourite_bool(&parsed).ok_or_else(|| {
        LaunchError::new(
            FailureCode::Internal,
            "The favourite state was not the documented shape.",
        )
    })?;
    Ok(Favourite { universe, starred })
}

pub fn set_favourite(
    budget: &Budget,
    cache: &Cache,
    cookie: Option<&str>,
    universe: u64,
    starred: bool,
) -> Result<Favourite, LaunchError> {
    let Some(cookie) = cookie else {
        return Err(LaunchError::new(
            FailureCode::SessionExpired,
            "The star belongs to a signed-in account, and this machine has none.",
        )
        .with_action("Add an account"));
    };
    let _ = cache;

    budget.spend(Class::Games)?;
    let session = format!(".ROBLOSECURITY={cookie}");
    let body = serde_json::json!({ "isFavorited": starred });
    let answer = http::post_json(
        &format!("{PRIVATE}{universe}/favorites"),
        &body.to_string(),
        &[("Cookie", session.as_str()), ("Referer", SITE)],
    )?;
    if !answer.ok() {
        return Err(LaunchError::new(
            FailureCode::Network,
            format!("Roblox refused the star: {}", answer.reason()),
        )
        .with_action("Try again"));
    }
    Ok(Favourite { universe, starred })
}

fn parse_private(value: &Value) -> Option<PrivateServer> {
    let id = text_at(value, &["id", "vipServerId", "serverId"])?;
    let owner = match value.get("owner") {
        Some(Value::String(name)) => Some(name.clone()),
        Some(Value::Object(owner)) => owner
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string),
        _ => None,
    };
    Some(PrivateServer {
        id,
        name: text_at(value, &["name"])
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty()),
        owner,
        playing: number_at(value, &["playing"]).unwrap_or(0),
        max_players: number_at(value, &["maxPlayers"]).unwrap_or(0),
    })
}

fn text_at(value: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        match value.get(*key) {
            Some(Value::String(text)) if !text.trim().is_empty() => return Some(text.clone()),
            Some(Value::Number(number)) => return Some(number.to_string()),
            _ => {}
        }
    }
    None
}

fn number_at(value: &Value, keys: &[&str]) -> Option<u64> {
    for key in keys {
        if let Some(Value::Number(number)) = value.get(*key) {
            if let Some(number) = number.as_u64() {
                return Some(number);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_refuses_the_fifth_search_in_a_minute() {
        let budget = Budget::default();
        for _ in 0..4 {
            budget.spend(Class::Search).expect("four fit in a minute");
        }
        let refused = budget.spend(Class::Search).expect_err("the fifth does not");
        assert_eq!(refused.code, FailureCode::TicketThrottled);
        assert!(refused.message.contains("four") || refused.message.contains("4"));
    }

    #[test]
    fn a_class_that_was_never_used_reports_full_head_room() {
        let budget = Budget::default();
        let room = budget.head_room(&[Class::Search, Class::Feed]);
        assert_eq!(room[0].1, 0);
        assert_eq!(room[0].2, 4);
        assert_eq!(room[1].2, 30);
    }

    #[test]
    fn the_cache_forgets_what_it_should() {
        let cache = Cache::default();
        assert!(cache.get("k").is_none());
        cache.put("k", "value", Duration::from_secs(60));
        assert_eq!(cache.get("k").as_deref(), Some("value"));
        cache.put("z", "value", Duration::ZERO);
        std::thread::sleep(Duration::from_millis(2));
        assert!(
            cache.get("z").is_none(),
            "a zero ttl means it is already stale"
        );
    }

    #[test]
    fn a_query_is_percent_encoded() {
        assert_eq!(urlencode("tower defense"), "tower%20defense");
        assert_eq!(urlencode("a+b&c"), "a%2Bb%26c");
        assert_eq!(urlencode("Pokémon"), "Pok%C3%A9mon");
    }

    #[test]
    fn the_feed_is_read_for_ids_only() {
        let body = r#"{"sorts":[
            {"topic":"Continue","treatmentType":"Carousel","recommendationList":[
                {"contentType":"Game","contentId":65241},
                {"contentType":"Game","contentId":189707},
                {"contentType":"User","contentId":7}
            ]},
            {"topic":"","recommendationList":[]}
        ]}"#;
        let raw: RawFeed = serde_json::from_str(body).unwrap();
        let first = &raw.sorts[0];
        assert_eq!(first.topic.as_deref(), Some("Continue"));
        let ids: Vec<u64> = first
            .recommendation_list
            .as_ref()
            .unwrap()
            .iter()
            .filter(|item| item.content_type.as_deref() == Some("Game"))
            .filter_map(|item| item.content_id)
            .collect();
        assert_eq!(ids, vec![65241, 189707]);
    }

    #[test]
    fn the_server_list_is_what_a_launch_needs() {
        let body = r#"{"data":[{"id":"b1f3fe94-97fd-4d7a-8942-e09f62e62a91","playing":12,"maxPlayers":30,"ping":42,"fps":59.8}],"nextPageCursor":null}"#;
        let raw: RawServers = serde_json::from_str(body).unwrap();
        assert_eq!(raw.data.len(), 1);
        assert_eq!(raw.data[0].ping, 42);
        assert_eq!(raw.data[0].id, "b1f3fe94-97fd-4d7a-8942-e09f62e62a91");
    }

    #[test]
    fn a_search_group_shape_flattens() {
        let body = r#"{"searchResults":[
            {"contentGroupType":"Game","contents":[{"universeId":1176784616,"rootPlaceId":7,"name":"Tower Defense Simulator","playerCount":12722,"creatorName":"Paradox"}]},
            {"contentGroupType":"Game","contents":[{"universeId":2,"rootPlaceId":8,"name":"Other","playerCount":5,"creatorName":"Someone"}]}
        ]}"#;
        let raw: RawSearch = serde_json::from_str(body).unwrap();
        let flat: Vec<RawResult> = raw
            .search_results
            .into_iter()
            .flat_map(|g| g.contents)
            .collect();
        assert_eq!(flat.len(), 2);
        assert_eq!(flat[0].name, "Tower Defense Simulator");
    }

    #[test]
    fn a_badge_prefers_its_display_name_and_keeps_its_award_count() {
        let body = r#"{"previousPageCursor":null,"nextPageCursor":"abc","data":[
            {"id":7,"name":"Plain","displayName":"Shown","description":null,"displayDescription":"Won it","iconImageId":9,
             "statistics":{"pastDayAwardedCount":2,"awardedCount":1234,"winRatePercentage":0.4}}
        ]}"#;
        let raw: RawBadges = serde_json::from_str(body).unwrap();
        assert_eq!(raw.data.len(), 1);
        assert_eq!(raw.data[0].display_name.as_deref(), Some("Shown"));
        assert_eq!(raw.data[0].display_description.as_deref(), Some("Won it"));
        assert_eq!(raw.data[0].statistics.as_ref().unwrap().awarded_count, 1234);
        assert!(
            raw.next.is_some(),
            "a cursor means the strip is not the whole list"
        );
    }

    #[test]
    fn a_private_server_row_survives_whatever_its_id_is_called() {
        let named: Value = serde_json::from_str(
            r#"{"id":"a-1","name":"  Base  ","owner":{"name":"Memo"},"playing":3,"maxPlayers":10}"#,
        )
        .unwrap();
        let server = parse_private(&named).unwrap();
        assert_eq!(server.id, "a-1");
        assert_eq!(server.name.as_deref(), Some("Base"), "the name is trimmed");
        assert_eq!(server.owner.as_deref(), Some("Memo"));
        assert_eq!(server.playing, 3);
        assert_eq!(server.max_players, 10);

        let numeric: Value =
            serde_json::from_str(r#"{"vipServerId":9182,"owner":"Someone"}"#).unwrap();
        let server = parse_private(&numeric).unwrap();
        assert_eq!(server.id, "9182", "a numeric id still reads");
        assert_eq!(server.owner.as_deref(), Some("Someone"));
        assert_eq!(server.name, None, "a server with no name is still a server");

        let headless: Value = serde_json::from_str(r#"{"name":"no id at all"}"#).unwrap();
        assert!(
            parse_private(&headless).is_none(),
            "a row with no id is not a row"
        );
    }

    #[test]
    fn a_recommendation_is_read_under_any_of_its_id_names() {
        let body: Value = serde_json::from_str(
            r#"{"games":[{"id":1},{"universeId":2},{"universe_id":3},{"name":"no id"}],"nextPaginationKey":null}"#,
        )
        .unwrap();
        let ids: Vec<u64> = body
            .get("games")
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .filter_map(|game| number_at(game, &["id", "universeId", "universe_id"]))
            .collect();
        assert_eq!(ids, vec![1, 2, 3]);
    }

    #[test]
    fn a_favourite_state_reads_under_any_of_its_names() {
        let listed: Value = serde_json::from_str(r#"{"isFavorited":true}"#).unwrap();
        assert_eq!(favourite_bool(&listed), Some(true));
        let older: Value = serde_json::from_str(r#"{"favorited":false}"#).unwrap();
        assert_eq!(favourite_bool(&older), Some(false));
        let unknown: Value = serde_json::from_str(r#"{"data":[]}"#).unwrap();
        assert_eq!(
            favourite_bool(&unknown),
            None,
            "an answer with no state is not a state"
        );
    }

    #[test]
    fn a_favourite_count_reads_the_name_roblox_gives_it() {
        let parsed: RawFavouriteCount = serde_json::from_str(r#"{"favoritesCount":3086}"#).unwrap();
        assert_eq!(parsed.favorites_count, 3086);
    }
}
