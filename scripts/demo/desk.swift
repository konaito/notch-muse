// Small desktop driver for the demo recording: mouse, keys, windows, input source.
// Needs the Accessibility permission for the terminal that runs it.
//   desk screen                      notch and screen geometry as JSON (points)
//   desk glide X Y [MS]              move the cursor there smoothly
//   desk click X Y                   left click at a point
//   desk type TEXT [MS_PER_CHAR]     type Unicode text directly, without the input method
//   desk key return|escape|clear     clear = select all, then delete
//   desk hide-others BUNDLE_ID...    hide every other regular app; prints the hidden bundle ids
//   desk unhide BUNDLE_ID...
//   desk fill BUNDLE_ID              make the app's front window cover the screen below the menu bar
//   desk front                       bundle id of the frontmost app
//   desk input-source [ID]           print the current keyboard input source, or select one
//   desk ascii-input                 select an ASCII keyboard layout; prints the previous source id
//   desk focused-role BUNDLE_ID      AX role of the app's focused element ("" when none); works for
//                                    non-activating panels, which take the keyboard without the app coming forward
import AppKit
import Carbon
import CoreGraphics

func fail(_ message: String) -> Never {
  FileHandle.standardError.write((message + "\n").data(using: .utf8)!)
  exit(1)
}

let args = Array(CommandLine.arguments.dropFirst())
guard let command = args.first else { fail("usage: desk <command> ...") }
let source = CGEventSource(stateID: .hidSystemState)

func cursor() -> CGPoint { CGEvent(source: nil)?.location ?? .zero }

func post(_ type: CGEventType, _ point: CGPoint) {
  CGEvent(mouseEventSource: source, mouseType: type, mouseCursorPosition: point, mouseButton: .left)?.post(tap: .cghidEventTap)
}

func glide(to target: CGPoint, ms: Double) {
  let start = cursor()
  let steps = max(1, Int(ms / 8))
  for i in 1...steps {
    let t = Double(i) / Double(steps)
    let e = t < 0.5 ? 4 * t * t * t : 1 - pow(-2 * t + 2, 3) / 2  // ease in-out
    post(.mouseMoved, CGPoint(x: start.x + (target.x - start.x) * e, y: start.y + (target.y - start.y) * e))
    usleep(useconds_t(ms * 1000 / Double(steps)))
  }
}

func key(_ code: CGKeyCode) {
  for down in [true, false] {
    CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down)?.post(tap: .cghidEventTap)
    usleep(12_000)
  }
}

func typeText(_ text: String, perChar: Double) {
  for ch in text {
    let units = Array(String(ch).utf16)
    for down in [true, false] {
      let e = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: down)
      e?.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
      e?.post(tap: .cghidEventTap)
      usleep(6_000)
    }
    // A little unevenness reads as a person typing.
    usleep(useconds_t(perChar * 1000 * Double.random(in: 0.7...1.3)))
  }
}

func number(_ i: Int) -> Double {
  guard args.count > i, let v = Double(args[i]) else { fail("\(command): missing number at argument \(i)") }
  return v
}

func inputSourceID(_ s: TISInputSource) -> String {
  guard let p = TISGetInputSourceProperty(s, kTISPropertyInputSourceID) else { return "" }
  return Unmanaged<CFString>.fromOpaque(p).takeUnretainedValue() as String
}

func selectInputSource(_ id: String) {
  let filter = [kTISPropertyInputSourceID as String: id] as CFDictionary
  guard let list = TISCreateInputSourceList(filter, false)?.takeRetainedValue() as? [TISInputSource], let s = list.first else {
    fail("input source not found: \(id)")
  }
  TISSelectInputSource(s)
}

switch command {
case "screen":
  let screen = NSScreen.screens.first { $0.safeAreaInsets.top > 0 } ?? NSScreen.main!
  let l = screen.auxiliaryTopLeftArea ?? .zero, r = screen.auxiliaryTopRightArea ?? .zero
  let f = screen.frame, v = screen.visibleFrame
  print("{\"width\":\(f.width),\"height\":\(f.height),\"notch_left\":\(l.maxX),\"notch_right\":\(r.minX),\"menu_height\":\(f.maxY - v.maxY),\"dock_height\":\(v.minY - f.minY),\"scale\":\(screen.backingScaleFactor)}")
case "glide":
  glide(to: CGPoint(x: number(1), y: number(2)), ms: args.count > 3 ? number(3) : 600)
case "click":
  let p = CGPoint(x: number(1), y: number(2))
  post(.mouseMoved, p)
  usleep(40_000)
  post(.leftMouseDown, p)
  usleep(70_000)
  post(.leftMouseUp, p)
case "type":
  guard args.count > 1 else { fail("type: missing text") }
  typeText(args[1], perChar: args.count > 2 ? number(2) : 55)
case "key":
  switch args.count > 1 ? args[1] : "" {
  case "return": key(36)
  case "escape": key(53)
  case "clear":
    for down in [true, false] {
      let e = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: down)  // A
      e?.flags = .maskCommand
      e?.post(tap: .cghidEventTap)
      usleep(12_000)
    }
    key(51)  // delete
  default: fail("key: return, escape or clear")
  }
case "hide-others":
  let keep = Set(args.dropFirst())
  for app in NSWorkspace.shared.runningApplications where app.activationPolicy == .regular && !app.isHidden {
    guard let id = app.bundleIdentifier, !keep.contains(id) else { continue }
    if app.hide() { print(id) }
  }
case "unhide":
  let ids = Set(args.dropFirst())
  for app in NSWorkspace.shared.runningApplications where ids.contains(app.bundleIdentifier ?? "") {
    app.unhide()
  }
case "fill":
  guard args.count > 1, let app = NSRunningApplication.runningApplications(withBundleIdentifier: args[1]).first else {
    fail("fill: app not running")
  }
  let screen = NSScreen.screens.first { $0.safeAreaInsets.top > 0 } ?? NSScreen.main!
  let menu = screen.frame.maxY - screen.visibleFrame.maxY
  let ax = AXUIElementCreateApplication(app.processIdentifier)
  var value: CFTypeRef?
  guard AXUIElementCopyAttributeValue(ax, kAXFocusedWindowAttribute as CFString, &value) == .success, let window = value else {
    fail("fill: no focused window (Accessibility permission?)")
  }
  // While another window of the app is in full screen, a new window joins that window's
  // Space and the menu bar stays hidden. Entering and leaving full screen puts it on the desktop.
  for on in [kCFBooleanTrue, kCFBooleanFalse] {
    AXUIElementSetAttributeValue(window as! AXUIElement, "AXFullScreen" as CFString, on!)
    usleep(2_500_000)
  }
  var origin = CGPoint(x: screen.frame.minX, y: menu)
  var size = CGSize(width: screen.frame.width, height: screen.frame.height - menu)
  AXUIElementSetAttributeValue(window as! AXUIElement, kAXPositionAttribute as CFString, AXValueCreate(.cgPoint, &origin)!)
  AXUIElementSetAttributeValue(window as! AXUIElement, kAXSizeAttribute as CFString, AXValueCreate(.cgSize, &size)!)
case "front":
  print(NSWorkspace.shared.frontmostApplication?.bundleIdentifier ?? "")
case "input-source":
  if args.count > 1 {
    selectInputSource(args[1])
  } else {
    print(inputSourceID(TISCopyCurrentKeyboardInputSource().takeRetainedValue()))
  }
case "focused-role":
  guard args.count > 1, let app = NSRunningApplication.runningApplications(withBundleIdentifier: args[1]).first else {
    fail("focused-role: app not running")
  }
  let ax = AXUIElementCreateApplication(app.processIdentifier)
  var element: CFTypeRef?, role: CFTypeRef?
  if AXUIElementCopyAttributeValue(ax, kAXFocusedUIElementAttribute as CFString, &element) == .success {
    AXUIElementCopyAttributeValue(element as! AXUIElement, kAXRoleAttribute as CFString, &role)
  }
  print(role as? String ?? "")
case "ascii-input":
  print(inputSourceID(TISCopyCurrentKeyboardInputSource().takeRetainedValue()))
  TISSelectInputSource(TISCopyCurrentASCIICapableKeyboardLayoutInputSource().takeRetainedValue())
default:
  fail("unknown command: \(command)")
}
