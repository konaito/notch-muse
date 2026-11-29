mod backend;
#[allow(dead_code)] // not wired into the UI yet
mod endo;
mod notch;

use backend::Backend;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, RunEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

#[cfg(target_os = "macos")]
use tauri_nspanel::{tauri_panel, CollectionBehavior, ManagerExt, PanelLevel, StyleMask, TrackingAreaOptions, WebviewWindowExt};

/// The global shortcut that opens Muse and focuses the input.
pub const HOTKEY: &str = "Control+Alt+M";
const LABEL: &str = "notch";

#[cfg(target_os = "macos")]
tauri_panel! {
    panel!(NotchPanel {
        config: {
            can_become_main_window: false,
            can_become_key_window: true,
            becomes_key_only_if_needed: true,
            is_floating_panel: true
        }
        with: {
            tracking_area: {
                options: TrackingAreaOptions::new()
                    .active_always()
                    .mouse_entered_and_exited(),
                auto_resize: true
            }
        }
    })

    panel_event!(NotchPanelEvents {
        window_did_become_key(notification: &NSNotification) -> (),
        window_did_resign_key(notification: &NSNotification) -> ()
    })
}

struct AppState {
    backend: Arc<Backend>,
    geometry: notch::Geometry,
    dev: Value,
    hotkey_ok: std::sync::atomic::AtomicBool,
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

/// Reads back whether the WebKit render tuning took effect.
#[tauri::command]
async fn render_status(app: AppHandle) -> Value {
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = std::sync::mpsc::channel();
        if let Some(window) = app.get_webview_window(LABEL) {
            let _ = window.with_webview(move |webview| {
                let _ = tx.send(notch::render_status(webview.inner() as *mut objc2::runtime::AnyObject));
            });
        }
        return rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or(json!(null));
    }
    #[allow(unreachable_code)]
    json!(null)
}

/// Bench mode: emits the same events the tracking area and hotkey emit.
#[tauri::command]
fn bench_emit(event: String, app: AppHandle, state: tauri::State<AppState>) -> Result<(), String> {
    if state.dev.get("bench").map(Value::is_null).unwrap_or(true) {
        return Err("bench mode is off".into());
    }
    match event.as_str() {
        "hover_in" => app.emit("notch://hover", true),
        "hover_out" => app.emit("notch://hover", false),
        "hotkey" => app.emit("notch://hotkey", ()),
        _ => return Err("unknown bench event".into()),
    }
    .map_err(|e| e.to_string())
}

/// Bench mode: saves the results and quits.
#[tauri::command]
fn bench_done(label: String, body: String, app: AppHandle, state: tauri::State<AppState>) -> Result<(), String> {
    if state.dev.get("bench").map(Value::is_null).unwrap_or(true) {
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
    snapshot["hotkey_ok"] = json!(state.hotkey_ok.load(std::sync::atomic::Ordering::SeqCst));
    snapshot
}

#[tauri::command]
fn send_chat(text: String, state: tauri::State<AppState>) -> Result<(), String> {
    state.backend.send(&text)
}

#[tauri::command]
fn set_frame(width: f64, height: f64, app: AppHandle, state: tauri::State<AppState>) -> Result<(), String> {
    if !(width > 0.0 && width <= 900.0 && height > 0.0 && height <= 900.0) {
        return Err("frame out of range".into());
    }
    place(&app, state.geometry, width, height)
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
    handler.on_mouse_entered(move |_| {
        let _ = h.emit("notch://hover", true);
    });
    let h = app.clone();
    handler.on_mouse_exited(move |_| {
        let _ = h.emit("notch://hover", false);
    });
    let h = app.clone();
    handler.window_did_become_key(move |_| {
        let _ = h.emit("notch://key", true);
    });
    let h = app.clone();
    handler.window_did_resign_key(move |_| {
        let _ = h.emit("notch://key", false);
    });
    panel.set_event_handler(Some(handler.as_ref()));
    // Show without making it key: launching must not take focus from the user.
    panel.order_front_regardless();
}

/// How hard WebKit may draw: "full" unless MUSE_NOTCH_RENDER says otherwise (for benches).
fn render_mode() -> String {
    match std::env::var("MUSE_NOTCH_RENDER").ok().as_deref() {
        Some("default") => "default".into(),
        Some("no60") => "no60".into(),
        _ => "full".into(),
    }
}

fn gadget_dir() -> PathBuf {
    std::env::var_os("MUSE_GADGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs_home().join("Documents/muse-gadget-macos"))
}

fn dirs_home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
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
            let _ = app.emit("notch://hotkey", ());
        }))
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        let _ = app.emit("notch://hotkey", ());
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![get_snapshot, send_chat, set_frame, focus_panel, release_panel, ui_event, bench_emit, bench_done, render_status])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            #[cfg(target_os = "macos")]
            app.handle().plugin(tauri_nspanel::init())?;

            let geometry = notch::read();
            let data_dir = app.path().app_data_dir()?;
            migrate_from_old_name(&data_dir);
            let dev = json!({
                "force": std::env::var("MUSE_NOTCH_FORCE").ok(),
                "bench": std::env::var("MUSE_NOTCH_BENCH").ok(),
                "render": render_mode(),
            });
            let backend = Backend::new(gadget_dir(), data_dir, std::env::var("MUSE_NOTCH_DEV_SEND").ok());
            backend.start(app.handle().clone());
            app.manage(AppState { backend, geometry, dev, hotkey_ok: false.into() });

            // Same as the collapsed size in main.ts: notch + two 44pt wings + two 8pt ears.
            place(app.handle(), geometry, geometry.notch_width + 2.0 * 44.0 + 2.0 * 8.0, geometry.notch_height)?;
            #[cfg(target_os = "macos")]
            make_panel(app.handle());
            #[cfg(target_os = "macos")]
            if let Some(window) = app.get_webview_window(LABEL) {
                notch::tune_webview(&window, &render_mode());
            }

            let hotkey_ok = app.global_shortcut().register(HOTKEY).is_ok();
            app.state::<AppState>().hotkey_ok.store(hotkey_ok, std::sync::atomic::Ordering::SeqCst);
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
        .expect("error while building Muse");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            if let Some(state) = handle.try_state::<AppState>() {
                state.backend.shutdown();
            }
        }
    });
}
