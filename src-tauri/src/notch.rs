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

