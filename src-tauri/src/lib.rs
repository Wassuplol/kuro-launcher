pub mod assistant;
pub mod discovery;
pub mod economy;
pub mod error;
pub mod flags;
pub mod gpu;
pub mod handover;
pub mod http;
pub mod identity;
pub mod launch;
pub mod ledger;
pub mod library;
pub mod links;
pub mod presence;
mod profile;
pub mod profiles;
pub mod receipts;
pub mod settings;
pub mod social;
pub mod supply;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

pub use error::{FailureCode, LaunchError};
use settings::Settings;
use supply::install::{Method, Progress, VerifyReport, EVENT};
use supply::prune::PruneResult;
use supply::{Kind, Snapshot, SupplyState};

/// The smallest the main window may be after the opening has finished. Below
/// this the rail and the page content start colliding.
const FLOOR: (f64, f64) = (920.0, 620.0);

pub struct AppState {
    pub data_root: PathBuf,
    pub settings: Mutex<Settings>,
    pub settings_error: Option<LaunchError>,
    /// Held for the life of the app while multi-instance is on. Dropping it
    /// hands the lock back to Roblox, which is the whole mechanism.
    pub singleton: Mutex<Option<launch::spawn::Singleton>>,
    /// A flag file that was put back after a crash, reported once so the screen
    /// can say what happened instead of leaving it invisible.
    pub recovered: Mutex<Option<String>>,
    pub supply: SupplyState,
    /// The per-class request allowance and the answers kept between paints.
    pub budget: std::sync::Arc<discovery::Budget>,
    pub cache: std::sync::Arc<discovery::Cache>,
    /// What Discord is being told right now, written by the presence thread and read by
    /// the settings row.
    pub presence: Mutex<presence::Status>,
    /// A `kuro://` link waiting to be read by the page. Windows hands one over as a
    /// command-line argument, and a second launch hands it to the running process.
    pub pending_link: Mutex<Option<links::Party>>,
    /// A Roblox link waiting to be read by the page: the raw argument, taken once so one
    /// click on roblox.com cannot start two clients.
    pub pending_native: Mutex<Option<String>>,
    /// Something the takeover did without being asked, said once on the Settings row.
    pub handover_note: Mutex<Option<String>>,
    /// True when a link started this process, which is the one case where the opening
    /// sequence is in the way of the thing the person asked for.
    pub started_by_link: bool,
    /// Set once the page has taken control of the window. Until then the window
    /// stays hidden, so nothing full-size is ever painted before the opening.
    pub opened: Arc<AtomicBool>,
    /// Set by Stop while an answer is streaming. One flag for the whole app is
    /// right here: there is one assistant pane, so there is one answer in flight.
    pub cancel: Arc<AtomicBool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub identifier: String,
    pub data_root: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings_error: Option<LaunchError>,
    /// A link started this build, so the page skips its opening and goes straight to it.
    pub started_by_link: bool,
}

fn poisoned() -> LaunchError {
    LaunchError::new(
        FailureCode::Internal,
        "The settings lock was poisoned by an earlier fault.",
    )
}

fn worker_failed(detail: String) -> LaunchError {
    LaunchError::new(FailureCode::Internal, detail)
}

#[tauri::command]
fn app_info(app: tauri::AppHandle, state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        name: app.package_info().name.clone(),
        version: app.package_info().version.to_string(),
        identifier: app.config().identifier.clone(),
        data_root: state.data_root.to_string_lossy().to_string(),
        settings_error: state.settings_error.clone(),
        started_by_link: state.started_by_link,
    }
}

#[tauri::command]
fn settings_load(state: State<'_, AppState>) -> Result<Settings, LaunchError> {
    let guard = state.settings.lock().map_err(|_| poisoned())?;
    // The sealed assistant key stays in this process: the page can set one and can
    // learn whether one exists, and the ciphertext is not part of what it reads.
    Ok(settings::for_page(guard.clone()))
}

#[tauri::command]
fn settings_save(state: State<'_, AppState>, next: Settings) -> Result<Settings, LaunchError> {
    // The page never reads the sealed assistant key, so it cannot send it back. Keep
    // whatever is stored, or every settings save would delete it.
    let stored = {
        let guard = state.settings.lock().map_err(|_| poisoned())?;
        guard.assistant.key_sealed.clone()
    };
    let mut next = settings::normalise(next);
    settings::keep_seal(&mut next, &stored);
    settings::save(&state.data_root, &next)?;
    let mut guard = state.settings.lock().map_err(|_| poisoned())?;
    *guard = next.clone();
    Ok(settings::for_page(next))
}

/// Recovery for a settings file that cannot be read. Writes the defaults back
/// and returns them, so a broken file never leaves the app without a way out.
#[tauri::command]
fn settings_reset(state: State<'_, AppState>) -> Result<Settings, LaunchError> {
    let fresh = Settings::default();
    settings::save(&state.data_root, &fresh)?;
    let mut guard = state.settings.lock().map_err(|_| poisoned())?;
    *guard = fresh.clone();
    Ok(fresh)
}

/// Opens the data root in Explorer. Spawned directly so the frontend never
/// receives a filesystem path it could pass somewhere else.
/// What the account holds, in Robux. Read on demand: a number that is looked at twice a
/// day does not need a poll, and a poll of a private endpoint is a request nobody asked for.
#[tauri::command]
fn robux_balance(state: State<'_, AppState>) -> Result<economy::Balance, LaunchError> {
    economy::balance(&state.data_root)
}

#[tauri::command]
fn open_data_root(state: State<'_, AppState>) -> Result<(), LaunchError> {
    std::process::Command::new("explorer")
        .arg(&state.data_root)
        .spawn()
        .map(|_| ())
        .map_err(|e| {
            LaunchError::new(
                FailureCode::Internal,
                format!("Explorer could not open the data folder: {e}"),
            )
        })
}

/// Shrinks the window to the opening scene and shows it.
///
/// The page asks for this, rather than the setup doing it, because the page is
/// the only part of the app that knows how big the window actually is. The
/// window-state plugin restores the last size after the window is created, so a
/// read during setup gets the size from the config file and quietly forgets the
/// size this person actually uses. The page reads `innerWidth` and `innerHeight`,
/// which are already the restored values, remembers them as the destination, and
/// hands the window back here.
#[tauri::command]
fn window_open(
    window: tauri::Window,
    state: State<'_, AppState>,
    width: f64,
    height: f64,
) -> Result<(), LaunchError> {
    window
        .set_min_size(Some(tauri::LogicalSize::new(width, height)))
        .map_err(|e| LaunchError::new(FailureCode::Internal, format!("No minimum size: {e}")))?;
    window
        .set_size(tauri::LogicalSize::new(width, height))
        .map_err(|e| LaunchError::new(FailureCode::Internal, format!("No window size: {e}")))?;
    let _ = window.center();
    window
        .show()
        .map_err(|e| LaunchError::new(FailureCode::Internal, format!("No window: {e}")))?;

    state.opened.store(true, Ordering::SeqCst);
    Ok(())
}

/// Resizes the window from where it is to `width` by `height`, growing around a
/// fixed centre so the opening scene stays still while the window opens up
/// around it.
///
/// This runs in Rust rather than being stepped from the page because it is a
/// resize per frame: around ninety of them across the transition, and not one of
/// them should cost a round trip through the IPC bridge.
#[tauri::command]
async fn window_grow(
    window: tauri::Window,
    width: f64,
    height: f64,
    duration_ms: u64,
) -> Result<(), LaunchError> {
    tauri::async_runtime::spawn_blocking(move || {
        let min = (width.min(FLOOR.0), height.min(FLOOR.1));
        let _ = window.set_min_size(Some(tauri::LogicalSize::new(min.0, min.1)));

        let scale = window.scale_factor().unwrap_or(1.0);
        let target = (
            (width * scale).round().max(1.0),
            (height * scale).round().max(1.0),
        );

        let start = window
            .inner_size()
            .map_err(|e| LaunchError::new(FailureCode::Internal, format!("No window size: {e}")))?;
        let origin = window.outer_position().map_err(|e| {
            LaunchError::new(FailureCode::Internal, format!("No window position: {e}"))
        })?;

        // The centre of the window on screen. Everything is interpolated around
        // it, so a symmetric growth leaves the middle of the scene untouched.
        let centre = (
            origin.x as f64 + start.width as f64 / 2.0,
            origin.y as f64 + start.height as f64 / 2.0,
        );

        // Driven by the clock rather than by a step count. Each frame costs the
        // two window calls plus the sleep, and that overhead is not free: a
        // fixed number of steps ran about forty percent long, which left the
        // content finishing its fade while the window was still opening.
        let began = std::time::Instant::now();

        loop {
            let elapsed = began.elapsed().as_millis() as f64;
            let progress = if duration_ms == 0 {
                1.0
            } else {
                (elapsed / duration_ms as f64).min(1.0)
            };
            let eased = bezier(progress);

            let width = lerp(start.width as f64, target.0, eased).round() as u32;
            let height = lerp(start.height as f64, target.1, eased).round() as u32;

            let _ = window.set_size(tauri::PhysicalSize::new(width.max(1), height.max(1)));
            let _ = window.set_position(tauri::PhysicalPosition::new(
                (centre.0 - width as f64 / 2.0).round() as i32,
                (centre.1 - height as f64 / 2.0).round() as i32,
            ));

            if progress >= 1.0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }

        Ok(())
    })
    .await
    .map_err(|e| worker_failed(format!("The window could not be resized: {e}")))?
}

fn lerp(from: f64, to: f64, t: f64) -> f64 {
    from + (to - from) * t
}

/// `cubic-bezier(0.2, 0.8, 0.2, 1)`, the app's one easing, solved by bisection.
///
/// Solving rather than approximating keeps the resize in step with every CSS
/// transition around it: the window and the content it reveals decelerate at the
/// same rate, which is the whole point of the growth reading as one motion.
fn bezier(t: f64) -> f64 {
    const X1: f64 = 0.2;
    const Y1: f64 = 0.8;
    const X2: f64 = 0.2;
    const Y2: f64 = 1.0;

    let mut low = 0.0f64;
    let mut high = 1.0f64;
    let mut u = t;

    for _ in 0..24 {
        let delta = curve(u, X1, X2) - t;
        if delta.abs() < 1e-5 {
            break;
        }
        if delta < 0.0 {
            low = u;
        } else {
            high = u;
        }
        u = (low + high) / 2.0;
    }

    curve(u, Y1, Y2)
}

/// One axis of a cubic bezier with endpoints at 0 and 1.
fn curve(u: f64, p1: f64, p2: f64) -> f64 {
    let v = 1.0 - u;
    3.0 * v * v * u * p1 + 3.0 * v * u * u * p2 + u * u * u
}

/// Every account saved on this machine, without a cookie in sight.
#[tauri::command]
fn accounts_list(state: State<'_, AppState>) -> Result<Vec<identity::AccountView>, LaunchError> {
    Ok(identity::views(&identity::load(&state.data_root)?))
}

/// Adds an account from a pasted cookie, verifying it against Roblox before
/// anything is stored. The cookie reaches Rust and stops there: it is sealed
/// into the store and never returned to the page.
#[tauri::command]
async fn accounts_import(
    state: State<'_, AppState>,
    cookie: String,
) -> Result<Vec<identity::AccountView>, LaunchError> {
    let root = state.data_root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let store = identity::import(&root, &cookie)?;
        Ok(identity::views(&store))
    })
    .await
    .map_err(|e| worker_failed(format!("The account could not be added: {e}")))?
}

/// Re-checks every saved session against Roblox and records the answer.
#[tauri::command]
async fn accounts_check(
    state: State<'_, AppState>,
) -> Result<Vec<identity::AccountView>, LaunchError> {
    let root = state.data_root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let store = identity::check_all(&root)?;
        Ok(identity::views(&store))
    })
    .await
    .map_err(|e| worker_failed(format!("The check did not finish: {e}")))?
}

#[tauri::command]
fn accounts_remove(
    state: State<'_, AppState>,
    user_id: u64,
) -> Result<Vec<identity::AccountView>, LaunchError> {
    let store = identity::remove(&state.data_root, user_id)?;
    Ok(identity::views(&store))
}

#[tauri::command]
fn accounts_default(
    state: State<'_, AppState>,
    user_id: u64,
) -> Result<Vec<identity::AccountView>, LaunchError> {
    let store = identity::set_default(&state.data_root, user_id)?;
    Ok(identity::views(&store))
}

/// Starts a Quick Login attempt: Roblox's own cross-device sign-in, so nothing
/// is typed into this app and nothing is pasted out of a browser.
#[tauri::command]
async fn quicklogin_start() -> Result<identity::quicklogin::Attempt, LaunchError> {
    tauri::async_runtime::spawn_blocking(identity::quicklogin::create)
        .await
        .map_err(|e| worker_failed(format!("The sign-in code was not created: {e}")))?
}

/// One poll of an attempt. The page owns the timer, so an attempt cannot be
/// left running in Rust after the panel closes.
#[tauri::command]
async fn quicklogin_poll(
    code: String,
    private_key: String,
) -> Result<identity::quicklogin::Poll, LaunchError> {
    tauri::async_runtime::spawn_blocking(move || identity::quicklogin::poll(&code, &private_key))
        .await
        .map_err(|e| worker_failed(format!("The sign-in code was not checked: {e}")))?
}

/// Frees a pending approval the person backed out of.
#[tauri::command]
async fn quicklogin_cancel(code: String, private_key: String) -> Result<(), LaunchError> {
    tauri::async_runtime::spawn_blocking(move || identity::quicklogin::cancel(&code, &private_key))
        .await
        .map_err(|e| worker_failed(format!("The sign-in code was not cancelled: {e}")))?
}

/// Exchanges an approved code for a session and stores it sealed. The cookie is
/// created, verified and sealed inside this one call; it never reaches the page.
#[tauri::command]
async fn quicklogin_finish(
    state: State<'_, AppState>,
    code: String,
    private_key: String,
) -> Result<Vec<identity::AccountView>, LaunchError> {
    let root = state.data_root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let cookie = identity::quicklogin::exchange(&code, &private_key)?;
        let store = identity::store_session(&root, &cookie)?;
        Ok(identity::views(&store))
    })
    .await
    .map_err(|e| worker_failed(format!("The approval was not stored: {e}")))?
}

/// Opens a Roblox page in the default browser.
///
/// The URL comes from the renderer, so it is checked against Roblox's own hosts
/// first: a command that opens anything would be a way to launch a local file or
/// another program from the page. Discovery and game pages need the same door
/// later, which is why this is a general helper and not a Quick Login one.
#[tauri::command]
fn open_site(url: String) -> Result<(), LaunchError> {
    const HOSTS: [&str; 4] = [
        "https://www.roblox.com/",
        "https://web.roblox.com/",
        "https://apis.roblox.com/",
        "https://auth.roblox.com/",
    ];

    if !HOSTS.iter().any(|host| url.starts_with(host)) {
        return Err(LaunchError::new(
            FailureCode::NotFound,
            "That is not a Roblox address, so it was not opened.",
        ));
    }

    std::process::Command::new("explorer")
        .arg(&url)
        .spawn()
        .map(|_| ())
        .map_err(|e| {
            LaunchError::new(
                FailureCode::Internal,
                format!("Your browser could not be opened: {e}"),
            )
        })
}

/// Writes the flags that apply to one launch, and says what happened either way.
fn apply_flags_for(
    root: &std::path::Path,
    installed: &[supply::InstalledClient],
    pinned: &Option<String>,
    account: u64,
    place: Option<u64>,
    tile_flags: Option<&str>,
) -> (bool, Option<String>) {
    let store = match flags::store::load(root) {
        Ok(store) => store,
        Err(error) => return (false, Some(error.message)),
    };

    let rows = flags::store::resolve_for(&store, tile_flags, Some(account), place);
    if rows.is_empty() {
        return (
            false,
            Some("No flags apply to this account and place.".to_string()),
        );
    }

    let target = match flags::target(installed, pinned) {
        Ok(target) => target,
        Err(error) => return (false, Some(error.message)),
    };

    // The count Roblox will actually apply on the next boot. Saying "5 flags
    // written" over a file the client drops four of is the sentence the
    // allowlist turned into a lie.
    let honoured = flags::allow::count(rows.iter().map(|row| row.key.as_str()));

    match flags::apply::apply(root, std::path::Path::new(&target.path), &rows) {
        Ok(lease) if honoured == lease.keys => (
            true,
            Some(format!("{} flags written to {}", lease.keys, lease.path)),
        ),
        Ok(lease) => (
            true,
            Some(format!(
                "{} flags written to {}; the client honours {} of them and ignores the rest",
                lease.keys, lease.path, honoured
            )),
        ),
        Err(error) => (false, Some(error.message)),
    }
}

/// Reads a destination without starting anything: what mode it is, which place
/// it names, and which client would run it.
#[tauri::command]
async fn launch_read(
    state: State<'_, AppState>,
    target: String,
) -> Result<launch::Reading, LaunchError> {
    let pinned = {
        let settings = state.settings.lock().map_err(|_| poisoned())?;
        settings.supply.pinned.clone()
    };

    tauri::async_runtime::spawn_blocking(move || {
        let installed = supply::discover_all(&pinned, None)?;
        launch::reading(&target, &installed, &pinned)
    })
    .await
    .map_err(|e| worker_failed(format!("That destination could not be read: {e}")))?
}

/// What one launch needs, whether it came from the Launch page or from a tile.
pub struct RunRequest {
    pub target: String,
    pub user_id: Option<u64>,
    /// A flag profile used in front of the scope chain, for this launch only.
    pub flags: Option<String>,
    /// A client folder to run instead of the pinned or live build.
    pub client: Option<String>,
    pub after: profiles::After,
}

/// One launch: parse, preflight, mint a ticket, build the string, spawn.
///
/// The ticket is minted here and used once. It is never returned to the page,
/// never stored, and never reused, because it is single use by design.
async fn run_launch(
    app: &AppHandle,
    state: &AppState,
    request: RunRequest,
) -> Result<launch::Launched, LaunchError> {
    let root = state.data_root.clone();
    let (pinned, multi, gpu_pin) = {
        let settings = state.settings.lock().map_err(|_| poisoned())?;
        (
            settings.supply.pinned.clone(),
            settings.launch.multi_instance,
            settings.launch.gpu_pin,
        )
    };
    let app = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let installed = supply::discover_all(&pinned, None)?;

        // A tile that names a build means that build: falling back to another one
        // would undo the only reason the field exists.
        if let Some(folder) = &request.client {
            let ready = installed.iter().any(|client| {
                client.real && client.kind == Some(Kind::Player) && &client.folder == folder
            });
            if !ready {
                return Err(LaunchError::new(
                    FailureCode::ClientMissing,
                    format!("The build {folder} this tile names is not on this machine any more."),
                )
                .with_action("Open Roblox versions"));
            }
        }

        // The chosen build also decides where the flag file is written, so it is one
        // decision rather than two that can disagree.
        let effective = request.client.clone().or_else(|| pinned.clone());
        let prepared = launch::prepare(&request.target, &installed, &effective)?;

        let store = identity::load(&root)?;
        let chosen = request
            .user_id
            .or(store.default)
            .or_else(|| store.accounts.first().map(|account| account.user_id));

        let Some(chosen) = chosen else {
            return Err(LaunchError::new(
                FailureCode::SessionExpired,
                "There is no account on this machine to launch as.",
            )
            .with_action("Add an account"));
        };

        let account = store
            .accounts
            .iter()
            .find(|account| account.user_id == chosen)
            .ok_or_else(|| {
                LaunchError::new(
                    FailureCode::NotFound,
                    "That account is not saved on this machine.",
                )
                .with_action("Add the account again")
            })?;
        let display = account.display.clone();

        // Said before a ticket is minted, so a machine that cannot run a second
        // client is told that instead of being handed a launch that focuses the
        // window it already has.
        if !multi && launch::spawn::player_running() {
            return Err(LaunchError::new(
                FailureCode::AlreadyRunning,
                "Roblox is already running. The client focuses the window it has instead of \
                 starting a second one.",
            )
            .with_action("Allow more than one game"));
        }

        let cookie = identity::cookie_for(&root, chosen)?;

        let key = format!("{chosen}|{}", request.target);
        let reused = launch::begin(&key)?;

        let mode = prepared.mode;
        let detail = match mode {
            launch::Mode::Normal => format!(
                "Opened place {} in any server as {display}.",
                prepared.place.unwrap_or_default()
            ),
            launch::Mode::Server => format!(
                "Opened one server of place {} as {display}.",
                prepared.place.unwrap_or_default()
            ),
            launch::Mode::Private => format!(
                "Opened the private server for place {} as {display}.",
                prepared.place.unwrap_or_default()
            ),
            launch::Mode::Follow => format!("Following a friend as {display}."),
        };

        if reused {
            return Ok(launch::Launched {
                mode,
                mode_label: prepared.mode_label,
                place: prepared.place,
                server: prepared.server,
                account: display,
                client: prepared.client,
                version: prepared.version,
                reused: true,
                detail: "That launch is already starting, so no second client was opened."
                    .to_string(),
                flags: None,
                gpu: None,
            });
        }

        // Flags go in before the client starts, because the client reads the
        // file once at boot. A failure here is reported and the launch goes
        // ahead: a game with vanilla flags beats no game.
        let (leashed, flag_note) = apply_flags_for(
            &root,
            &installed,
            &effective,
            chosen,
            prepared.place,
            request.flags.as_deref(),
        );

        // Windows reads this per executable path, and a new version folder is a new
        // path, so it is re-applied on the way into every launch rather than once.
        // A failure is reported and the launch goes ahead: a game on the wrong card
        // beats no game.
        let gpu_note = if gpu_pin {
            match gpu::ensure(
                std::path::Path::new(&prepared.path),
                gpu::Choice::HighPerformance,
            ) {
                Ok(true) => Some("Pinned this build to the high-performance card.".to_string()),
                Ok(false) => None,
                Err(error) => Some(error.message),
            }
        } else {
            None
        };

        let outcome = (|| {
            let ticket = launch::ticket::mint(&cookie)?;
            let uri = launch::launch_uri(&ticket, &prepared.launcher_url, launch::now_ms());
            launch::spawn::spawn(std::path::Path::new(&prepared.path), &uri)
        })();

        match outcome {
            Ok(mut child) => {
                launch::settle(&key);
                // Recorded so "continue as" has an answer next time. A failure
                // here must not turn a running client into an error.
                let _ = identity::mark_used(&root, chosen);

                // The launcher steps out of the way when a tile asked it to. The
                // window is minimised rather than closed, so the flag lease thread
                // above keeps a process to finish in.
                if request.after == profiles::After::Minimize {
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.minimize();
                    }
                }

                if leashed {
                    let data = root.clone();
                    std::thread::spawn(move || {
                        let _ = child.wait();
                        // A second client may still be running, and it read the
                        // same file at its own boot. The lease ends when the
                        // last client does.
                        for _ in 0..900 {
                            if !launch::spawn::player_running() {
                                break;
                            }
                            std::thread::sleep(std::time::Duration::from_secs(2));
                        }
                        let _ = flags::apply::revert(&data);
                    });
                }

                Ok(launch::Launched {
                    mode,
                    mode_label: prepared.mode_label,
                    place: prepared.place,
                    server: prepared.server,
                    account: display,
                    client: prepared.client,
                    version: prepared.version,
                    reused: false,
                    detail,
                    flags: flag_note,
                    gpu: gpu_note,
                })
            }
            Err(error) => {
                launch::release();
                // A failure after the flags were written must not leave them
                // behind for a session that never started.
                if leashed {
                    let _ = flags::apply::revert(&root);
                }
                Err(error)
            }
        }
    })
    .await
    .map_err(|e| worker_failed(format!("The launch did not finish: {e}")))?
}

/// The Launch page's own button: one destination, one account, everything else as
/// the app is set up.
#[tauri::command]
async fn launch_start(
    app: AppHandle,
    state: State<'_, AppState>,
    target: String,
    user_id: Option<u64>,
) -> Result<launch::Launched, LaunchError> {
    run_launch(
        &app,
        state.inner(),
        RunRequest {
            target,
            user_id,
            flags: None,
            client: None,
            after: profiles::After::Stay,
        },
    )
    .await
}

/// A launch that came from a link rather than from this window.
///
/// Identical to `launch_start` except for the last act: a Play press on roblox.com asked
/// for the game, not for a launcher on top of it, so the window steps aside once the client
/// is running. It is minimised rather than closed, so the flag lease keeps a process to
/// finish in and the result is still there when the game closes.
#[tauri::command]
async fn launch_link(
    app: AppHandle,
    state: State<'_, AppState>,
    target: String,
    user_id: Option<u64>,
) -> Result<launch::Launched, LaunchError> {
    run_launch(
        &app,
        state.inner(),
        RunRequest {
            target,
            user_id,
            flags: None,
            client: None,
            after: profiles::After::Minimize,
        },
    )
    .await
}

// ---- launch tiles ----

/// Every tile on this machine, newest first.
#[tauri::command]
fn profiles_list(state: State<'_, AppState>) -> Result<Vec<profiles::LaunchProfile>, LaunchError> {
    Ok(profiles::ordered(&profiles::load(&state.data_root)?))
}

#[tauri::command]
fn profiles_save(
    state: State<'_, AppState>,
    profile: profiles::LaunchProfile,
) -> Result<Vec<profiles::LaunchProfile>, LaunchError> {
    let root = state.data_root.clone();
    let mut store = profiles::load(&root)?;
    profiles::upsert(&mut store, profile)?;
    profiles::save(&root, &store)?;
    Ok(profiles::ordered(&store))
}

#[tauri::command]
fn profiles_delete(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<profiles::LaunchProfile>, LaunchError> {
    let root = state.data_root.clone();
    let mut store = profiles::load(&root)?;
    // Deleting a tile that is already gone is the state the person asked for.
    if profiles::remove(&mut store, &id) {
        profiles::save(&root, &store)?;
    }
    Ok(profiles::ordered(&store))
}

/// Runs one tile: its destination, its account, its flag profile, its build.
#[tauri::command]
async fn profiles_launch(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<launch::Launched, LaunchError> {
    let root = state.data_root.clone();
    let tile = profiles::find(&profiles::load(&root)?, &id)
        .cloned()
        .ok_or_else(|| {
            LaunchError::new(
                FailureCode::NotFound,
                "That tile is not saved on this machine.",
            )
            .with_action("Save it again")
        })?;

    let launched = run_launch(
        &app,
        state.inner(),
        RunRequest {
            target: tile.target.clone(),
            user_id: tile.account,
            flags: tile.flags.clone(),
            client: tile.client.clone(),
            after: tile.after,
        },
    )
    .await?;

    // The tile that just ran is the one that sorts first next time. A count that
    // cannot be written is not a reason to call a running launch a failure.
    if !launched.reused {
        let mut store = profiles::load(&root)?;
        profiles::note_used(&mut store, &tile.id, (launch::now_ms() / 1000) as u64);
        let _ = profiles::save(&root, &store);
    }

    Ok(launched)
}

// ---- party links ----

/// Whether `kuro://` points at this build, and where it points if not.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkState {
    /// The command Windows would run for `kuro://`, when the scheme is registered.
    pub command: Option<String>,
    /// Whether that command runs this executable.
    pub ours: bool,
    pub exe: String,
}

fn link_state_now() -> LinkState {
    let exe = std::env::current_exe()
        .map(|path| path.to_string_lossy().to_string())
        .unwrap_or_default();
    let command = links::state(links::SCHEME);
    let ours = match &command {
        Some(command) => command
            .trim_start_matches('"')
            .split('"')
            .next()
            .map(|first| first.eq_ignore_ascii_case(&exe))
            .unwrap_or(false),
        None => false,
    };

    LinkState { command, ours, exe }
}

#[tauri::command]
fn link_state() -> LinkState {
    link_state_now()
}

/// Registers `kuro://` for the executable that is running now, so a moved folder or a
/// newer build re-registers instead of leaving a link pointing at an older file.
#[tauri::command]
fn link_register() -> Result<LinkState, LaunchError> {
    let exe = std::env::current_exe().map_err(|e| {
        LaunchError::new(
            FailureCode::Internal,
            format!("This build does not know where it lives: {e}"),
        )
    })?;
    links::register(links::SCHEME, &exe)?;
    Ok(link_state_now())
}

#[tauri::command]
fn link_unregister() -> Result<LinkState, LaunchError> {
    links::unregister(links::SCHEME)?;
    Ok(link_state_now())
}

/// The link waiting for the page, taken rather than read: a link is one launch, not a
/// state the app keeps returning to.
#[tauri::command]
fn link_take(state: State<'_, AppState>) -> Result<Option<links::Party>, LaunchError> {
    let mut slot = state.pending_link.lock().map_err(|_| poisoned())?;
    Ok(slot.take())
}

/// The text for a party link, so the shape is written in one place and the page only
/// copies it.
#[tauri::command]
fn link_for(place: Option<u64>, server: Option<String>, account: Option<u64>) -> Option<String> {
    links::url_for(&links::Party {
        place,
        server,
        account,
    })
}

// ---- Roblox's own links ----

fn current_exe() -> Result<PathBuf, LaunchError> {
    std::env::current_exe().map_err(|e| {
        LaunchError::new(
            FailureCode::Internal,
            format!("This build does not know where it lives: {e}"),
        )
    })
}

/// Where the two Roblox schemes point right now, and whether this build owns them.
#[tauri::command]
fn handover_state(state: State<'_, AppState>) -> Result<handover::State, LaunchError> {
    let note = state.handover_note.lock().map_err(|_| poisoned())?.clone();
    Ok(handover::state(&current_exe()?, note))
}

/// Points Roblox's own game links at this build, remembering what was there.
#[tauri::command]
fn handover_take() -> Result<handover::State, LaunchError> {
    let exe = current_exe()?;
    let schemes = handover::take(&exe)?;
    Ok(handover::State {
        exe: exe.to_string_lossy().to_string(),
        schemes,
        note: None,
    })
}

/// Puts Roblox's launcher back where it was.
#[tauri::command]
fn handover_give_back(state: State<'_, AppState>) -> Result<handover::State, LaunchError> {
    // A remembered path can name a version folder this app pruned, so the client this
    // machine would run today is the fallback: a link that opens nothing is worse than a
    // link that opens the newest build.
    let fallback = installed_clients(&state)
        .ok()
        .and_then(|(installed, pinned)| {
            launch::client_for(&installed, &pinned)
                .map(|client| PathBuf::from(&client.path).join(Kind::Player.executable()))
        });
    let schemes = handover::give_back(fallback.as_deref())?;
    Ok(handover::State {
        exe: current_exe()?.to_string_lossy().to_string(),
        schemes,
        note: None,
    })
}

/// A Roblox link waiting for the page, taken rather than read: one link is one launch.
#[tauri::command]
fn native_take(state: State<'_, AppState>) -> Result<Option<String>, LaunchError> {
    Ok(state.pending_native.lock().map_err(|_| poisoned())?.take())
}

/// Routes one command line.
///
/// A party link waits for the page, as it always has. A Roblox link is either handed to the
/// page to launch or handed straight to Roblox's own handler, because a click that opened
/// this app instead of the game has to end in the game.
fn route_args(app: &AppHandle, args: &[String]) -> bool {
    let Some(state) = app.try_state::<AppState>() else {
        return false;
    };

    match handover::incoming(args) {
        Some(handover::Incoming::Party(party)) => {
            if let Ok(mut slot) = state.pending_link.lock() {
                *slot = Some(party);
            }
        }
        Some(handover::Incoming::Launch(raw)) => {
            if let Ok(mut slot) = state.pending_native.lock() {
                *slot = Some(raw);
            }
        }
        Some(handover::Incoming::Other { raw, why }) => {
            let note = match handover::forward(&raw) {
                Ok(()) => format!("Roblox's own launcher opened that link, because {why}."),
                Err(error) => error.message,
            };
            if let Ok(mut slot) = state.handover_note.lock() {
                *slot = Some(note);
            }
        }
        None => return false,
    }

    let _ = app.emit("link", ());
    true
}

// ---- Discord presence ----

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenceView {
    pub enabled: bool,
    pub app_id: String,
    pub status: presence::Status,
    /// Discord is running right now, so a connection has somewhere to go.
    pub discord_running: bool,
}

fn presence_view_now(state: &AppState) -> Result<PresenceView, LaunchError> {
    let (enabled, app_id) = {
        let settings = state.settings.lock().map_err(|_| poisoned())?;
        (settings.discord.enabled, settings.discord.app_id.clone())
    };
    let status = state.presence.lock().map_err(|_| poisoned())?.clone();

    Ok(PresenceView {
        enabled,
        app_id,
        status,
        discord_running: presence::discord_running(),
    })
}

#[tauri::command]
fn presence_view(state: State<'_, AppState>) -> Result<PresenceView, LaunchError> {
    presence_view_now(&state)
}

/// Turns presence on or off and remembers the application id.
///
/// The id is checked before it is stored, because the failure it prevents is invisible:
/// a wrong id looks like "presence does not work" rather than "that is a client secret".
#[tauri::command]
fn presence_save(
    state: State<'_, AppState>,
    enabled: bool,
    app_id: String,
) -> Result<PresenceView, LaunchError> {
    presence::check_app_id(&app_id)?;

    let next = {
        let mut settings = state.settings.lock().map_err(|_| poisoned())?;
        settings.discord.enabled = enabled;
        settings.discord.app_id = app_id.trim().to_string();
        settings::normalise(settings.clone())
    };
    settings::save(&state.data_root, &next)?;
    *state.settings.lock().map_err(|_| poisoned())? = next;

    // The row should not keep a stale sentence from the last configuration.
    if let Ok(mut status) = state.presence.lock() {
        *status = presence::Status::default();
    }

    presence_view_now(&state)
}

/// Turns the multi-instance lock on or off and remembers the answer.
///
/// Off by default, because holding this mutex changes how every Roblox program
/// on the machine behaves, and that is the person's decision to make.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiInstance {
    pub settings: Settings,
    /// False when another program already held the mutex, which means the
    /// switch applies from its next start rather than from now.
    pub created: bool,
}

#[tauri::command]
fn launch_multi_instance(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<MultiInstance, LaunchError> {
    let mut slot = state.singleton.lock().map_err(|_| poisoned())?;
    let mut created = true;
    if enabled {
        if slot.is_none() {
            let held = launch::spawn::hold_singleton()?;
            created = held.created;
            *slot = Some(held);
        }
    } else {
        // Dropping the handle releases the lock.
        *slot = None;
    }
    drop(slot);

    let next = {
        let mut settings = state.settings.lock().map_err(|_| poisoned())?;
        settings.launch.multi_instance = enabled;
        settings::normalise(settings.clone())
    };
    settings::save(&state.data_root, &next)?;

    let mut guard = state.settings.lock().map_err(|_| poisoned())?;
    *guard = next.clone();
    Ok(MultiInstance {
        settings: next,
        created,
    })
}

/// What the launch panel needs to know before anything is pressed.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchState {
    /// A game client is running right now.
    pub player_running: bool,
    pub multi_instance: bool,
}

#[tauri::command]
fn launch_state(state: State<'_, AppState>) -> Result<LaunchState, LaunchError> {
    let multi_instance = state
        .settings
        .lock()
        .map_err(|_| poisoned())?
        .launch
        .multi_instance;

    Ok(LaunchState {
        player_running: launch::spawn::player_running(),
        multi_instance,
    })
}

// ---- the graphics preference ----

/// What Windows currently says about the build a launch would run.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuPin {
    /// The folder of the client a launch would start, if any.
    pub folder: Option<String>,
    pub exe: Option<String>,
    /// Windows' own name for the entry, or `None` when there is no entry at all.
    pub current: Option<String>,
    /// Whether the launch path re-applies the high-performance preference.
    pub pinned: bool,
}

fn gpu_probe(pinned: &Option<String>, on: bool) -> Result<GpuPin, LaunchError> {
    let installed = supply::discover_all(pinned, None)?;
    let Some(client) = launch::client_for(&installed, pinned) else {
        return Ok(GpuPin {
            folder: None,
            exe: None,
            current: None,
            pinned: on,
        });
    };

    let exe = PathBuf::from(&client.path).join(Kind::Player.executable());
    Ok(GpuPin {
        folder: Some(client.folder),
        exe: Some(exe.to_string_lossy().to_string()),
        current: gpu::read(&exe)?.map(|choice| choice.label().to_string()),
        pinned: on,
    })
}

#[tauri::command]
async fn gpu_view(state: State<'_, AppState>) -> Result<GpuPin, LaunchError> {
    let (pinned, on) = {
        let settings = state.settings.lock().map_err(|_| poisoned())?;
        (settings.supply.pinned.clone(), settings.launch.gpu_pin)
    };

    tauri::async_runtime::spawn_blocking(move || gpu_probe(&pinned, on))
        .await
        .map_err(|e| worker_failed(format!("The graphics preference could not be read: {e}")))?
}

/// Writes or removes the entry for the build a launch would run, and remembers the
/// switch so the next launch behaves the way the screen says it will.
#[tauri::command]
async fn gpu_pin(state: State<'_, AppState>, on: bool) -> Result<GpuPin, LaunchError> {
    let pinned = {
        let settings = state.settings.lock().map_err(|_| poisoned())?;
        settings.supply.pinned.clone()
    };

    let written = tauri::async_runtime::spawn_blocking(move || {
        let installed = supply::discover_all(&pinned, None)?;
        let client = launch::client_for(&installed, &pinned).ok_or_else(|| {
            LaunchError::new(
                FailureCode::ClientMissing,
                "No Roblox client is installed on this machine yet.",
            )
            .with_action("Open Roblox versions")
        })?;

        let exe = PathBuf::from(&client.path).join(Kind::Player.executable());
        let choice = if on {
            gpu::Choice::HighPerformance
        } else {
            gpu::Choice::Decide
        };
        gpu::write(&exe, choice)?;

        Ok(GpuPin {
            folder: Some(client.folder),
            exe: Some(exe.to_string_lossy().to_string()),
            current: gpu::read(&exe)?.map(|choice| choice.label().to_string()),
            pinned: on,
        })
    })
    .await
    .map_err(|e| worker_failed(format!("The graphics preference was not written: {e}")))?;

    let pin = written?;

    // Only after the write landed: a switch that claims a preference the registry
    // does not carry would be a lie the next launch keeps telling.
    let next = {
        let mut settings = state.settings.lock().map_err(|_| poisoned())?;
        settings.launch.gpu_pin = on;
        settings::normalise(settings.clone())
    };
    settings::save(&state.data_root, &next)?;
    *state.settings.lock().map_err(|_| poisoned())? = next;

    Ok(pin)
}

// ---- the in-game strip ----

/// What the strip shows: the session in progress, and how far away its server is.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StripState {
    /// A client process is running right now.
    pub running: bool,
    pub place: Option<u64>,
    pub name: Option<String>,
    /// `<ip>:<port>` from the handshake line, once one has happened.
    pub endpoint: Option<String>,
    pub account: Option<String>,
    /// The client's own clock at the last read, in seconds.
    pub seconds: u64,
    /// Milliseconds from process start to the join completing, when the client said so.
    ///
    /// This is the only real latency number the log offers. A TCP handshake to the game
    /// port was tried instead and it never answers: Roblox takes game traffic over UDP,
    /// so a connect attempt was measuring the absence of a service, not the distance.
    pub join_ms: Option<u64>,
    /// Why there is nothing to measure yet, said once instead of left blank.
    pub note: Option<String>,
}

#[tauri::command]
async fn strip_state(state: State<'_, AppState>) -> Result<StripState, LaunchError> {
    let root = state.data_root.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let running = launch::spawn::player_running();
        let session = receipts::live(&root);

        let account = identity::load(&root).ok().and_then(|store| {
            store.last_used.or(store.default).and_then(|id| {
                store
                    .accounts
                    .iter()
                    .find(|account| account.user_id == id)
                    .map(|account| account.display.clone())
            })
        });

        let endpoint = session
            .as_ref()
            .and_then(|receipt| receipt.endpoint.clone());
        let join_ms = session.as_ref().and_then(|receipt| receipt.join_ms);
        let note = if !running {
            None
        } else {
            match &endpoint {
                Some(_) => None,
                // Two different silences, and which one it is matters: a client that has
                // not joined yet is normal for ten seconds and a problem after five
                // minutes, while a client whose newest log belongs to an earlier launch
                // has not written anything about this one at all.
                None if session.is_none() => {
                    Some("its newest log is from an earlier launch".to_string())
                }
                None => Some("the client has not reached a server yet".to_string()),
            }
        };

        Ok(StripState {
            running,
            place: session.as_ref().and_then(|receipt| receipt.place),
            name: session.as_ref().and_then(|receipt| receipt.name.clone()),
            endpoint,
            account,
            seconds: session.as_ref().map(|receipt| receipt.seconds).unwrap_or(0),
            join_ms,
            note,
        })
    })
    .await
    .map_err(|e| worker_failed(format!("The strip could not read the session: {e}")))?
}

/// Opens the strip, or brings back the one already open.
///
/// It is a window of its own rather than a panel: a launcher that has to be in front to
/// show a ping is a launcher covering the game it is measuring.
///
/// `async` on purpose. A synchronous command runs on the main thread, and creating a
/// window asks the event loop for one, so the two wait on each other forever.
#[tauri::command]
async fn strip_open(app: AppHandle) -> Result<(), LaunchError> {
    if let Some(window) = app.get_webview_window("strip") {
        let _ = window.show();
        return Ok(());
    }

    tauri::WebviewWindowBuilder::new(&app, "strip", tauri::WebviewUrl::App("index.html".into()))
        .title("KURO")
        .inner_size(312.0, 84.0)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .build()
        .map_err(|e| worker_failed(format!("The strip window could not open: {e}")))?;

    Ok(())
}

/// Closes the strip when its own close button is used, so the button works even on a
/// window the main page no longer has a handle for.
#[tauri::command]
async fn strip_close(app: AppHandle) -> Result<(), LaunchError> {
    if let Some(window) = app.get_webview_window("strip") {
        let _ = window.close();
    }
    Ok(())
}

// ---- stage 05, flags ----

/// Everything the flags drawer needs in one answer: the catalogue's age, the
/// profiles, where a write would land, and any lease still in force.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlagsView {
    pub catalog: Option<flags::catalog::Catalog>,
    pub store: flags::Store,
    pub target: Option<flags::Target>,
    pub lease: Option<flags::Lease>,
    pub exports: Vec<flags::ExportFile>,
    /// A flag file that was put back on this start because the last run did not
    /// finish cleanly.
    pub recovered: Option<String>,
    /// The keys the client takes from a local file, so the page can say which
    /// of the person's flags will actually do anything.
    pub allowlist: &'static [&'static str],
    pub allowlist_source: &'static str,
    pub player_running: bool,
}

fn installed_clients(
    state: &State<'_, AppState>,
) -> Result<(Vec<supply::InstalledClient>, Option<String>), LaunchError> {
    let pinned = state
        .settings
        .lock()
        .map_err(|_| poisoned())?
        .supply
        .pinned
        .clone();
    let installed = supply::discover_all(&pinned, None)?;
    Ok((installed, pinned))
}

#[tauri::command]
async fn flags_view(state: State<'_, AppState>) -> Result<FlagsView, LaunchError> {
    let root = state.data_root.clone();
    let (installed, pinned) = installed_clients(&state)?;
    let recovered = state.recovered.lock().map_err(|_| poisoned())?.take();

    Ok(FlagsView {
        catalog: flags::catalog::load(&root),
        store: flags::store::load(&root)?,
        target: flags::target(&installed, &pinned).ok(),
        lease: flags::apply::lease(&root),
        exports: flags::exports(&root),
        recovered,
        allowlist: &flags::allow::KEYS,
        allowlist_source: flags::allow::SOURCE,
        player_running: launch::spawn::player_running(),
    })
}

/// Fetches Roblox's own flag list. The catalogue is what the client itself
/// reads, so a key's default here is the client's default.
#[tauri::command]
async fn flags_refresh(state: State<'_, AppState>) -> Result<flags::catalog::Catalog, LaunchError> {
    let root = state.data_root.clone();
    let pinned = {
        let settings = state.settings.lock().map_err(|_| poisoned())?;
        settings.supply.pinned.clone()
    };

    tauri::async_runtime::spawn_blocking(move || {
        let catalog = flags::catalog::refresh(&root)?;

        // The catalogue is served for the build Roblox is shipping, so the build a
        // launch would run is the label it is kept under. Two snapshots labelled "the
        // one from Tuesday" cannot answer "which keys changed between 0.748 and 0.750".
        let version = supply::discover_all(&pinned, None)
            .ok()
            .and_then(|installed| launch::client_for(&installed, &pinned))
            .map(|client| client.version.unwrap_or(client.folder));

        if let Some(version) = version {
            flags::catalog::keep_snapshot(&root, &version, &catalog)?;
        }

        Ok(catalog)
    })
    .await
    .map_err(|e| worker_failed(format!("The flag list was not refreshed: {e}")))?
}

/// Every catalogue kept so far, newest first, for a diff to pick from.
#[tauri::command]
fn flags_snapshots(state: State<'_, AppState>) -> Vec<flags::catalog::Snapshot> {
    flags::catalog::snapshots(&state.data_root)
}

/// What moved between two stored catalogues.
#[tauri::command]
fn flags_diff(
    state: State<'_, AppState>,
    from: String,
    to: String,
) -> Result<flags::catalog::Diff, LaunchError> {
    flags::catalog::diff(&state.data_root, &from, &to)
}

#[tauri::command]
fn flags_search(
    state: State<'_, AppState>,
    query: String,
    limit: Option<usize>,
) -> Result<Vec<flags::catalog::Hit>, LaunchError> {
    let catalog = flags::catalog::load(&state.data_root).unwrap_or(flags::catalog::Catalog {
        fetched: 0,
        application: String::new(),
        values: Default::default(),
    });
    Ok(flags::catalog::search(
        &catalog,
        &query,
        limit.unwrap_or(40),
    ))
}

/// Replaces one profile's whole flag set. The page sends the set it is showing,
/// so what is saved is exactly what the person can see.
#[tauri::command]
fn flags_save_profile(
    state: State<'_, AppState>,
    name: String,
    values: std::collections::BTreeMap<String, serde_json::Value>,
) -> Result<flags::Store, LaunchError> {
    for (key, value) in &values {
        flags::store::check_value(key, value)?;
    }

    let mut store = flags::store::load(&state.data_root)?;
    flags::store::upsert_profile(&mut store, &name, values)?;
    flags::store::save(&state.data_root, &store)?;
    Ok(store)
}

#[tauri::command]
fn flags_delete_profile(
    state: State<'_, AppState>,
    name: String,
) -> Result<flags::Store, LaunchError> {
    let mut store = flags::store::load(&state.data_root)?;
    flags::store::drop_profile(&mut store, &name);
    flags::store::save(&state.data_root, &store)?;
    Ok(store)
}

/// Sets one slot of the scope chain. `profile` of `None` clears that slot.
#[tauri::command]
fn flags_set_scope(
    state: State<'_, AppState>,
    slot: String,
    id: Option<u64>,
    profile: Option<String>,
) -> Result<flags::Store, LaunchError> {
    let mut store = flags::store::load(&state.data_root)?;

    if let Some(name) = &profile {
        if flags::store::profile_named(&store, name).is_none() {
            return Err(LaunchError::new(
                FailureCode::NotFound,
                format!("There is no profile called {name}."),
            ));
        }
    }

    match slot.as_str() {
        "global" => store.scopes.global = profile,
        "account" => match (id, profile) {
            (Some(id), Some(name)) => {
                store.scopes.accounts.insert(id.to_string(), name);
            }
            (Some(id), None) => {
                store.scopes.accounts.remove(&id.to_string());
            }
            _ => {
                return Err(LaunchError::new(
                    FailureCode::NotFound,
                    "An account scope needs an account.",
                ))
            }
        },
        "game" => match (id, profile) {
            (Some(id), Some(name)) => {
                store.scopes.games.insert(id.to_string(), name);
            }
            (Some(id), None) => {
                store.scopes.games.remove(&id.to_string());
            }
            _ => {
                return Err(LaunchError::new(
                    FailureCode::NotFound,
                    "A game scope needs a place id.",
                ))
            }
        },
        other => {
            return Err(LaunchError::new(
                FailureCode::NotFound,
                format!("There is no {other} scope."),
            ))
        }
    }

    flags::store::save(&state.data_root, &store)?;
    Ok(store)
}

/// The resolved chain for one account and one place, with provenance per row.
#[tauri::command]
fn flags_resolve(
    state: State<'_, AppState>,
    account: Option<u64>,
    place: Option<u64>,
) -> Result<Vec<flags::Row>, LaunchError> {
    let store = flags::store::load(&state.data_root)?;
    Ok(flags::store::resolve(&store, account, place))
}

/// Writes the resolved flags now, outside a launch. A live client makes this a
/// refusal, because the file is read at boot and would not reach that session.
#[tauri::command]
fn flags_apply(
    state: State<'_, AppState>,
    account: Option<u64>,
    place: Option<u64>,
) -> Result<flags::Lease, LaunchError> {
    if launch::spawn::player_running() {
        return Err(LaunchError::new(
            FailureCode::AlreadyRunning,
            "A client is running, and it read its flags when it started. Close it first.",
        )
        .with_action("Close Roblox"));
    }

    let store = flags::store::load(&state.data_root)?;
    let rows = flags::store::resolve(&store, account, place);
    if rows.is_empty() {
        return Err(LaunchError::new(
            FailureCode::NotFound,
            "No profile sets any flag for that account and place, so there is nothing to write.",
        )
        .with_action("Add a flag"));
    }

    let (installed, pinned) = installed_clients(&state)?;
    let target = flags::target(&installed, &pinned)?;
    flags::apply::apply(&state.data_root, std::path::Path::new(&target.path), &rows)
}

#[tauri::command]
fn flags_revert(state: State<'_, AppState>) -> Result<Option<String>, LaunchError> {
    flags::apply::revert(&state.data_root)
}

/// One page of the shelf catalogue behind Home and the charts.
///
/// No session: this endpoint answers anonymously, which is why the shelf stack can draw
/// before anyone signs in.
#[tauri::command]
async fn discovery_explore(
    state: State<'_, AppState>,
    cursor: Option<String>,
) -> Result<discovery::Explore, LaunchError> {
    let budget = state.budget.clone();
    let cache = state.cache.clone();
    tauri::async_runtime::spawn_blocking(move || {
        discovery::explore(&budget, &cache, cursor.as_deref())
    })
    .await
    .map_err(|e| worker_failed(format!("The shelf catalogue was not read: {e}")))?
}

/// The home feed, hydrated into cards the grid can draw.
///
/// Needs the session, because Roblox builds this feed for a signed-in account. The
/// catalogue above does not, which is why Home no longer starts here.
#[tauri::command]
async fn discovery_home(state: State<'_, AppState>) -> Result<discovery::Feed, LaunchError> {
    let root = state.data_root.clone();
    let chosen = identity::load(&root).ok().and_then(|store| {
        store
            .default
            .or_else(|| store.accounts.first().map(|a| a.user_id))
    });

    let cookie = match chosen {
        Some(user) => identity::cookie_for(&root, user).ok(),
        None => None,
    };

    let budget = state.budget.clone();
    let cache = state.cache.clone();
    tauri::async_runtime::spawn_blocking(move || {
        discovery::home(&budget, &cache, cookie.as_deref())
    })
    .await
    .map_err(|e| worker_failed(format!("The home feed was not read: {e}")))?
}

/// Games or people for one query. One call per search, because the endpoint
/// allows four a minute and the cache answers repeats for three.
#[tauri::command]
async fn discovery_search(
    state: State<'_, AppState>,
    term: String,
    people: bool,
) -> Result<discovery::Search, LaunchError> {
    let cookie = default_cookie(&state.data_root);

    let budget = state.budget.clone();
    let cache = state.cache.clone();
    tauri::async_runtime::spawn_blocking(move || {
        discovery::search(&budget, &cache, cookie.as_deref(), &term, people)
    })
    .await
    .map_err(|e| worker_failed(format!("The search was not answered: {e}")))?
}

/// The session this machine spends when a call belongs to an account: the default one,
/// or the first saved. Every signed-in command reads it the same way.
fn default_cookie(root: &std::path::Path) -> Option<String> {
    let store = identity::load(root).ok()?;
    let user = store
        .default
        .or_else(|| store.accounts.first().map(|a| a.user_id))?;
    identity::cookie_for(root, user).ok()
}

/// One game, for the detail page.
#[tauri::command]
async fn discovery_game(
    state: State<'_, AppState>,
    universe: u64,
) -> Result<discovery::GameDetail, LaunchError> {
    let cookie = default_cookie(&state.data_root);
    let budget = state.budget.clone();
    let cache = state.cache.clone();

    tauri::async_runtime::spawn_blocking(move || {
        discovery::game(&budget, &cache, cookie.as_deref(), universe)
    })
    .await
    .map_err(|e| worker_failed(format!("That game was not read: {e}")))?
}

/// The public server list. Three a minute, so only a deliberate ask reaches it.
#[tauri::command]
async fn discovery_servers(
    state: State<'_, AppState>,
    place: u64,
) -> Result<discovery::Servers, LaunchError> {
    let budget = state.budget.clone();
    let cache = state.cache.clone();
    tauri::async_runtime::spawn_blocking(move || discovery::servers(&budget, &cache, place))
        .await
        .map_err(|e| worker_failed(format!("The server list was not read: {e}")))?
}

/// The badges under a game's description. Anonymous, so no session is needed and
/// none is sent.
#[tauri::command]
async fn discovery_badges(
    state: State<'_, AppState>,
    universe: u64,
) -> Result<discovery::Badges, LaunchError> {
    let budget = state.budget.clone();
    let cache = state.cache.clone();
    tauri::async_runtime::spawn_blocking(move || discovery::badges(&budget, &cache, universe))
        .await
        .map_err(|e| worker_failed(format!("The badge list was not read: {e}")))?
}

/// What Roblox recommends after a game. Chosen by the account, so the default
/// account's session is used when there is one.
#[tauri::command]
async fn discovery_similar(
    state: State<'_, AppState>,
    universe: u64,
) -> Result<discovery::Similar, LaunchError> {
    let cookie = default_cookie(&state.data_root);
    let budget = state.budget.clone();
    let cache = state.cache.clone();

    tauri::async_runtime::spawn_blocking(move || {
        discovery::similar(&budget, &cache, cookie.as_deref(), universe)
    })
    .await
    .map_err(|e| worker_failed(format!("The recommendations were not read: {e}")))?
}

/// The private servers this account owns for a place, and whether the game offers
/// them at all. Nine calls a minute, so the page asks once and keeps the answer.
#[tauri::command]
async fn discovery_private_servers(
    state: State<'_, AppState>,
    universe: u64,
    place: u64,
) -> Result<discovery::Privates, LaunchError> {
    let cookie = default_cookie(&state.data_root);
    let budget = state.budget.clone();
    let cache = state.cache.clone();

    tauri::async_runtime::spawn_blocking(move || {
        discovery::private_servers(&budget, &cache, cookie.as_deref(), universe, place)
    })
    .await
    .map_err(|e| worker_failed(format!("The private servers were not read: {e}")))?
}

/// Whether this account has starred the game. A read, but a session one.
#[tauri::command]
async fn discovery_favourite(
    state: State<'_, AppState>,
    universe: u64,
) -> Result<discovery::Favourite, LaunchError> {
    let cookie = default_cookie(&state.data_root);
    let budget = state.budget.clone();
    let cache = state.cache.clone();

    tauri::async_runtime::spawn_blocking(move || {
        discovery::favourite_state(&budget, &cache, cookie.as_deref(), universe)
    })
    .await
    .map_err(|e| worker_failed(format!("The star was not read: {e}")))?
}

/// Set or clear the star. The only write this app makes against an account, and it is
/// one press away from being undone, so the page states the new value from the answer.
#[tauri::command]
async fn discovery_favourite_set(
    state: State<'_, AppState>,
    universe: u64,
    starred: bool,
) -> Result<discovery::Favourite, LaunchError> {
    let cookie = default_cookie(&state.data_root);
    let budget = state.budget.clone();
    let cache = state.cache.clone();

    tauri::async_runtime::spawn_blocking(move || {
        discovery::set_favourite(&budget, &cache, cookie.as_deref(), universe, starred)
    })
    .await
    .map_err(|e| worker_failed(format!("The star was not set: {e}")))?
}

/// One page of the account's favourites, hydrated into the same cards every other
/// grid draws. Favourites are public, so this does not need the session.
#[tauri::command]
async fn library_favorites(
    state: State<'_, AppState>,
    user_id: u64,
    cursor: Option<String>,
) -> Result<discovery::Shelf, LaunchError> {
    let budget = state.budget.clone();
    let cache = state.cache.clone();
    tauri::async_runtime::spawn_blocking(move || {
        discovery::favorites(&budget, &cache, user_id, cursor.as_deref())
    })
    .await
    .map_err(|e| worker_failed(format!("Your favourites were not read: {e}")))?
}

/// What this machine launched, newest first.
#[tauri::command]
async fn library_recent(state: State<'_, AppState>) -> Result<library::Log, LaunchError> {
    let budget = state.budget.clone();
    let cache = state.cache.clone();
    let root = state.data_root.clone();
    // The read is cheap; the names behind it are two anonymous calls per place, made once
    // and cached for a day. Off the main thread, because an entry with no name must never
    // be able to stall the window.
    tauri::async_runtime::spawn_blocking(move || {
        library::enrich(&cache, &budget, library::load(&root))
    })
    .await
    .map_err(|e| worker_failed(format!("The play log was not read: {e}")))
}

/// The wide art for one game, for the two places with room to show it.
#[tauri::command]
async fn game_hero(
    state: State<'_, AppState>,
    universe: u64,
) -> Result<Option<String>, LaunchError> {
    let budget = state.budget.clone();
    let cache = state.cache.clone();
    tauri::async_runtime::spawn_blocking(move || discovery::hero(&budget, &cache, universe))
        .await
        .map_err(|e| worker_failed(format!("The game art was not read: {e}")))
}

/// Records a launch that actually started. Called after `launch_start` answers,
/// because the page is what knows which game a place belongs to.
#[tauri::command]
fn library_record(
    state: State<'_, AppState>,
    entry: library::Played,
) -> Result<library::Log, LaunchError> {
    library::record(&state.data_root, entry)
}

#[tauri::command]
fn library_clear(state: State<'_, AppState>) -> Result<library::Log, LaunchError> {
    library::clear(&state.data_root)
}

/// Every client launch this machine still has a log for, newest first.
///
/// The logs are Roblox's, the reading is ours: see `receipts` for which lines carry
/// the facts and which do not exist in a log at all.
#[tauri::command]
fn receipts_scan(state: State<'_, AppState>) -> Result<Vec<receipts::Receipt>, LaunchError> {
    let list = receipts::scan(&state.data_root)?;
    // Every read of the log folder also folds what it found into the ledger, because
    // the logs are what rotate and the ledger is what survives that. A ledger that
    // cannot be written must not cost the page its receipts: the card reports its own
    // failure when it is asked for one.
    let _ = ledger::absorb(&state.data_root, &list);
    Ok(list)
}

/// The playtime ledger: totals the log folder cannot hold any more.
#[tauri::command]
fn ledger_view(state: State<'_, AppState>) -> Result<ledger::Ledger, LaunchError> {
    ledger::view(&state.data_root)
}

/// Resolves place ids to names for the Sessions page, and remembers every answer.
///
/// Best effort: the page works without it, and a refusal from Roblox leaves the row
/// showing the id rather than an error nobody can act on.
#[tauri::command]
fn receipts_names(
    state: State<'_, AppState>,
    places: Vec<u64>,
) -> std::collections::HashMap<u64, String> {
    receipts::names(&state.data_root, &places)
}

/// Opens one client log in whatever the machine uses for `.log` files.
///
/// The page supplies the path, so it is checked rather than trusted: it has to
/// resolve inside Roblox's own log folder and end in `.log`. A reader that opens
/// any path the front end names is a reader that opens anything.
#[tauri::command]
fn receipts_open(path: String) -> Result<(), LaunchError> {
    let file = std::path::PathBuf::from(&path)
        .canonicalize()
        .map_err(|e| {
            LaunchError::new(
                FailureCode::NotFound,
                format!("That log is not there any more: {e}"),
            )
        })?;

    let dir = receipts::logs_dir()
        .and_then(|dir| dir.canonicalize().ok())
        .ok_or_else(|| {
            LaunchError::new(FailureCode::NotFound, "Roblox's log folder was not found.")
        })?;

    if !file.starts_with(&dir) || file.extension().and_then(|ext| ext.to_str()) != Some("log") {
        return Err(LaunchError::new(
            FailureCode::NotFound,
            "That path is not a client log.",
        ));
    }

    std::process::Command::new("explorer")
        .arg(&file)
        .spawn()
        .map(|_| ())
        .map_err(|e| {
            LaunchError::new(
                FailureCode::Internal,
                format!("The log could not be opened: {e}"),
            )
        })
}

/// The friend list with names, faces and live presence.
///
/// Needs the session for the list itself; presence is anonymous. The list is cached
/// for two minutes because it allows twenty calls a minute, and presence is not cached
/// because it is the only part that changes.
#[tauri::command]
async fn friends_roster(state: State<'_, AppState>) -> Result<social::Roster, LaunchError> {
    let root = state.data_root.clone();
    let chosen = identity::load(&root)
        .ok()
        .and_then(|store| {
            store
                .default
                .or_else(|| store.accounts.first().map(|a| a.user_id))
        })
        .ok_or_else(|| {
            LaunchError::new(
                FailureCode::SessionExpired,
                "The friend list belongs to an account and this machine has none.",
            )
            .with_action("Add an account")
        })?;

    let cookie = identity::cookie_for(&root, chosen)?;
    let budget = state.budget.clone();
    let cache = state.cache.clone();

    tauri::async_runtime::spawn_blocking(move || social::roster(&budget, &cache, &cookie, chosen))
        .await
        .map_err(|e| worker_failed(format!("The friend list was not read: {e}")))?
}

// ---- the stage ----

/// Every account on this machine, on its pad, with the figure Roblox renders now.
///
/// The pads come from the local account store, so this page draws with no network at
/// all; the figures and the presence are the only two things that ask Roblox, and both
/// degrade to "a pad with a name on it" rather than to an empty page.
#[tauri::command]
async fn stage_view(state: State<'_, AppState>) -> Result<social::StageView, LaunchError> {
    let root = state.data_root.clone();
    let store = identity::load(&root)?;
    let chosen = store
        .default
        .or_else(|| store.accounts.first().map(|account| account.user_id));

    // One session covers the whole presence batch. A dead cookie is not a reason to
    // draw an empty stage, so the failure is left to the note the view carries.
    let cookie = chosen.and_then(|account| identity::cookie_for(&root, account).ok());

    let seats: Vec<social::Seat> = store
        .accounts
        .iter()
        .map(|account| social::Seat {
            user: account.user_id,
            name: account.name.clone(),
            display: account.display.clone(),
            health: account.health.clone(),
            default: Some(account.user_id) == chosen,
        })
        .collect();

    let budget = state.budget.clone();
    let cache = state.cache.clone();

    tauri::async_runtime::spawn_blocking(move || {
        social::stage(&budget, &cache, cookie.as_deref(), &seats)
    })
    .await
    .map_err(|e| worker_failed(format!("The stage was not read: {e}")))
}

/// A destination the stage can offer without asking Roblox anything.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StagePlace {
    pub place: u64,
    pub universe: u64,
    pub name: String,
    /// Unix seconds of the last launch that named it.
    pub at: u64,
}

/// The places this machine has already named, newest first.
#[tauri::command]
fn stage_places(state: State<'_, AppState>) -> Vec<StagePlace> {
    receipts::known_places(&state.data_root)
        .into_iter()
        .map(|(place, universe, name, at)| StagePlace {
            place,
            universe,
            name,
            at,
        })
        .collect()
}

/// What happened to one pad in a squad launch.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SquadPad {
    pub account: u64,
    pub name: String,
    pub display: String,
    pub ok: bool,
    /// The mode that ran, or the sentence that stopped it. Never empty.
    pub detail: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Squad {
    pub attempted: usize,
    pub started: usize,
    pub pads: Vec<SquadPad>,
    /// True when the same destination was handed to more than one pad.
    pub shared: bool,
}

/// Hands one destination to every pad on the stage.
///
/// Sequential on purpose: each launch mints its own ticket, resolves its own build and
/// spawns its own process, and two bootstrappers racing on one install write the same
/// files. The gap between them is the bootstrapper's, not a guess at a loading time.
///
/// A failure is per pad rather than per press, because the common case is the third pad
/// being refused while the first two are already in a game. The page keeps the ones that
/// ran and says what stopped the rest.
#[tauri::command]
async fn stage_launch(
    app: AppHandle,
    state: State<'_, AppState>,
    target: String,
    accounts: Vec<u64>,
) -> Result<Squad, LaunchError> {
    if accounts.is_empty() {
        return Err(LaunchError::new(
            FailureCode::NotFound,
            "No pad is on the stage, so there is nothing to start.",
        )
        .with_action("Leave an account on a pad"));
    }

    // Said before the first ticket, because the failure it prevents is the confusing
    // one: pad one starts, pad two focuses pad one's window and reports nothing.
    let multi = state
        .settings
        .lock()
        .map_err(|_| poisoned())?
        .launch
        .multi_instance;
    if accounts.len() > 1 && !multi {
        return Err(LaunchError::new(
            FailureCode::MutexHeld,
            "More than one pad means more than one Roblox at a time, and that switch is off.",
        )
        .with_action("Allow more than one game"));
    }

    let root = state.data_root.clone();
    let store = identity::load(&root)?;

    let mut pads = Vec::with_capacity(accounts.len());
    let mut started = 0usize;

    for (index, account) in accounts.iter().enumerate() {
        let named = store.accounts.iter().find(|row| row.user_id == *account);
        let name = named.map(|row| row.name.clone()).unwrap_or_default();
        let display = named.map(|row| row.display.clone()).unwrap_or_default();

        if index > 0 {
            // The client's bootstrapper takes the install's files before it starts the
            // game, and two of them at once is a corrupt update rather than a squad.
            tauri::async_runtime::spawn_blocking(|| {
                std::thread::sleep(std::time::Duration::from_millis(1_200))
            })
            .await
            .ok();
        }

        let answer = run_launch(
            &app,
            state.inner(),
            RunRequest {
                target: target.clone(),
                user_id: Some(*account),
                flags: None,
                client: None,
                after: profiles::After::Stay,
            },
        )
        .await;

        match answer {
            Ok(launched) => {
                started += 1;
                pads.push(SquadPad {
                    account: *account,
                    name,
                    display,
                    ok: true,
                    detail: if launched.reused {
                        "Already running".to_string()
                    } else {
                        launched.mode_label.clone()
                    },
                });
            }
            Err(failure) => pads.push(SquadPad {
                account: *account,
                name,
                display,
                ok: false,
                detail: failure.message,
            }),
        }
    }

    Ok(Squad {
        attempted: accounts.len(),
        started,
        shared: accounts.len() > 1,
        pads,
    })
}

// ---- a player's profile ----

/// One account's page: who they are, who they are with, and what they made.
///
/// The session is optional here, and it buys presence for a user an anonymous caller
/// cannot see. Everything else on the page is public, which is the point: a stranger's
/// profile opens before anybody signs in.
#[tauri::command]
async fn user_profile(
    state: State<'_, AppState>,
    user: u64,
) -> Result<profile::Profile, LaunchError> {
    let root = state.data_root.clone();
    let chosen = identity::load(&root).ok().and_then(|store| {
        store
            .default
            .or_else(|| store.accounts.first().map(|account| account.user_id))
    });
    let cookie = chosen.and_then(|account| identity::cookie_for(&root, account).ok());

    let budget = state.budget.clone();
    let cache = state.cache.clone();

    tauri::async_runtime::spawn_blocking(move || {
        profile::profile(&budget, &cache, cookie.as_deref(), user)
    })
    .await
    .map_err(|e| worker_failed(format!("The profile was not read: {e}")))?
}

// ---- the assistant ----

/// What the page is allowed to know: the endpoint, the model, and whether a key is
/// set. The key itself never crosses this boundary.
#[tauri::command]
fn assistant_config(state: State<'_, AppState>) -> Result<assistant::Connection, LaunchError> {
    let saved = {
        let settings = state.settings.lock().map_err(|_| poisoned())?;
        settings.assistant.clone()
    };
    Ok(assistant::resolve(&saved).connection())
}

/// The models the endpoint serves, for the picker in Settings.
#[tauri::command]
async fn assistant_models(state: State<'_, AppState>) -> Result<Vec<String>, LaunchError> {
    let saved = {
        let settings = state.settings.lock().map_err(|_| poisoned())?;
        settings.assistant.clone()
    };
    let resolved = assistant::resolve(&saved);
    tauri::async_runtime::spawn_blocking(move || assistant::models(&resolved))
        .await
        .map_err(|e| worker_failed(format!("The model list was not read: {e}")))?
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct AssistantInput {
    base_url: String,
    model: String,
    /// `Some` replaces the stored key, `None` keeps it. Clearing is an empty string,
    /// so "leave it alone" and "remove it" are different requests.
    key: Option<String>,
}

#[tauri::command]
fn assistant_save(
    state: State<'_, AppState>,
    input: AssistantInput,
) -> Result<assistant::Connection, LaunchError> {
    let mut next = {
        let settings = state.settings.lock().map_err(|_| poisoned())?;
        settings.clone()
    };

    next.assistant.base_url = input.base_url.trim().to_string();
    next.assistant.model = input.model.trim().to_string();

    if let Some(key) = input.key {
        let key = key.trim();
        if key.is_empty() {
            next.assistant.key_sealed.clear();
        } else {
            // Sealed with the same DPAPI vault as a session cookie, so the file on
            // disk holds no usable credential.
            let sealed = identity::vault::seal(key)?;
            next.assistant.key_sealed = identity::hex(&sealed);
        }
    }

    let next = settings::normalise(next);
    settings::save(&state.data_root, &next)?;
    {
        let mut guard = state.settings.lock().map_err(|_| poisoned())?;
        *guard = next.clone();
    }
    Ok(assistant::resolve(&next.assistant).connection())
}

/// One answer, streamed. Deltas arrive on `assistant:delta` while this is in
/// flight; the return value is only the tail of it, a duration and a size.
#[tauri::command]
async fn assistant_send(
    app: AppHandle,
    state: State<'_, AppState>,
    request: assistant::SendRequest,
) -> Result<assistant::Finished, LaunchError> {
    let saved = {
        let settings = state.settings.lock().map_err(|_| poisoned())?;
        settings.assistant.clone()
    };
    let resolved = assistant::resolve(&saved);
    let system = assistant::system_prompt(&request.context);

    state
        .cancel
        .store(false, std::sync::atomic::Ordering::SeqCst);
    let cancel = state.cancel.clone();
    let started = std::time::Instant::now();
    let turns = request.turns;

    let chars = tauri::async_runtime::spawn_blocking(move || {
        let emitter = app.clone();
        assistant::stream(&resolved, &system, &turns, cancel, |text| {
            let _ = emitter.emit(
                assistant::DELTA,
                assistant::StreamedDelta {
                    text: text.to_string(),
                },
            );
        })
    })
    .await
    .map_err(|e| worker_failed(format!("The assistant stopped answering: {e}")))??;

    Ok(assistant::Finished {
        ms: assistant::elapsed(started),
        chars,
    })
}

/// Stop reading the current answer. The socket closes at the next delta boundary.
#[tauri::command]
fn assistant_stop(state: State<'_, AppState>) {
    state
        .cancel
        .store(true, std::sync::atomic::Ordering::SeqCst);
}

/// What is left of each allowance, so a screen can say why a button is waiting.
#[tauri::command]
fn discovery_budget(state: State<'_, AppState>) -> Vec<(String, usize, usize)> {
    state.budget.head_room(&[
        discovery::Class::Feed,
        discovery::Class::Search,
        discovery::Class::Games,
        discovery::Class::Servers,
        discovery::Class::Badges,
        discovery::Class::Private,
        discovery::Class::Thumbs,
        discovery::Class::Library,
        discovery::Class::Friends,
        discovery::Class::Presence,
    ])
}

#[tauri::command]
fn flags_export(state: State<'_, AppState>, name: String) -> Result<String, LaunchError> {
    let store = flags::store::load(&state.data_root)?;
    let profile = flags::store::profile_named(&store, &name).ok_or_else(|| {
        LaunchError::new(
            FailureCode::NotFound,
            format!("There is no profile called {name}."),
        )
    })?;
    let file = flags::export(&state.data_root, profile)?;
    Ok(file.to_string_lossy().to_string())
}

#[tauri::command]
fn flags_import(path: String) -> Result<flags::Imported, LaunchError> {
    flags::import(std::path::Path::new(&path))
}

/// Opens the Roblox versions folder, so a person can see what the screen is
/// describing without being handed a path to paste somewhere.
#[tauri::command]
fn open_versions_root() -> Result<(), LaunchError> {
    let root = supply::versions_root()?;
    std::process::Command::new("explorer")
        .arg(&root)
        .spawn()
        .map(|_| ())
        .map_err(|e| {
            LaunchError::new(
                FailureCode::Internal,
                format!("Explorer could not open the versions folder: {e}"),
            )
        })
}

/// Finds one client folder in whichever root holds it.
fn locate(folder: &str) -> Result<std::path::PathBuf, LaunchError> {
    for root in supply::roots() {
        let candidate = std::path::PathBuf::from(&root.path).join(folder);
        if candidate.is_dir() {
            return Ok(candidate);
        }
    }
    Err(LaunchError::new(
        FailureCode::ClientMissing,
        format!("{folder} is no longer in any versions folder."),
    ))
}

fn pinned_now(state: &State<'_, AppState>) -> Result<Option<String>, LaunchError> {
    Ok(state
        .settings
        .lock()
        .map_err(|_| poisoned())?
        .supply
        .pinned
        .clone())
}

/// Everything the versions screen needs, read from disk. No network.
#[tauri::command]
fn supply_snapshot(state: State<'_, AppState>) -> Result<Snapshot, LaunchError> {
    let pinned = pinned_now(&state)?;
    supply::snapshot(&state.supply, &pinned)
}

/// Asks Roblox what is LIVE for both clients, then returns a fresh snapshot.
///
/// A failure on the Player lookup fails the call, because that is the client a
/// person actually launches. A Studio failure must not hide a working Player
/// answer, so it is dropped rather than surfaced.
#[tauri::command]
async fn supply_refresh(state: State<'_, AppState>) -> Result<Snapshot, LaunchError> {
    let supply = state.supply.clone();
    let pinned = pinned_now(&state)?;

    tauri::async_runtime::spawn_blocking(move || {
        let live = supply::resolve(Kind::Player, "LIVE")?;
        supply.remember(Kind::Player, &live);

        if let Ok(studio) = supply::resolve(Kind::Studio, "LIVE") {
            supply.remember(Kind::Studio, &studio);
        }

        supply::snapshot(&supply, &pinned)
    })
    .await
    .map_err(|e| worker_failed(format!("The version check did not finish: {e}")))?
}

/// Installs one deployment and returns the snapshot after it lands.
#[tauri::command]
async fn supply_install(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: Kind,
    upload: String,
    method: Method,
) -> Result<Snapshot, LaunchError> {
    let supply = state.supply.clone();
    let pinned = pinned_now(&state)?;
    supply.begin();

    tauri::async_runtime::spawn_blocking(move || {
        let report = |phase: &str, label: String, done: u64, total: u64| {
            let _ = app.emit(
                EVENT,
                Progress {
                    phase: phase.to_string(),
                    label,
                    done,
                    total,
                },
            );
        };

        supply::install::run(&report, &supply.cancel, kind, &upload, method)?;
        supply::snapshot(&supply, &pinned)
    })
    .await
    .map_err(|e| worker_failed(format!("The install did not finish: {e}")))?
}

#[tauri::command]
fn supply_cancel(state: State<'_, AppState>) {
    state.supply.request_cancel();
}

/// Pins or unpins one client folder. Returns the stored settings so the screen
/// reflects what was actually written, not what was asked for.
#[tauri::command]
fn supply_pin(state: State<'_, AppState>, folder: Option<String>) -> Result<Settings, LaunchError> {
    let mut guard = state.settings.lock().map_err(|_| poisoned())?;
    let mut next = guard.clone();
    next.supply.pinned = folder;
    settings::save(&state.data_root, &next)?;
    *guard = next.clone();
    Ok(next)
}

/// What a prune would remove, without removing anything.
#[tauri::command]
fn supply_prune_plan(state: State<'_, AppState>) -> Result<supply::prune::Plan, LaunchError> {
    let pinned = pinned_now(&state)?;
    let live = state.supply.cached(Kind::Player);
    let installed = supply::discover_all(&pinned, live.as_ref().map(|l| l.upload.as_str()))?;
    Ok(supply::prune::plan(&installed))
}

#[tauri::command]
async fn supply_prune(state: State<'_, AppState>) -> Result<PruneResult, LaunchError> {
    let pinned = pinned_now(&state)?;
    let supply = state.supply.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let live = supply.cached(Kind::Player);
        let installed = supply::discover_all(&pinned, live.as_ref().map(|l| l.upload.as_str()))?;
        Ok(supply::prune::run(&installed, &pinned))
    })
    .await
    .map_err(|e| worker_failed(format!("The prune did not finish: {e}")))?
}

/// Removes exactly one client folder, and refuses the ones that must survive.
///
/// This is separate from the prune on purpose: a button on one row must never
/// be able to delete the other rows, so it takes the folder it was pressed on
/// and nothing else.
#[tauri::command]
async fn supply_remove(
    state: State<'_, AppState>,
    folder: String,
) -> Result<Snapshot, LaunchError> {
    let pinned = pinned_now(&state)?;
    let supply = state.supply.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let path = locate(&folder)?;

        if supply
            .cached(Kind::Player)
            .is_some_and(|live| live.upload == folder)
        {
            return Err(LaunchError::new(
                FailureCode::AlreadyRunning,
                format!("{folder} is the version Roblox is serving, so it was not removed."),
            ));
        }

        supply::prune::remove(&path, &folder, &pinned)?;
        supply::snapshot(&supply, &pinned)
    })
    .await
    .map_err(|e| worker_failed(format!("The removal did not finish: {e}")))?
}

/// Re-hashes a client against the baseline written when Kuro installed it.
#[tauri::command]
async fn supply_verify(folder: String) -> Result<VerifyReport, LaunchError> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = locate(&folder)?;
        if !path.is_dir() {
            return Err(LaunchError::new(
                FailureCode::ClientMissing,
                format!("{folder} is no longer in the versions folder."),
            ));
        }
        supply::install::verify(&path)
    })
    .await
    .map_err(|e| worker_failed(format!("The check did not finish: {e}")))?
}

/// Fetches only the archives that own a damaged file and unpacks them over the
/// existing install. This repairs one folder in place and never touches another.
#[tauri::command]
async fn supply_repair(
    app: AppHandle,
    state: State<'_, AppState>,
    folder: String,
) -> Result<VerifyReport, LaunchError> {
    let supply = state.supply.clone();
    supply.begin();

    tauri::async_runtime::spawn_blocking(move || {
        let path = locate(&folder)?;
        if !path.is_dir() {
            return Err(LaunchError::new(
                FailureCode::ClientMissing,
                format!("{folder} is no longer in the versions folder."),
            ));
        }

        let before = supply::install::verify(&path)?;
        if !before.tracked {
            return Err(LaunchError::new(
                FailureCode::ClientMissing,
                "Kuro did not install this folder, so it has no hashes to repair against.",
            )
            .with_action("Install it again with Kuro"));
        }
        if before.clean() {
            return Ok(before);
        }

        let holds_a_client = [Kind::Player, Kind::Studio]
            .into_iter()
            .any(|kind| path.join(kind.executable()).is_file());
        if !holds_a_client {
            return Err(LaunchError::new(
                FailureCode::ClientMissing,
                format!("{folder} no longer holds a client."),
            ));
        }

        let report = |phase: &str, label: String, done: u64, total: u64| {
            let _ = app.emit(
                EVENT,
                Progress {
                    phase: phase.to_string(),
                    label,
                    done,
                    total,
                },
            );
        };

        supply::install::repair(&report, &supply.cancel, &folder, &before.packages)?;
        supply::install::verify(&path)
    })
    .await
    .map_err(|e| worker_failed(format!("The repair did not finish: {e}")))?
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }

            // A link that opened a second copy of the app belongs to the copy that is
            // already running. A `kuro://` party lands on the Launch page; a Roblox link
            // is read, launched, or handed to Roblox's own handler, and the event tells
            // the page to look.
            route_args(app, &args);
        }))
        // Size and position are restored; visibility is not. The plugin saves
        // `visible: true` with the geometry, and restoring that showed this
        // window at its full size for a frame before the opening shrank it,
        // which is exactly the flash the hidden start exists to prevent.
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::all()
                        & !tauri_plugin_window_state::StateFlags::VISIBLE,
                )
                .build(),
        )
        .setup(|app| {
            let root = settings::data_root()?;
            std::fs::create_dir_all(&root)?;

            // A settings file that cannot be read must not stop the app from
            // starting. The defaults take over and the UI is told why, so the
            // person still has a way out.
            let (loaded, settings_error) = match settings::load(&root) {
                Ok(settings) => (settings, None),
                Err(error) => {
                    eprintln!("settings could not be read: {error}");
                    (Settings::default(), Some(error))
                }
            };

            // A crash mid-install leaves a staging folder behind. Clearing it
            // here means the next install starts from a known state.
            if let Ok(versions) = supply::versions_root() {
                if versions.is_dir() {
                    supply::install::sweep(&versions);
                }
            }

            // The window is created hidden and stays hidden until the page asks
            // for it, which is what keeps a full-size frame from flashing before
            // the opening scene is ready.
            //
            // The safety net matters more than it looks: if the page never asks,
            // whether from a script error or a webview that failed to start, an
            // app that shows no window at all is unrecoverable. Three seconds
            // later the window appears at its default size instead.
            let opened = Arc::new(AtomicBool::new(false));
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unmaximize();
                let flag = opened.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    if !flag.load(Ordering::SeqCst) {
                        let _ = window.show();
                        let _ = window.center();
                    }
                });
            }

            // The switch may already be on from a previous run, and a launch
            // right after start must find the mutex already held.
            let singleton = if loaded.launch.multi_instance {
                launch::spawn::hold_singleton().ok()
            } else {
                None
            };

            // A lease left behind means the last run ended before it could put
            // the client's own settings back. Restoring here is what makes the
            // crash path real rather than aspirational.
            let recovered = flags::apply::revert(&root).ok().flatten();

            // A link that started this process arrives as a command-line argument and is
            // routed once the state exists, below, through the same path a second launch
            // takes.
            let args: Vec<String> = std::env::args().collect();
            let started_by_link = handover::incoming(&args).is_some();

            // Owning Roblox's schemes is a claim against an installer that rewrites them
            // on every client update, so it is re-stated on each start rather than assumed
            // to have survived.
            let handover_note = if loaded.handover.takeover {
                match current_exe().map(|exe| handover::reassert(&exe)) {
                    Ok(Ok(rewritten)) if !rewritten.is_empty() => Some(format!(
                        "Roblox pointed the {} link at its own launcher again, and this build took it back.",
                        rewritten.join(" and ")
                    )),
                    Ok(Err(error)) => Some(error.message),
                    Err(error) => Some(error.message),
                    _ => None,
                }
            } else {
                None
            };

            app.manage(AppState {
                data_root: root,
                settings: Mutex::new(loaded),
                settings_error,
                singleton: Mutex::new(singleton),
                recovered: Mutex::new(recovered),
                supply: SupplyState::default(),
                pending_link: Mutex::new(None),
                pending_native: Mutex::new(None),
                handover_note: Mutex::new(handover_note),
                started_by_link,
                presence: Mutex::new(presence::Status::default()),
                budget: std::sync::Arc::new(discovery::Budget::default()),
                cache: std::sync::Arc::new(discovery::Cache::default()),
                opened,
                cancel: std::sync::Arc::new(AtomicBool::new(false)),
            });
            // The command line is routed now that the state exists, so a link that started
            // this process lands in the same slot a second launch uses.
            route_args(app.handle(), &args);

            // Presence is one connection and one socket, so it is one thread. It reads the
            // settings each tick, which is why switching it off needs no message.
            presence::spawn(app.handle().clone());

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            robux_balance,
            settings_load,
            settings_save,
            settings_reset,
            open_data_root,
            open_versions_root,
            open_site,
            accounts_list,
            accounts_import,
            accounts_check,
            accounts_remove,
            accounts_default,
            quicklogin_start,
            quicklogin_poll,
            quicklogin_cancel,
            quicklogin_finish,
            launch_read,
            launch_start,
            launch_link,
            launch_multi_instance,
            launch_state,
            link_state,
            link_register,
            link_unregister,
            link_take,
            link_for,
            handover_state,
            handover_take,
            handover_give_back,
            native_take,
            presence_view,
            presence_save,
            profiles_list,
            profiles_save,
            profiles_delete,
            profiles_launch,
            gpu_view,
            gpu_pin,
            strip_state,
            strip_open,
            strip_close,
            discovery_home,
            discovery_explore,
            discovery_search,
            discovery_game,
            discovery_servers,
            discovery_badges,
            discovery_similar,
            discovery_private_servers,
            discovery_favourite,
            discovery_favourite_set,
            discovery_budget,
            library_favorites,
            game_hero,
            library_recent,
            library_record,
            library_clear,
            receipts_scan,
            ledger_view,
            receipts_names,
            receipts_open,
            friends_roster,
            user_profile,
            stage_view,
            stage_places,
            stage_launch,
            assistant_config,
            assistant_models,
            assistant_save,
            assistant_send,
            assistant_stop,
            flags_view,
            flags_refresh,
            flags_snapshots,
            flags_diff,
            flags_search,
            flags_save_profile,
            flags_delete_profile,
            flags_set_scope,
            flags_resolve,
            flags_apply,
            flags_revert,
            flags_export,
            flags_import,
            window_open,
            window_grow,
            supply_snapshot,
            supply_refresh,
            supply_install,
            supply_cancel,
            supply_pin,
            supply_prune_plan,
            supply_prune,
            supply_verify,
            supply_repair,
            supply_remove
        ])
        .run(tauri::generate_context!())
        .expect("the launcher window failed to start");
}
