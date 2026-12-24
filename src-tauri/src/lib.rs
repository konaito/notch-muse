mod backend;
mod endo;
mod keychain;
#[cfg(target_os = "macos")]
mod island;
mod notch;

use backend::{Backend, GadgetConfig, Settings};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, RunEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

#[cfg(target_os = "macos")]
use island::Mode;
#[cfg(target_os = "macos")]
use tauri_nspanel::{tauri_panel, CollectionBehavior, ManagerExt, PanelLevel, StyleMask, WebviewWindowExt};

/// The global shortcut that opens Muse and focuses the input.
pub const HOTKEY: &str = "Control+Alt+M";
const LABEL: &str = "notch";
/// Meta's official Muse desktop app.
const OFFICIAL_APP_ID: &str = "com.meta.endo";
/// Muse on the web: muse.ai lists "Web, iOS, Android" and has the log-in.
const MUSE_WEB_URL: &str = "https://muse.ai/";
/// SDK tokens are created on this page, which also explains them.
pub const SDK_TOKEN_URL: &str = "https://gadgets.muse.ai/settings/sdk-tokens";

#[cfg(target_os = "macos")]
tauri_panel! {
    panel!(NotchPanel {
        config: {
            can_become_main_window: false,
            can_become_key_window: true,
            becomes_key_only_if_needed: true,
            is_floating_panel: true
        }
    })

    panel_event!(NotchPanelEvents {
        window_did_become_key(notification: &NSNotification) -> (),
        window_did_resign_key(notification: &NSNotification) -> ()
    })
}

/// Hover opens after this long over the island. Boring Notch waits 0.3s by
/// default (minimumHoverDuration); shorter here so Muse feels at hand.
const HOVER_OPEN: Duration = Duration::from_millis(120);
/// Boring Notch closes 100ms after the cursor leaves.
const LEAVE_CLOSE: Duration = Duration::from_millis(100);
/// A peek goes back to collapsed this long after it was last asked for.
const PEEK_SHOWN: Duration = Duration::from_secs(20);

struct AppState {
    backend: Arc<Backend>,
    /// macOS's first preferred language ("ja-JP", "en-US", ...); honours `-AppleLanguages`.
    lang: String,
    geometry: notch::Geometry,
    dev: Value,
    hotkey_ok: AtomicBool,
    mode: Mutex<Mode>,
    /// When peek was last asked for. Read only while the mode is peek.
    peek_since: Mutex<Instant>,
    is_key: AtomicBool,
    /// Dev/bench: mode pinned by MUSE_NOTCH_FORCE, or the bench driving it.
    pinned: AtomicBool,
    bench: bool,
    /// Bench: milliseconds from a request to the native spring being committed.
    native_latency: Mutex<Vec<f64>>,
}

/// Changes the island's mode: springs the native mask and tells the page.
fn set_mode_now(app: &AppHandle, mode: Mode) {
    let state = app.state::<AppState>();
    if mode == Mode::Peek {
        *state.peek_since.lock().unwrap() = Instant::now();
    }
    let previous = {
        let mut m = state.mode.lock().unwrap();
        std::mem::replace(&mut *m, mode)
    };
    if previous == mode {
        return;
    }
    let geometry = state.geometry;
    let requested = Instant::now();
    let opening = mode != Mode::Collapsed && (previous == Mode::Collapsed || mode == Mode::Expanded);
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        #[cfg(target_os = "macos")]
        island::animate(island::shape(mode, geometry.notch_width, geometry.notch_height), opening);
        let state = handle.state::<AppState>();
        if state.bench {
            state.native_latency.lock().unwrap().push(requested.elapsed().as_secs_f64() * 1000.0);
        }
    });
    let _ = app.emit("notch://mode", mode);
}

fn toggle_from_hotkey(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mode = *state.mode.lock().unwrap();
    if mode == Mode::Expanded && state.is_key.load(Ordering::SeqCst) {
        set_mode_now(app, Mode::Collapsed);
        release_panel(app.clone());
    } else {
        set_mode_now(app, Mode::Expanded);
        if !state.bench {
            focus_panel(app.clone());
        }
        let _ = app.emit("notch://focus-input", ());
    }
}

/// Hover's open and close decisions, apart from reading the cursor so they can be tested.
struct Hover {
    /// The cursor is over the visible island.
    inside: bool,
    /// When the cursor last crossed the island's edge.
    changed_at: Instant,
    /// This hover already opened the island once; it does not open it again.
    opened_this_hover: bool,
    /// The mode at the last reading.
    was_expanded: bool,
}

impl Hover {
    fn new(now: Instant) -> Self {
        Hover { inside: false, changed_at: now, opened_this_hover: false, was_expanded: false }
    }

    /// Takes one reading of the cursor. Returns whether it crossed the island's
    /// edge, and the mode to change to, if any.
    fn step(&mut self, inside: bool, mode: Mode, is_key: bool, pinned: bool, now: Instant) -> (bool, Option<Mode>) {
        let crossed = inside != self.inside;
        if crossed {
            self.inside = inside;
            self.changed_at = now;
            self.opened_this_hover = false;
        }
        let expanded = mode == Mode::Expanded;
        // Closed with the cursor still over it (a click on the notch row, Esc, the
        // hotkey): it stays closed until the cursor leaves and comes back.
        if self.was_expanded && !expanded && inside {
            self.opened_this_hover = true;
        }
        self.was_expanded = expanded;
        if pinned {
            return (crossed, None);
        }
        let held = now.duration_since(self.changed_at);
        if inside && !self.opened_this_hover && !expanded && held >= HOVER_OPEN {
            self.opened_this_hover = true;
            (crossed, Some(Mode::Expanded))
        } else if !inside && expanded && held >= LEAVE_CLOSE && !is_key {
            (crossed, Some(Mode::Collapsed))
        } else {
            (crossed, None)
        }
    }
}

/// Whether a peek has had its time. Counted here as well as in the page, whose
/// timers and frames WebKit stops while the display is off (issue #19).
fn peek_is_over(mode: Mode, since: Instant, pinned: bool, now: Instant) -> bool {
    mode == Mode::Peek && !pinned && now.saturating_duration_since(since) >= PEEK_SHOWN
}

/// Watches the cursor: hover opens, leaving closes, and outside the visible
/// island the window ignores the mouse so clicks reach the apps underneath.
/// Also sends a peek back to collapsed once it has had its time.
fn watch_cursor(app: AppHandle) {
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let g = state.geometry;
        let (win_w, _) = island::window_size(g.notch_width);
        let origin_x = g.center_x - win_w / 2.0;
        let mut hover = Hover::new(Instant::now());
        let mut ignoring: Option<bool> = None;
        loop {
            let mode = *state.mode.lock().unwrap();
            let (x, y, w, h) = island::visible_rect(mode, g.notch_width, g.notch_height);
            // A little slack below the collapsed island, as Boring Notch pads its hover zone.
            let pad = if mode == Mode::Collapsed { 6.0 } else { 0.0 };
            let now_inside = island::cursor()
                .map(|(cx, cy)| cx >= origin_x + x && cx <= origin_x + x + w && cy >= g.top_y + y && cy <= g.top_y + y + h + pad)
                .unwrap_or(false);
            let pinned = state.pinned.load(Ordering::SeqCst);
            let is_key = state.is_key.load(Ordering::SeqCst);
            let now = Instant::now();
            let (crossed, next) = hover.step(now_inside, mode, is_key, pinned, now);
            let peek_over = peek_is_over(mode, *state.peek_since.lock().unwrap(), pinned, now);
            let next = next.or(peek_over.then_some(Mode::Collapsed));
            let inside = hover.inside;
            if crossed {
                let _ = app.emit("notch://hover", inside);
            }
            let ignore = !inside;
            if ignoring != Some(ignore) {
                ignoring = Some(ignore);
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || {
                    if let Some(window) = handle.get_webview_window(LABEL) {
                        if let Ok(ns) = window.ns_window() {
                            unsafe { island::set_ignores_mouse(ns as *mut objc2::runtime::AnyObject, ignore) };
                        }
                    }
                });
            }
            if let Some(next) = next {
                set_mode_now(&app, next);
            }
            // 60Hz near the island, 10Hz when the cursor is far away.
            let near = island::cursor()
                .map(|(cx, cy)| (cx - g.center_x).abs() < win_w && cy < g.top_y + 600.0)
                .unwrap_or(false);
            std::thread::sleep(Duration::from_millis(if near || inside { 16 } else { 100 }));
        }
    });
}

/// Moves and resizes the panel so its top edge is centred on the notch.
fn place(app: &AppHandle, geometry: notch::Geometry, width: f64, height: f64) -> Result<(), String> {
    let window = app.get_webview_window(LABEL).ok_or("no notch window")?;
    window.set_size(LogicalSize::new(width, height)).map_err(|e| e.to_string())?;
    window
        .set_position(LogicalPosition::new(geometry.center_x - width / 2.0, geometry.top_y))
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Appends `<ms> <event>` to ui-events.log: hover, key and mode changes only, no content.
#[tauri::command]
fn ui_event(name: String, app: AppHandle) {
    const ALLOWED: &[&str] = &[
        "hover:in", "hover:out", "key:in", "key:out", "hotkey",
        "mode:collapsed", "mode:peek", "mode:expanded", "send:ok", "send:error",
        "status:connecting", "status:offline", "status:thinking", "status:unread", "status:idle", "status:approval",
        "sheet:none", "sheet:token", "sheet:disclose", "sheet:pairing", "sheet:settings",
    ];
    if !ALLOWED.contains(&name.as_str()) {
        return;
    }
    let Ok(dir) = app.path().app_data_dir() else { return };
    let path = dir.join("ui-events.log");
    if std::fs::metadata(&path).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        use std::io::Write;
        let _ = writeln!(f, "{ms} {name}");
    }
}

/// Bench mode: runs the same paths a hover (after its delay) and the hotkey run.
#[tauri::command]
async fn bench_emit(event: String, app: AppHandle, state: tauri::State<'_, AppState>) -> Result<Value, String> {
    if !state.bench {
        return Err("bench mode is off".into());
    }
    match event.as_str() {
        "hover_in" => {
            std::thread::sleep(HOVER_OPEN);
            set_mode_now(&app, Mode::Expanded)
        }
        "hover_out" => {
            std::thread::sleep(LEAVE_CLOSE);
            set_mode_now(&app, Mode::Collapsed)
        }
        "hotkey" => toggle_from_hotkey(&app),
        "latency" => return Ok(json!(std::mem::take(&mut *state.native_latency.lock().unwrap()))),
        _ => return Err("unknown bench event".into()),
    }
    Ok(Value::Null)
}

/// Bench mode: saves the results and quits.
#[tauri::command]
fn bench_done(label: String, body: String, app: AppHandle, state: tauri::State<AppState>) -> Result<(), String> {
    if !state.bench {
        return Err("bench mode is off".into());
    }
    if !label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("bad label".into());
    }
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("bench");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    std::fs::write(dir.join(format!("{label}-{ms}.json")), body).map_err(|e| e.to_string())?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn get_snapshot(state: tauri::State<AppState>) -> Value {
    let mut snapshot = state.backend.snapshot();
    snapshot["geometry"] = json!(state.geometry);
    snapshot["dev"] = state.dev.clone();
    snapshot["hotkey"] = json!(HOTKEY);
    snapshot["lang"] = json!(state.lang);
    snapshot["links"] = json!({ "sdk_tokens": SDK_TOKEN_URL, "sdk_terms": "https://gadgets.muse.ai/sdk-terms" });
    snapshot["hotkey_ok"] = json!(state.hotkey_ok.load(Ordering::SeqCst));
    snapshot["mode"] = json!(*state.mode.lock().unwrap());
    snapshot["settle_ms"] = json!({
        "open": (island::settle_seconds(true) * 1000.0).round(),
        "close": (island::settle_seconds(false) * 1000.0).round(),
    });
    snapshot["peek_ms"] = json!(PEEK_SHOWN.as_millis() as u64);
    snapshot["shapes"] = json!({
        "collapsed": island::shape(Mode::Collapsed, state.geometry.notch_width, state.geometry.notch_height),
        "peek": island::shape(Mode::Peek, state.geometry.notch_width, state.geometry.notch_height),
        "expanded": island::shape(Mode::Expanded, state.geometry.notch_width, state.geometry.notch_height),
    });
    snapshot
}

/// First-run form: saves the SDK token in the Keychain.
#[tauri::command]
fn save_token(token: String, state: tauri::State<AppState>) -> Result<(), String> {
    state.backend.save_token(&token)
}

/// First-run form, after the disclosure: opens the pairing window.
#[tauri::command]
fn start_pairing(advertisement: String, state: tauri::State<AppState>) -> Result<(), String> {
    state.backend.start_pairing(&advertisement)
}

#[tauri::command]
fn cancel_pairing(state: tauri::State<AppState>) {
    state.backend.cancel_pairing();
}

#[tauri::command]
fn set_settings(settings: Settings, app: AppHandle, state: tauri::State<AppState>) {
    allow_official_videos(&app, settings.official_app_data);
    state.backend.set_settings(settings);
}

/// Lets the page play the official app's bundled state videos once the user
/// allows reading the official app's data. The scope starts empty, so a launch
/// with the setting off cannot open them. Turning it off stops sending the
/// paths; the scope is not narrowed (Tauri cannot undo a forbid), so the files
/// stay openable until the next launch.
fn allow_official_videos(app: &AppHandle, allow: bool) {
    if !allow {
        return;
    }
    let scope = app.asset_protocol_scope();
    for (_, path) in endo::bundled_videos() {
        let _ = scope.allow_file(&path);
    }
}

/// The avatar in the notch: brings the official Muse app forward if it is
/// installed, otherwise opens Muse on the web.
#[tauri::command]
fn open_muse(app: AppHandle) -> Result<&'static str, String> {
    let opened = std::process::Command::new("/usr/bin/open")
        .args(["-b", OFFICIAL_APP_ID])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if opened {
        return Ok("app");
    }
    use tauri_plugin_opener::OpenerExt as _;
    app.opener().open_url(MUSE_WEB_URL, None::<&str>).map_err(|e| e.to_string())?;
    Ok("web")
}

#[tauri::command]
fn send_chat(text: String, state: tauri::State<AppState>) -> Result<(), String> {
    state.backend.send(&text)
}

/// The page asks for a mode: peek when a reply arrives, expanded on click, collapsed on Esc.
#[tauri::command]
fn set_mode(mode: String, app: AppHandle, state: tauri::State<AppState>) -> Result<(), String> {
    let mode = Mode::parse(&mode).ok_or("unknown mode")?;
    if state.pinned.load(Ordering::SeqCst) && !state.bench {
        return Ok(());
    }
    set_mode_now(&app, mode);
    Ok(())
}

#[tauri::command]
fn get_mode(state: tauri::State<AppState>) -> Mode {
    *state.mode.lock().unwrap()
}

/// Makes the panel key so the input receives typing. The app itself is not activated.
#[tauri::command]
fn focus_panel(app: AppHandle) {
    #[cfg(target_os = "macos")]
    if let Ok(panel) = app.get_webview_panel(LABEL) {
        panel.make_key_window();
    }
}

#[tauri::command]
fn release_panel(app: AppHandle) {
    #[cfg(target_os = "macos")]
    if let Ok(panel) = app.get_webview_panel(LABEL) {
        panel.resign_key_window();
    }
}

#[cfg(target_os = "macos")]
fn make_panel(app: &AppHandle) {
    let window = app.get_webview_window(LABEL).expect("notch window");
    let panel = window.to_panel::<NotchPanel>().expect("convert notch window to panel");
    // Above the menu bar, like the system's own notch overlays.
    panel.set_level(PanelLevel::Custom(27).value());
    panel
        .add_style_mask(StyleMask::empty().nonactivating_panel().into())
        .expect("non-activating panel");
    panel.set_collection_behavior(
        CollectionBehavior::new()
            .can_join_all_spaces()
            .stationary()
            .full_screen_auxiliary()
            .ignores_cycle()
            .into(),
    );
    panel.set_hides_on_deactivate(false);
    panel.set_works_when_modal(true);
    panel.set_has_shadow(false);
    panel.set_opaque(false);

    let handler = NotchPanelEvents::new();
    let h = app.clone();
    handler.window_did_become_key(move |_| {
        h.state::<AppState>().is_key.store(true, Ordering::SeqCst);
        let _ = h.emit("notch://key", true);
    });
    let h = app.clone();
    handler.window_did_resign_key(move |_| {
        let state = h.state::<AppState>();
        state.is_key.store(false, Ordering::SeqCst);
        let _ = h.emit("notch://key", false);
        // Clicking elsewhere closes the island, unless the cursor is still over it.
        if !state.pinned.load(Ordering::SeqCst) && *state.mode.lock().unwrap() == Mode::Expanded {
            let g = state.geometry;
            let (win_w, _) = island::window_size(g.notch_width);
            let (x, y, w, hh) = island::visible_rect(Mode::Expanded, g.notch_width, g.notch_height);
            let ox = g.center_x - win_w / 2.0;
            let over = island::cursor()
                .map(|(cx, cy)| cx >= ox + x && cx <= ox + x + w && cy >= g.top_y + y && cy <= g.top_y + y + hh)
                .unwrap_or(false);
            if !over {
                set_mode_now(&h, Mode::Collapsed);
            }
        }
    });
    panel.set_event_handler(Some(handler.as_ref()));

    // Mask first, then show: the page is laid out at the open size and is black.
    let state = app.state::<AppState>();
    let initial = island::shape(*state.mode.lock().unwrap(), state.geometry.notch_width, state.geometry.notch_height);
    let h = app.clone();
    let _ = window.with_webview(move |webview| {
        unsafe { island::install(webview.inner() as *mut objc2::runtime::AnyObject, initial) };
        if let Ok(panel) = h.get_webview_panel(LABEL) {
            // Show without making it key: launching must not take focus from the user.
            panel.order_front_regardless();
        }
    });
}


/// The gadget runtime that scripts/install.sh builds. Override with MUSE_GADGET_DIR;
/// NOTCHMUSE_STATE_DIR and NOTCHMUSE_KEYCHAIN_SERVICE separate a development
/// copy from the real pairing and token.
fn gadget_config() -> GadgetConfig {
    let home = dirs_home();
    GadgetConfig {
        dir: std::env::var_os("MUSE_GADGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("Library/Application Support/NotchMuse/gadget")),
        state_dir: std::env::var_os("NOTCHMUSE_STATE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("Library/Application Support/MuseMacGadget")),
        keychain_service: std::env::var("NOTCHMUSE_KEYCHAIN_SERVICE").unwrap_or_else(|_| "NotchMuse SDK token".into()),
    }
}

/// The first of the user's preferred languages. Launch arguments such as
/// `-AppleLanguages "(en)"` override it for one run without changing settings.
fn preferred_language() -> String {
    #[cfg(target_os = "macos")]
    {
        let languages = objc2_foundation::NSLocale::preferredLanguages();
        if let Some(first) = languages.firstObject() {
            return first.to_string();
        }
    }
    "en".into()
}

fn dirs_home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// One-time move of a token from a muse-gadget-macos `.env` file into the
/// Keychain (NOTCHMUSE_IMPORT_ENV_FILE). The file must be owner-only; its value
/// is never printed.
fn import_env_token(config: &GadgetConfig) {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let Some(path) = std::env::var_os("NOTCHMUSE_IMPORT_ENV_FILE") else { return };
    if keychain::get(&config.keychain_service).is_some() {
        return;
    }
    let Ok(meta) = std::fs::symlink_metadata(&path) else { return };
    if !meta.is_file() || meta.permissions().mode() & 0o077 != 0 || meta.uid() != unsafe { libc::getuid() } || meta.len() > 4096 {
        return;
    }
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    let token = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .find_map(|l| l.strip_prefix("MUSE_SDK_TOKEN="))
        .map(|v| v.trim_matches(|c| c == '"' || c == '\''));
    if let Some(token) = token.filter(|t| backend::is_sdk_token(t)) {
        let _ = keychain::set(&config.keychain_service, token);
    }
}

/// Registers login launch only for an installed bundle, never a build directory.
fn ensure_autostart(app: &AppHandle) {
    use tauri_plugin_autostart::ManagerExt as _;
    let Ok(exe) = std::env::current_exe() else { return };
    let path = exe.to_string_lossy();
    let installed = path.contains(".app/Contents/MacOS/") && !path.contains("/target/");
    if installed {
        let launcher = app.autolaunch();
        if !launcher.is_enabled().unwrap_or(false) {
            let _ = launcher.enable();
        }
    }
}

/// The app was first built as "Muse" (jp.konaito.muse-notch), a name that clashed
/// with Meta's own Muse app. Carry the saved conversation and character over once.
fn migrate_from_old_name(data_dir: &std::path::Path) {
    let old = dirs_home().join("Library/Application Support/jp.konaito.muse-notch");
    if !old.is_dir() || data_dir.join("history.json").exists() {
        return;
    }
    let _ = std::fs::create_dir_all(data_dir);
    for name in ["history.json", "avatar.png"] {
        let _ = std::fs::copy(old.join(name), data_dir.join(name));
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        // Launching (also at login) must not take focus from the app the user is in.
        .activate_ignoring_other_apps(false)
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            toggle_from_hotkey(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        let _ = app.emit("notch://hotkey", ());
                        toggle_from_hotkey(app);
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![get_snapshot, send_chat, set_mode, get_mode, focus_panel, release_panel, ui_event, bench_emit, bench_done, save_token, start_pairing, cancel_pairing, set_settings, open_muse])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            #[cfg(target_os = "macos")]
            app.handle().plugin(tauri_nspanel::init())?;

            let geometry = notch::read();
            let data_dir = app.path().app_data_dir()?;
            // Only the real app carries over the first build's data; a development copy starts empty.
            if app.config().identifier == "jp.konaito.macmuse" {
                migrate_from_old_name(&data_dir);
            }
            let dev = json!({
                "force": std::env::var("MUSE_NOTCH_FORCE").ok(),
                "bench": std::env::var("MUSE_NOTCH_BENCH").ok(),
            });
            let gadget = gadget_config();
            import_env_token(&gadget);
            let backend = Backend::new(gadget, data_dir, std::env::var("MUSE_NOTCH_DEV_SEND").ok());
            allow_official_videos(app.handle(), backend.settings().official_app_data);
            // Development only: start pairing at launch, honoured only with a separate state directory.
            if std::env::var_os("NOTCHMUSE_STATE_DIR").is_some() {
                if let Ok(mode) = std::env::var("NOTCHMUSE_DEV_START_PAIRING") {
                    // A synthetic token, saved by this app into its own development Keychain item,
                    // so reading it back raises no Keychain prompt. Never the real item.
                    let service = std::env::var("NOTCHMUSE_KEYCHAIN_SERVICE").unwrap_or_default();
                    if !service.is_empty() && service != "NotchMuse SDK token" {
                        let _ = backend.save_token(&format!("mgst_{}A", "Z".repeat(42)));
                        let _ = backend.start_pairing(&mode);
                    }
                }
            }
            backend.start(app.handle().clone());
            let forced = std::env::var("MUSE_NOTCH_FORCE").ok().and_then(|m| Mode::parse(&m));
            let bench = std::env::var("MUSE_NOTCH_BENCH").is_ok();
            app.manage(AppState {
                backend,
                lang: preferred_language(),
                geometry,
                dev,
                hotkey_ok: false.into(),
                mode: Mutex::new(forced.unwrap_or(Mode::Collapsed)),
                peek_since: Mutex::new(Instant::now()),
                is_key: false.into(),
                pinned: (forced.is_some() || bench).into(),
                bench,
                native_latency: Mutex::new(Vec::new()),
            });

            // One fixed size; the native mask changes what is visible.
            let (win_w, win_h) = island::window_size(geometry.notch_width);
            place(app.handle(), geometry, win_w, win_h)?;
            #[cfg(target_os = "macos")]
            make_panel(app.handle());
            watch_cursor(app.handle().clone());

            let hotkey_ok = app.global_shortcut().register(HOTKEY).is_ok();
            app.state::<AppState>().hotkey_ok.store(hotkey_ok, Ordering::SeqCst);
            // A small, content-free record of how this launch went, for checks without screenshots.
            let launch = json!({ "at_ms": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
                "hotkey": HOTKEY, "hotkey_ok": hotkey_ok, "geometry": geometry });
            let _ = std::fs::write(app.path().app_data_dir()?.join("launch.json"), launch.to_string());
            ensure_autostart(app.handle());

            // Logout and `kill` send SIGTERM; exit through Tauri so the gadget is stopped too.
            let handle = app.handle().clone();
            let mut signals = signal_hook::iterator::Signals::new([signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT])?;
            std::thread::spawn(move || {
                if signals.forever().next().is_some() {
                    handle.exit(0);
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building NotchMuse");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            if let Some(state) = handle.try_state::<AppState>() {
                state.backend.shutdown();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = Duration::from_millis(16);

    /// Feeds readings every 16ms for `ms`, applying the decisions as the app does.
    fn run(h: &mut Hover, t: &mut Instant, mode: &mut Mode, inside: bool, is_key: bool, ms: u64) -> Vec<Mode> {
        let mut changes = Vec::new();
        let end = *t + Duration::from_millis(ms);
        while *t < end {
            *t += TICK;
            if let (_, Some(next)) = h.step(inside, *mode, is_key, false, *t) {
                *mode = next;
                changes.push(next);
            }
        }
        changes
    }

    #[test]
    fn hover_opens_and_leaving_closes() {
        let mut t = Instant::now();
        let mut h = Hover::new(t);
        let mut mode = Mode::Collapsed;
        assert_eq!(run(&mut h, &mut t, &mut mode, true, false, 300), vec![Mode::Expanded]);
        assert_eq!(run(&mut h, &mut t, &mut mode, false, false, 300), vec![Mode::Collapsed]);
    }

    #[test]
    fn leaving_a_key_panel_keeps_it_open() {
        let mut t = Instant::now();
        let mut h = Hover::new(t);
        let mut mode = Mode::Collapsed;
        run(&mut h, &mut t, &mut mode, true, false, 300);
        assert_eq!(run(&mut h, &mut t, &mut mode, false, true, 1000), vec![]);
        assert_eq!(mode, Mode::Expanded);
    }

    /// A click opened it before the hover delay, and a click on the notch row closed
    /// it with the cursor still there: hover must not open it again.
    #[test]
    fn closed_by_a_click_while_over_it_stays_closed() {
        let mut t = Instant::now();
        let mut h = Hover::new(t);
        let mut mode = Mode::Collapsed;
        run(&mut h, &mut t, &mut mode, true, false, 48);
        mode = Mode::Expanded; // the click
        run(&mut h, &mut t, &mut mode, true, true, 1000);
        mode = Mode::Collapsed; // the second click
        assert_eq!(run(&mut h, &mut t, &mut mode, true, false, 1000), vec![]);
        // Leaving and coming back is a new hover, which opens it.
        run(&mut h, &mut t, &mut mode, false, false, 200);
        assert_eq!(run(&mut h, &mut t, &mut mode, true, false, 300), vec![Mode::Expanded]);
    }

    /// Held open by a click, the cursor went away and came back, then a click closed it.
    #[test]
    fn closed_after_coming_back_stays_closed() {
        let mut t = Instant::now();
        let mut h = Hover::new(t);
        let mut mode = Mode::Collapsed;
        run(&mut h, &mut t, &mut mode, true, false, 300);
        run(&mut h, &mut t, &mut mode, false, true, 500);
        run(&mut h, &mut t, &mut mode, true, true, 500);
        mode = Mode::Collapsed;
        assert_eq!(run(&mut h, &mut t, &mut mode, true, false, 1000), vec![]);
    }

    #[test]
    fn a_peek_is_over_after_its_time_and_not_before() {
        let since = Instant::now();
        assert!(!peek_is_over(Mode::Peek, since, false, since));
        assert!(!peek_is_over(Mode::Peek, since, false, since + PEEK_SHOWN - TICK));
        assert!(peek_is_over(Mode::Peek, since, false, since + PEEK_SHOWN));
        assert!(peek_is_over(Mode::Peek, since, false, since + PEEK_SHOWN * 1000));
    }

    /// Asked for again while showing (a second reply), the time starts over.
    #[test]
    fn a_peek_asked_for_again_gets_its_full_time() {
        let first = Instant::now();
        let again = first + PEEK_SHOWN - TICK;
        assert!(!peek_is_over(Mode::Peek, again, false, first + PEEK_SHOWN));
        assert!(peek_is_over(Mode::Peek, again, false, again + PEEK_SHOWN));
    }

    /// MUSE_NOTCH_FORCE=peek pins the peek for screenshots; the other modes have no time limit.
    #[test]
    fn only_an_unpinned_peek_runs_out() {
        let since = Instant::now();
        let late = since + PEEK_SHOWN * 1000;
        assert!(!peek_is_over(Mode::Peek, since, true, late));
        assert!(!peek_is_over(Mode::Expanded, since, false, late));
        assert!(!peek_is_over(Mode::Collapsed, since, false, late));
    }

    /// A reading taken just before peek was asked for again must not end it.
    #[test]
    fn a_reading_older_than_the_request_does_not_end_the_peek() {
        let now = Instant::now();
        assert!(!peek_is_over(Mode::Peek, now + TICK, false, now));
    }
}
