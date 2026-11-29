//! Where the notch is. Reads the screen with a camera housing (or the main
//! screen when there is none) and converts AppKit's bottom-left coordinates
//! into the top-left logical coordinates Tauri uses for window positions.

use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Geometry {
    /// Horizontal centre of the notch, in Tauri logical coordinates.
    pub center_x: f64,
    /// Top edge of the screen, in Tauri logical coordinates.
    pub top_y: f64,
    /// Width of the camera housing; a pseudo-notch width when there is none.
    pub notch_width: f64,
    /// Height of the menu bar row that the notch occupies.
    pub notch_height: f64,
    pub has_notch: bool,
}

/// Width used to draw the same shape on screens without a notch.
const PSEUDO_NOTCH_WIDTH: f64 = 200.0;

#[cfg(target_os = "macos")]
pub fn read() -> Geometry {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSScreen;

    let mtm = MainThreadMarker::new().expect("notch geometry must be read on the main thread");
    let screens = NSScreen::screens(mtm);
    let primary_height = screens
        .firstObject()
        .map(|s| s.frame().size.height)
        .unwrap_or(0.0);
    let notched = screens.iter().find(|s| s.safeAreaInsets().top > 0.0);
    let screen = match notched.clone().or_else(|| NSScreen::mainScreen(mtm)) {
        Some(s) => s,
        None => {
            return Geometry { center_x: 0.0, top_y: 0.0, notch_width: PSEUDO_NOTCH_WIDTH, notch_height: 32.0, has_notch: false }
        }
    };
    let frame = screen.frame();
    let top_y = primary_height - (frame.origin.y + frame.size.height);
    if notched.is_some() {
        let left = screen.auxiliaryTopLeftArea();
        let right = screen.auxiliaryTopRightArea();
        let notch_left = left.origin.x + left.size.width;
        let notch_right = right.origin.x;
        let width = (notch_right - notch_left).max(0.0);
        Geometry {
            center_x: notch_left + width / 2.0,
            top_y,
            notch_width: width,
            notch_height: screen.safeAreaInsets().top,
            has_notch: true,
        }
    } else {
        let visible = screen.visibleFrame();
        let menu_bar = (frame.origin.y + frame.size.height) - (visible.origin.y + visible.size.height);
        Geometry {
            center_x: frame.origin.x + frame.size.width / 2.0,
            top_y,
            notch_width: PSEUDO_NOTCH_WIDTH,
            notch_height: if menu_bar > 0.0 { menu_bar } else { 32.0 },
            has_notch: false,
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn read() -> Geometry {
    Geometry { center_x: 400.0, top_y: 0.0, notch_width: PSEUDO_NOTCH_WIDTH, notch_height: 32.0, has_notch: false }
}

/// WebKit draws page updates near 60fps by default, and at 30fps while the Mac
/// is in Low Power Mode. The notch moves for half a second at a time, so let it
/// use the display's full rate (120Hz on ProMotion). `mode` is
/// "default" (leave WebKit alone), "no60" or "full" (also ignore Low Power Mode).
#[cfg(target_os = "macos")]
pub fn tune_webview(window: &tauri::WebviewWindow, mode: &str) {
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::{msg_send, sel};
    if mode == "default" {
        return;
    }
    let ignore_low_power = mode == "full";
    let _ = window.with_webview(move |webview| unsafe {
        let wk = webview.inner() as *mut AnyObject;
        let config: *mut AnyObject = msg_send![wk, configuration];
        let prefs: *mut AnyObject = msg_send![config, preferences];
        let Some(class) = AnyClass::get(c"WKPreferences") else { return };
        if !class.responds_to(sel!(_features)) {
            return;
        }
        let features: *mut AnyObject = msg_send![class, _features];
        let count: usize = msg_send![features, count];
        for i in 0..count {
            let feature: *mut AnyObject = msg_send![features, objectAtIndex: i];
            let key: *mut AnyObject = msg_send![feature, key];
            let utf8: *const std::ffi::c_char = msg_send![key, UTF8String];
            if std::ffi::CStr::from_ptr(utf8).to_bytes() == b"PreferPageRenderingUpdatesNear60FPSEnabled" {
                let _: () = msg_send![prefs, _setEnabled: Bool::NO, forFeature: feature];
            }
        }
    });
    if ignore_low_power {
        unsafe { ignore_low_power_mode() };
    }
}

/// WebKit's UI process reads -[NSProcessInfo isLowPowerModeEnabled] to throttle
/// rendering. Answer NO inside this app only; the system setting is untouched.
#[cfg(target_os = "macos")]
unsafe fn ignore_low_power_mode() {
    use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
    use objc2::sel;
    extern "C" fn never(_this: *mut AnyObject, _cmd: Sel) -> Bool {
        Bool::NO
    }
    unsafe extern "C" {
        fn class_getInstanceMethod(cls: *const AnyClass, name: Sel) -> *mut std::ffi::c_void;
        fn method_setImplementation(m: *mut std::ffi::c_void, imp: *const std::ffi::c_void) -> *const std::ffi::c_void;
    }
    let Some(class) = AnyClass::get(c"NSProcessInfo") else { return };
    let method = unsafe { class_getInstanceMethod(class, sel!(isLowPowerModeEnabled)) };
    if !method.is_null() {
        unsafe { method_setImplementation(method, never as *const std::ffi::c_void) };
    }
}

/// What WebKit will see: the 60fps preference and Low Power Mode as this process reports it.
#[cfg(target_os = "macos")]
pub fn render_status(wk: *mut objc2::runtime::AnyObject) -> serde_json::Value {
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::msg_send;
    unsafe {
        let config: *mut AnyObject = msg_send![wk, configuration];
        let prefs: *mut AnyObject = msg_send![config, preferences];
        let mut prefer_60: Option<bool> = None;
        if let Some(class) = AnyClass::get(c"WKPreferences") {
            let features: *mut AnyObject = msg_send![class, _features];
            let count: usize = msg_send![features, count];
            for i in 0..count {
                let feature: *mut AnyObject = msg_send![features, objectAtIndex: i];
                let key: *mut AnyObject = msg_send![feature, key];
                let utf8: *const std::ffi::c_char = msg_send![key, UTF8String];
                if std::ffi::CStr::from_ptr(utf8).to_bytes() == b"PreferPageRenderingUpdatesNear60FPSEnabled" {
                    let on: Bool = msg_send![prefs, _isEnabledForFeature: feature];
                    prefer_60 = Some(on.as_bool());
                }
            }
        }
        let info: *mut AnyObject = msg_send![AnyClass::get(c"NSProcessInfo").unwrap(), processInfo];
        let low: Bool = msg_send![info, isLowPowerModeEnabled];
        serde_json::json!({ "prefer_60fps": prefer_60, "low_power_seen_by_app": low.as_bool() })
    }
}
