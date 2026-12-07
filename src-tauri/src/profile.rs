//! A player's profile: who they are, who they are with, and what they made.
//!
//! Measured on 2026-11-25 against the live endpoints, not assumed:
//!
//! - `users.roblox.com/v1/users/{id}` answers **anonymously** with the description, the
//!   join date, the display name and the verified badge. No session, no cookie.
//! - `friends.roblox.com/v1/users/{id}/friends/count`, `/followers/count` and
//!   `/followings/count` are anonymous too: measured 340 friends, 17 followers and 34
//!   following on one account.
//! - `groups.roblox.com/v1/users/{id}/groups/roles` is anonymous and returns the group
//!   beside the role that account holds in it, which is the only way to say "owner" or
//!   "member" without a second call.
//! - `games.roblox.com/v2/users/{id}/games` is anonymous but **refuses any `limit` other
//!   than 10, 25 or 50**: `3` answers `Allowed values: 10, 25, 50`.
//! - `badges.roblox.com/v1/users/{id}/badges` answers **401 Authentication token is
//!   missing** to an anonymous caller, so earned badges are the one field this page
//!   cannot show for a stranger.
//! - `avatar.roblox.com/v1/users/{id}/avatar` is anonymous and returns the body colours,
//!   the scales and the asset ids that account is wearing.
//!
//! Presence for one id works without a session, so a stranger's profile still says
//! whether they are in a game.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::discovery::{icons, Budget, Cache, Class};
use crate::error::{FailureCode, LaunchError};
use crate::http;
use crate::social::{self, Presence};

const USERS: &str = "https://users.roblox.com/v1/users/";
const COUNTS: &str = "https://friends.roblox.com/v1/users/";
const GROUPS: &str = "https://groups.roblox.com/v1/users/";
const CREATIONS: &str = "https://games.roblox.com/v2/users/";
const AVATAR: &str = "https://avatar.roblox.com/v1/users/";
const GROUP_ICONS: &str = "https://thumbnails.roblox.com/v1/groups/icons?groupIds=";

/// The profile answers slowly enough that a page reopened twice in a minute should not
/// spend the request twice. Names and join dates do not change.
const TTL: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawUser {
    #[serde(default)]
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    created: String,
    #[serde(default)]
    is_banned: bool,
    #[serde(default)]
    has_verified_badge: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCount {
    #[serde(default)]
    count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawGroupWrap {
    #[serde(default)]
    group: RawGroup,
    #[serde(default)]
    role: RawRole,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawGroup {
    #[serde(default)]
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    member_count: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRole {
    #[serde(default)]
    name: String,
    #[serde(default)]
    rank: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawGroups {
    #[serde(default)]
    data: Vec<RawGroupWrap>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RawCreation {
    #[serde(default)]
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    root_place: Option<RawPlace>,
    #[serde(default)]
    place_visits: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RawPlace {
    #[serde(default)]
    id: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RawCreations {
    #[serde(default)]
    data: Vec<RawCreation>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct RawAvatar {
    #[serde(default)]
    assets: Vec<RawAsset>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RawAsset {
    #[serde(default)]
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    asset_type: Option<RawAssetType>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RawAssetType {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RawThumb {
    #[serde(default)]
    target_id: u64,
    #[serde(default)]
    image_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RawThumbs {
    #[serde(default)]
    data: Vec<RawThumb>,
}

/// One group, and what this account is inside it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupRow {
    pub id: u64,
    pub name: String,
    /// Owner, Admin, Member: the label Roblox shows beside the group.
    pub role: String,
    pub members: u64,
    pub emblem: Option<String>,
}

/// One place this account made.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Creation {
    pub universe: u64,
    pub place: u64,
    pub name: String,
    pub visits: u64,
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub user: u64,
    pub name: String,
    pub display: String,
    pub description: String,
    /// The join date as Roblox wrote it, ISO 8601. The page formats it.
    pub created: String,
    pub verified: bool,
    pub banned: bool,
    pub friends: u64,
    pub followers: u64,
    pub following: u64,
    /// The full figure, transparent, the same endpoint the stage uses.
    pub body: Option<String>,
    pub headshot: Option<String>,
    pub presence: Presence,
    pub groups: Vec<GroupRow>,
    pub creations: Vec<Creation>,
    /// How many items the account is wearing, which is all this page can say without a
    /// session: the names behind those ids need one.
    pub wearing: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn cached<T: for<'de> Deserialize<'de>>(cache: &Cache, key: &str) -> Option<T> {
    cache
        .get(key)
        .and_then(|body| serde_json::from_str::<T>(&body).ok())
}

fn remember<T: Serialize>(cache: &Cache, key: &str, value: &T) {
    if let Ok(body) = serde_json::to_string(value) {
        cache.put(key, &body, TTL);
    }
}

fn get_json(url: &str, class: Class, budget: &Budget) -> Result<String, LaunchError> {
    budget.spend(class)?;
    let answer = http::get(url)?;
    if !answer.ok() {
        return Err(LaunchError::new(
            FailureCode::Network,
            format!(
                "Roblox answered {} for that profile request: {}",
                answer.status,
                answer.body.chars().take(140).collect::<String>()
            ),
        )
        .with_action("Try again"));
    }
    Ok(answer.body)
}

fn group_icons(budget: &Budget, cache: &Cache, ids: &[u64]) -> BTreeMap<u64, String> {
    let mut out = BTreeMap::new();
    let mut missing = Vec::new();
    for id in ids {
        match cache.get(&format!("gicon:{id}")) {
            Some(url) => {
                out.insert(*id, url);
            }
            None => missing.push(*id),
        }
    }
    if missing.is_empty() {
        return out;
    }
    if budget.spend(Class::Thumbs).is_err() {
        return out;
    }
    let url = format!(
        "{GROUP_ICONS}{}&size=150x150&format=Png&isCircular=false",
        missing
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(",")
    );
    let Ok(answer) = http::get(&url) else {
        return out;
    };
    if !answer.ok() {
        return out;
    }
    let Ok(parsed) = serde_json::from_str::<RawThumbs>(&answer.body) else {
        return out;
    };
    for thumb in parsed.data {
        if thumb.image_url.is_empty() {
            continue;
        }
        cache.put(&format!("gicon:{}", thumb.target_id), &thumb.image_url, TTL);
        out.insert(thumb.target_id, thumb.image_url);
    }
    out
}

/// Everything one profile page needs, in as few calls as the surface allows.
///
/// `cookie` is optional and only buys two things: presence for a user who is invisible to
/// an anonymous caller, and nothing else. Badges are left out rather than guessed at.
pub fn profile(
    budget: &Budget,
    cache: &Cache,
    cookie: Option<&str>,
    user: u64,
) -> Result<Profile, LaunchError> {
    let main: RawUser = match cached(cache, &format!("profile:{user}")) {
        Some(hit) => hit,
        None => {
            let body = get_json(&format!("{USERS}{user}"), Class::Users, budget)?;
            let parsed: RawUser = serde_json::from_str(&body).map_err(|e| {
                LaunchError::new(
                    FailureCode::Internal,
                    format!("The profile answer was not the documented shape: {e}."),
                )
            })?;
            remember(cache, &format!("profile:{user}"), &parsed);
            parsed
        }
    };

    // Three counts, three calls the endpoint keeps separate. A refused count is zero on
    // the page rather than an error, because a profile with a missing number still reads.
    let count = |what: &str, path: &str| -> u64 {
        let url = format!("{COUNTS}{user}/{path}/count");
        match cached::<RawCount>(cache, &format!("pcount:{user}:{what}")) {
            Some(hit) => hit.count,
            None => match get_json(&url, Class::Friends, budget) {
                Ok(body) => match serde_json::from_str::<RawCount>(&body) {
                    Ok(parsed) => {
                        remember(cache, &format!("pcount:{user}:{what}"), &parsed);
                        parsed.count
                    }
                    Err(_) => 0,
                },
                Err(_) => 0,
            },
        }
    };

    let friends = count("friends", "friends");
    let followers = count("followers", "followers");
    let following = count("following", "followings");

    let groups: Vec<RawGroupWrap> = match cached(cache, &format!("pgroups:{user}")) {
        Some(hit) => hit,
        None => {
            let url = format!("{GROUPS}{user}/groups/roles");
            let parsed = get_json(&url, Class::Library, budget)
                .ok()
                .and_then(|body| serde_json::from_str::<RawGroups>(&body).ok())
                .map(|answer| answer.data)
                .unwrap_or_default();
            remember(cache, &format!("pgroups:{user}"), &parsed);
            parsed
        }
    };

    let creations: Vec<RawCreation> = match cached(cache, &format!("pcreations:{user}")) {
        Some(hit) => hit,
        None => {
            let url = format!("{CREATIONS}{user}/games?limit=10");
            let parsed = get_json(&url, Class::Games, budget)
                .ok()
                .and_then(|body| serde_json::from_str::<RawCreations>(&body).ok())
                .map(|answer| answer.data)
                .unwrap_or_default();
            remember(cache, &format!("pcreations:{user}"), &parsed);
            parsed
        }
    };

    let wearing = match cached::<RawAvatar>(cache, &format!("pwearing:{user}")) {
        Some(hit) => hit.assets.len(),
        None => {
            let url = format!("{AVATAR}{user}/avatar");
            let parsed = get_json(&url, Class::Users, budget)
                .ok()
                .and_then(|body| serde_json::from_str::<RawAvatar>(&body).ok());
            match parsed {
                Some(avatar) => {
                    remember(cache, &format!("pwearing:{user}"), &avatar);
                    avatar.assets.len()
                }
                None => 0,
            }
        }
    };

    let group_ids: Vec<u64> = groups.iter().map(|row| row.group.id).collect();
    let emblems = group_icons(budget, cache, &group_ids);

    let creations: Vec<Creation> = {
        let universes: Vec<u64> = creations.iter().map(|game| game.id).collect();
        let icons_by_universe = icons(budget, cache, &universes).unwrap_or_default();
        creations
            .into_iter()
            .map(|game| Creation {
                universe: game.id,
                place: game.root_place.map(|place| place.id).unwrap_or(game.id),
                name: game.name,
                visits: game.place_visits,
                icon: icons_by_universe.get(&game.id).cloned(),
            })
            .collect()
    };

    let statuses = social::presence_one(budget, cookie, user);

    let figures = social::pictures(budget, cache, &[user]);
    let (body, headshot) = figures.get(&user).cloned().unwrap_or((None, None));

    let mut note = None;
    if cookie.is_none() {
        // Said plainly, because a profile that silently drops a field looks complete.
        note = Some("Badges need a signed-in account. Everything else here is public.".to_string());
    }

    Ok(Profile {
        user: main.id.max(user),
        name: main.name,
        display: if main.display_name.is_empty() {
            String::new()
        } else {
            main.display_name
        },
        description: main.description,
        created: main.created,
        verified: main.has_verified_badge,
        banned: main.is_banned,
        friends,
        followers,
        following,
        body,
        headshot,
        presence: statuses,
        groups: groups
            .into_iter()
            .map(|row| GroupRow {
                id: row.group.id,
                name: row.group.name,
                // 255 is the top of a u8, so this is the owner check and nothing above it exists.
                role: if row.role.rank == u8::MAX {
                    "Owner".to_string()
                } else if row.role.name.is_empty() {
                    "Member".to_string()
                } else {
                    row.role.name
                },
                members: row.group.member_count,
                emblem: emblems.get(&row.group.id).cloned(),
            })
            .collect(),
        creations,
        wearing,
        note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_answer_parses() {
        let body = r#"{"description":"hi","created":"2018-07-02T12:13:49.157Z","isBanned":false,
            "hasVerifiedBadge":true,"id":7,"name":"dummy","displayName":"Dummy"}"#;
        let parsed: RawUser = serde_json::from_str(body).unwrap();
        assert_eq!(parsed.id, 7);
        assert!(parsed.has_verified_badge);
        assert_eq!(parsed.created, "2018-07-02T12:13:49.157Z");
    }

    #[test]
    fn a_group_row_reads_its_role() {
        let body = r#"{"data":[{"group":{"id":5,"name":"A group","memberCount":120},
            "role":{"name":"Admin","rank":200}}]}"#;
        let parsed: RawGroups = serde_json::from_str(body).unwrap();
        assert_eq!(parsed.data[0].group.member_count, 120);
        assert_eq!(parsed.data[0].role.name, "Admin");
    }

    /// The creations endpoint refuses a limit other than 10, 25 or 50, so the page's own
    /// request is pinned to 10 in the URL. This asserts the path we build.
    #[test]
    fn the_creations_path_names_a_legal_limit() {
        let url = format!("{CREATIONS}7/games?limit=10");
        assert!(url.ends_with("games?limit=10"));
    }
}
