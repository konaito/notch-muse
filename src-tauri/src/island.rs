//! The island's shape, drawn natively.
//!
//! WebKit renders page updates at 30fps in Low Power Mode and drops to about
//! 1fps when the window has been unchanged for a while ("visually idle"), so a
//! CSS width/height animation can start up to a second late and then step at
//! 30fps. Here the web content is always laid out at the open size, and a
//! CAShapeLayer mask on the WKWebView decides how much of it is visible. The
//! mask morphs with CASpringAnimation in the render server, so opening and
//! closing do not depend on WebKit drawing anything.
//!
//! The window keeps one size. A cursor poller decides hover and makes the
//! window ignore mouse events outside the visible shape, so clicks there reach
//! whatever is underneath.

use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{msg_send, sel};
use serde::Serialize;
use std::cell::RefCell;
use std::ffi::c_void;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Collapsed,
    Peek,
    Expanded,
}

impl Mode {
    pub fn parse(s: &str) -> Option<Mode> {
        match s {
            "collapsed" => Some(Mode::Collapsed),
            "peek" => Some(Mode::Peek),
            "expanded" => Some(Mode::Expanded),
            _ => None,
        }
    }
}

/// Island size for each mode, in points.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Shape {
    pub w: f64,
    pub h: f64,
    pub radius: f64,
    pub ear: f64,
}

pub const OPEN_W: f64 = 520.0;
pub const OPEN_H: f64 = 500.0;
pub const OPEN_EAR: f64 = 14.0;

pub fn shape(mode: Mode, notch_w: f64, notch_h: f64) -> Shape {
    match mode {
        Mode::Collapsed => Shape { w: notch_w + 2.0 * 44.0, h: notch_h, radius: 12.0, ear: 8.0 },
        Mode::Peek => Shape { w: notch_w + 2.0 * 130.0, h: notch_h + 58.0, radius: 20.0, ear: OPEN_EAR },
        Mode::Expanded => Shape { w: OPEN_W.max(notch_w + 300.0), h: OPEN_H, radius: 32.0, ear: OPEN_EAR },
    }
}

/// The fixed window: the open island plus its ears, and room for the spring's overshoot.
pub fn window_size(notch_w: f64) -> (f64, f64) {
    let open = shape(Mode::Expanded, notch_w, 0.0);
    (open.w + 2.0 * open.ear, OPEN_H + 24.0)
}

/// Boring Notch's springs: open `spring(response: 0.42, dampingFraction: 0.8)`,
/// close `spring(response: 0.45, dampingFraction: 1.0)` (ContentView.swift).
/// Converted for CASpringAnimation with mass 1: stiffness = (2π/response)²,
/// damping = 4π·fraction/response.
pub fn spring(opening: bool) -> (f64, f64) {
    let (response, fraction) = if opening { (0.42, 0.8) } else { (0.45, 1.0) };
    let tau = std::f64::consts::TAU;
    ((tau / response).powi(2), 2.0 * tau * fraction / response)
}

/// Visible rectangle of a mode in the window's coordinates (top-left origin).
pub fn visible_rect(mode: Mode, notch_w: f64, notch_h: f64) -> (f64, f64, f64, f64) {
    let (win_w, _) = window_size(notch_w);
    let s = shape(mode, notch_w, notch_h);
    ((win_w - s.w) / 2.0, 0.0, s.w, s.h)
}

// ---------- CoreGraphics paths ----------

#[repr(C)]
pub struct CGPath {
    _private: [u8; 0],
}

unsafe impl RefEncode for CGPath {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGPath", &[]));
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPathCreateMutable() -> *mut CGPath;
    fn CGPathMoveToPoint(path: *mut CGPath, m: *const c_void, x: f64, y: f64);
    fn CGPathAddLineToPoint(path: *mut CGPath, m: *const c_void, x: f64, y: f64);
    fn CGPathAddQuadCurveToPoint(path: *mut CGPath, m: *const c_void, cx: f64, cy: f64, x: f64, y: f64);
    fn CGPathCloseSubpath(path: *mut CGPath);
    fn CGPathRelease(path: *mut CGPath);
}

/// Same element sequence for every mode, so CoreAnimation can morph between them.
/// `flip(y)` maps top-left coordinates into the layer's.
fn build_path(s: Shape, win_w: f64, flip: impl Fn(f64) -> f64) -> *mut CGPath {
    let x0 = (win_w - s.w) / 2.0;
    let x1 = x0 + s.w;
    let (h, r, e) = (s.h, s.radius.min(s.h / 2.0), s.ear);
    unsafe {
        let p = CGPathCreateMutable();
        let n = std::ptr::null();
        CGPathMoveToPoint(p, n, x0 - e, flip(0.0));
        CGPathAddQuadCurveToPoint(p, n, x0, flip(0.0), x0, flip(e));
        CGPathAddLineToPoint(p, n, x0, flip(h - r));
        CGPathAddQuadCurveToPoint(p, n, x0, flip(h), x0 + r, flip(h));
        CGPathAddLineToPoint(p, n, x1 - r, flip(h));
        CGPathAddQuadCurveToPoint(p, n, x1, flip(h), x1, flip(h - r));
        CGPathAddLineToPoint(p, n, x1, flip(e));
        CGPathAddQuadCurveToPoint(p, n, x1, flip(0.0), x1 + e, flip(0.0));
        CGPathCloseSubpath(p);
        p
    }
}

// ---------- The mask (main thread only) ----------

struct Island {
    mask: *mut AnyObject,
    height: f64,
    flipped: bool,
    win_w: f64,
}

thread_local! {
    static ISLAND: RefCell<Option<Island>> = const { RefCell::new(None) };
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

unsafe impl Encode for CGRect {
    const ENCODING: Encoding = Encoding::Struct(
        "CGRect",
        &[
            Encoding::Struct("CGPoint", &[Encoding::Double, Encoding::Double]),
            Encoding::Struct("CGSize", &[Encoding::Double, Encoding::Double]),
        ],
    );
}

/// Installs the mask on the WKWebView. Call on the main thread.
pub unsafe fn install(webview: *mut AnyObject, initial: Shape) {
    unsafe {
        let _: () = msg_send![webview, setWantsLayer: Bool::YES];
        let layer: *mut AnyObject = msg_send![webview, layer];
        if layer.is_null() {
            return;
        }
        let bounds: CGRect = msg_send![webview, bounds];
        let flipped: Bool = msg_send![webview, isFlipped];
        let Some(class) = AnyClass::get(c"CAShapeLayer") else { return };
        let mask: *mut AnyObject = msg_send![class, layer];
        let _: *mut AnyObject = msg_send![mask, retain];
        let _: () = msg_send![mask, setFrame: bounds];
        let island = Island { mask, height: bounds.h, flipped: flipped.as_bool(), win_w: bounds.w };
        let path = island.path(initial);
        let _: () = msg_send![mask, setPath: path];
        CGPathRelease(path);
        let _: () = msg_send![layer, setMask: mask];
        ISLAND.with(|cell| *cell.borrow_mut() = Some(island));
    }
}

impl Island {
    fn path(&self, s: Shape) -> *mut CGPath {
        let h = self.height;
        let flipped = self.flipped;
        build_path(s, self.win_w, move |y| if flipped { y } else { h - y })
    }
}

/// Springs the mask to `target`. Call on the main thread.
pub fn animate(target: Shape, opening: bool) {
    ISLAND.with(|cell| {
        let cell = cell.borrow();
        let Some(island) = cell.as_ref() else { return };
        unsafe {
            let mask = island.mask;
            // Start from what is on screen now, so a reversal mid-spring stays continuous.
            let presentation: *mut AnyObject = msg_send![mask, presentationLayer];
            let from: *mut CGPath = if presentation.is_null() {
                msg_send![mask, path]
            } else {
                msg_send![presentation, path]
            };
            let to = island.path(target);
            let Some(class) = AnyClass::get(c"CASpringAnimation") else {
                let _: () = msg_send![mask, setPath: to];
                CGPathRelease(to);
                return;
            };
            let key = objc2_foundation::NSString::from_str("path");
            let anim: *mut AnyObject = msg_send![class, animationWithKeyPath: &*key];
            let (stiffness, damping) = spring(opening);
            let _: () = msg_send![anim, setMass: 1.0f64];
            let _: () = msg_send![anim, setStiffness: stiffness];
            let _: () = msg_send![anim, setDamping: damping];
            let _: () = msg_send![anim, setFromValue: from as *mut AnyObject];
            let _: () = msg_send![anim, setToValue: to as *mut AnyObject];
            let settle: f64 = msg_send![anim, settlingDuration];
            let _: () = msg_send![anim, setDuration: settle];
            let ca_tx = AnyClass::get(c"CATransaction").unwrap();
            let _: () = msg_send![ca_tx, begin];
            let _: () = msg_send![ca_tx, setDisableActions: Bool::YES];
            let _: () = msg_send![mask, setPath: to];
            let _: () = msg_send![mask, addAnimation: anim, forKey: &*key];
            let _: () = msg_send![ca_tx, commit];
            CGPathRelease(to);
        }
    });
}

/// Seconds the spring takes to settle, for callers that wait for it.
pub fn settle_seconds(opening: bool) -> f64 {
    let (k, c) = spring(opening);
    // Critically damped or underdamped decay to 0.1% of the distance.
    let zeta = c / (2.0 * k.sqrt());
    let w0 = k.sqrt();
    (-(0.001f64).ln()) / (zeta * w0).max(1e-6)
}

// ---------- Cursor ----------

#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreate(source: *const c_void) -> *mut c_void;
    fn CGEventGetLocation(event: *mut c_void) -> CGPoint;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
}

/// Cursor position in global top-left points. Thread-safe, needs no permission.
pub fn cursor() -> Option<(f64, f64)> {
    unsafe {
        let event = CGEventCreate(std::ptr::null());
        if event.is_null() {
            return None;
        }
        let p = CGEventGetLocation(event);
        CFRelease(event);
        Some((p.x, p.y))
    }
}

/// Lets clicks fall through outside the island. Call on the main thread.
pub unsafe fn set_ignores_mouse(ns_window: *mut AnyObject, ignore: bool) {
    unsafe {
        let responds: Bool = msg_send![ns_window, respondsToSelector: sel!(setIgnoresMouseEvents:)];
        if responds.as_bool() {
            let _: () = msg_send![ns_window, setIgnoresMouseEvents: Bool::new(ignore)];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boring_notch_springs_convert_to_ca_parameters() {
        let (k, c) = spring(true);
        assert!((k - 223.8).abs() < 0.5, "{k}");
        assert!((c - 23.94).abs() < 0.05, "{c}");
        let (k, c) = spring(false);
        assert!((k - 194.96).abs() < 0.5, "{k}");
        assert!((c - 27.93).abs() < 0.05, "{c}");
        assert!(settle_seconds(true) > 0.3 && settle_seconds(true) < 1.2);
    }

    #[test]
    fn every_mode_fits_the_fixed_window() {
        let (w, h) = window_size(220.0);
        for mode in [Mode::Collapsed, Mode::Peek, Mode::Expanded] {
            let (x, y, rw, rh) = visible_rect(mode, 220.0, 38.0);
            let s = shape(mode, 220.0, 38.0);
            assert!(x - s.ear >= 0.0 && x + rw + s.ear <= w, "{mode:?}");
            assert!(y >= 0.0 && rh <= h, "{mode:?}");
        }
        let (x, _, rw, _) = visible_rect(Mode::Collapsed, 220.0, 38.0);
        assert_eq!((x + rw / 2.0), w / 2.0);
    }
}
