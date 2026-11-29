// Prints the Muse panel's window layer and frame next to the notch rectangle.
// Needs no screen-recording permission. Usage: swift scripts/notch-window.swift
import AppKit
let screen = NSScreen.screens.first { $0.safeAreaInsets.top > 0 } ?? NSScreen.main!
let l = screen.auxiliaryTopLeftArea ?? .zero, r = screen.auxiliaryTopRightArea ?? .zero
print("notch x=\(l.maxX)...\(r.minX) center=\((l.maxX + r.minX) / 2) height=\(screen.safeAreaInsets.top)")
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
for w in list {
  let owner = w[kCGWindowOwnerName as String] as? String ?? ""
  let b = w[kCGWindowBounds as String] as! [String: Any]
  if owner == "NotchMuse" || (owner == "Window Server" && (b["Y"] as! Double) == 0 && (b["Height"] as! Double) < 60) {
    let x = b["X"] as! Double, width = b["Width"] as! Double
    print("\(owner) layer=\(w[kCGWindowLayer as String]!) x=\(x) y=\(b["Y"]!) w=\(width) h=\(b["Height"]!) center=\(x + width / 2)")
  }
}
