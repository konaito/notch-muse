# NotchMuse

English | [日本語](README.ja.md)

NotchMuse is a Tauri v2 app that lets Muse live in your Mac's notch. Muse and its status sit on either side of the notch; hover over it or press a hotkey and it grows down into a chat panel.

Website: https://konaito.github.io/notch-muse/

**NotchMuse is an unofficial app, not affiliated with Meta.** It is not made or endorsed by Meta. Muse is the name of Meta's product.

Only the source is published. No prebuilt app (.app, DMG, Homebrew, …) is distributed. Everyone builds it on their own Mac and connects it with an SDK token created with their own Muse account.

## What it does

- Muse's avatar on the left of the notch, its status on the right. Clicking the avatar opens Muse: the official Muse desktop app if it is installed, otherwise Muse on the web (https://muse.ai/) in your browser. The muse.ai home page says Muse is available on "Web, iOS, Android" and has the log-in; a URL that goes straight to the chat has not been confirmed.
- The right side normally says what Muse is doing (idle, working, making something, waiting for subagents, …). It switches to the number of pending approvals, or an unread mark for replies that reached another device and you have not seen yet. Approvals come first.
- Hover over the notch or press `⌃⌥M` to open a 520 × 500 pt panel and talk to Muse. Replies render as Markdown.
- What the conversation shows depends on the official-app-data setting:
  - Off (default): what you send from this Mac, Muse's replies to it, and Muse's replies that reached your other devices. Questions you typed on your phone do not appear; the stream carries only Muse's side.
  - On: also the recent messages of the official Muse app's main conversation, including the questions you typed on other devices, merged with this Mac's in time order.
- When a reply or a display update arrives, one or two lines peek out under the notch for 20 seconds. Another one arriving meanwhile starts the 20 seconds over.
- Text and images that Muse sends with `display.set_caption`, `display.draw_png` and `display.draw_url` appear in a display card at the end of the conversation.
- On first use, a setup form takes the chat's place in the panel: SDK token, how your data is handled, Bluetooth pairing, and confirmation, all guided on screen.

- The interface is in Japanese and English: Japanese when macOS's first preferred language is Japanese, English otherwise. The Bluetooth permission prompt is localized too.

## Requirements

- A Mac with a notch and macOS 14 or later. On a Mac without a notch it shows at the top edge of the screen, but only notched MacBooks have been tested.
- A Muse account and the Muse app on your phone (iPhone or Android).
- Your own SDK token, created with your Muse account at https://gadgets.muse.ai/settings/sdk-tokens.
- Build tools: Xcode Command Line Tools, Rust, bun and uv.

```sh
xcode-select --install
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
curl -fsSL https://bun.sh/install | bash
curl -LsSf https://astral.sh/uv/install.sh | sh
```

## Build and install

```sh
git clone https://github.com/konaito/notch-muse.git
cd notch-muse
scripts/install.sh
```

`scripts/install.sh`:

1. Checks the tools above and tells you how to install anything missing.
2. Creates the background gadget's (`gadget/`) Python environment and Bluetooth helper in `~/Library/Application Support/NotchMuse/gadget`. The Muse Gadget SDK is installed at the commit pinned in `gadget/uv.lock`.
3. Builds and signs NotchMuse.
4. Installs it to `~/Applications/NotchMuse.app` and starts it. A previous version is kept as `NotchMuse.app.previous`.

`scripts/install.sh --build-only` builds without installing; the app is at `src-tauri/target/release/bundle/macos/NotchMuse.app`.

### Signing and macOS permissions

If your keychain has an "Apple Development" certificate, the app is signed with it (add your Apple ID in Xcode → Settings → Accounts to get one for free). Otherwise it is signed ad-hoc. Set `APPLE_SIGNING_IDENTITY` to choose a certificate.

With ad-hoc signing the signature changes on every rebuild, so macOS asks again for Bluetooth access, and the Keychain asks again before NotchMuse can read your SDK token. Allow both and it keeps working. If you rebuild often, an Apple Development certificate saves you these prompts.

The app registers `~/Library/LaunchAgents/NotchMuse.plist` to start at login, only when launched from an installed location such as `~/Applications`, never from `target/`.

## Connecting for the first time

Hover over the notch to open the panel. Until a pairing exists, the setup form is shown where the chat would be.

1. **Token**: paste your SDK token and save. It is stored only in the macOS Keychain (item "NotchMuse SDK token"). The "?" button opens the page where tokens are created.
2. **Your data**: read what NotchMuse does on this Mac and tick the box. Choose iPhone or Android.
3. **Pairing**: press "Start pairing" and the Mac advertises itself as a gadget over Bluetooth. In the Muse app on your phone, open Settings → Devices → Add Device and pick the `MuseGadgetXXXXXX` name shown in the form. Accept the community-device prompt and choose "Use current connection". The window lasts ten minutes.
4. **Confirmation**: once Muse confirms, the form is replaced by the chat. When the status on the right says idle, you are connected.

If an Android phone does not show the name, stop pairing, choose Android and start again. For iPhone only the name is advertised; for Android the name and the service are advertised together. On iPhone, the combined advertisement cut the name short and the gadget could not be found.

If the connection drops after pairing, the form does not come back; the status says it is reconnecting. The form appears only when there is no pairing.

The gear at the end of the input row opens settings: the official-app-data switch and re-entering your SDK token.

## Gadget SDK Terms: the parts that matter here

SDK tokens are covered by the [Gadget SDK Terms](https://gadgets.muse.ai/sdk-terms). Read the original before use. Quoted verbatim:

- Tokens are for "personal, non-commercial use with your own Muse account". "it is personal to you. Other than by embedding it as described below, do not share or publish it."
- "You may not embed it in any device that you sell" … "that you advertise, offer, or list publicly or through any marketplace or application store". "Any other distribution requires Meta's prior written permission."
- "you must inform them, before they pair it using their Muse credentials, what the device does with their information."
- "You may not represent in any way that the device is made by or endorsed by Meta."
- "You may not circumvent or remove any usage restriction or safety measure, or enable functionality that Meta has disabled."
- "They are not a supported product and not a developer platform."

The terms contain no sentence that directly addresses publishing source code. The SDK's code is under the Apache License 2.0, and the terms say "The source code license does not grant any right to Gadget SDK Tokens." This repository publishes source only and contains no token. Each user creates their own token and stores it in their own Keychain. Do not give a built app to others, and never hand over an app or device with your token in it.

## Your data

- Conversations travel between Muse's servers and this Mac over the Muse Gadget SDK's encrypted session. NotchMuse sends them nowhere else.
- The conversation history is stored in `~/Library/Application Support/jp.konaito.macmuse/history.json` (mode 0600, at most 2000 messages).
- The SDK token is stored in the Keychain. During pairing it is written as one line to the gadget's stdin, and the gadget passes it to the Muse app on your phone through the encrypted pairing exchange. It never appears in arguments, environment variables, files or logs.
- Pairing state (device access tokens and so on) is stored by the gadget in `~/Library/Application Support/MuseMacGadget` (folder 0700, files 0600). Never share it.
- The gadget serves a local API on a random `127.0.0.1` port. Reading and sending chat needs a per-launch token, which NotchMuse keeps in memory only.
- `~/Library/Application Support/jp.konaito.macmuse/ui-events.log` records only the times of hovers, key focus and opening/closing, never content.

## Risks

- **Undocumented reply stream**: Muse's replies arrive on `POST /chat/subscribe`, a stream the SDK has no API for (`gadget/src/muse_mac/link.py`). It relies on the SDK's internal `LinkSession`, so a change on Muse's side or in the SDK can stop replies from arriving. Whether this counts as enabling functionality Meta has disabled has not been confirmed. If that concerns you, do not use it.
- **Official app cache**: with "official app data" turned on in settings, NotchMuse reads files that Meta's Muse desktop app keeps in `~/Library/Caches/com.meta.endo/HatchEmbedDurableCache` (avatar, recent conversation) and shows the state videos bundled in `/Applications/Muse.app` (`Hatch*.mp4`). It only reads; it never modifies, moves or sends them. The format is not public and may stop working after an update. Off by default.
- **No support**: the Muse Gadget SDK is "not a supported product" and may stop working without notice. Meta can suspend token access at any time.
- **Community device**: unlike official gadgets there is no manufacturer attestation. It is meant for pairing your own Mac with your own account.
- **In-app pairing is not yet proven end to end**: the setup form and its switch to the chat have been tested, including with a stand-in gadget. Granting Bluetooth to NotchMuse, advertising from inside the app, and confirming on a phone have not been tried from the app yet (the developer's Mac was already paired). Pairing from the command line with the same gadget code has worked: upstream reports it with Muse for iOS, and the author's Mac was paired that way. If in-app pairing fails, please open an issue.

## Official Muse app data (opt-in)

Only when turned on, NotchMuse reads these files (`src-tauri/src/endo.rs`): read-only, no locks, no requests to URLs found in the cache, no content in logs. Missing or reshaped files are ignored.

| File | Use |
| --- | --- |
| `avatar-image.json` | Muse's avatar, shown left of the notch |
| `chat-main-transcript.json` | Recent messages of the official app's main conversation, merged with this Mac's in time order (same replies matched by messageId); Muse's emoji reactions in `reactions` are shown under their messages |
| `avatar-manifest.json` | State video names |

State videos come from `Hatch*.mp4` in `/Applications/Muse.app/Contents/Resources`. After a launch with the setting off, the page cannot open these videos. Turning it off while running stops showing them, and they become unopenable from the next launch.

When off, an image Muse sends with `display.draw_png` is used as the avatar.

## The background gadget

`gadget/` is a copy of [rjohnt/muse-gadget-macos](https://github.com/rjohnt/muse-gadget-macos) (Apache-2.0) with the reply stream, the token from the Keychain over stdin, and reading the gadget name added. Changes from upstream are listed in [gadget/README.md](gadget/README.md).

It is vendored rather than a submodule or fork: no second public repository is needed for changes upstream does not have, and one `git clone` is enough to build. The Muse Gadget SDK itself is not copied; it stays a dependency pinned to a commit in `gadget/uv.lock`.

- NotchMuse starts the gadget with `muse-mac run` (`muse-mac pair` while pairing) and restarts it if it exits.
- It reads the port and the per-launch token from the gadget's `Preview:` line.
- Two gadgets on one pairing would fight over token rotation, so NotchMuse does not start while another `muse-mac` uses the same state folder.
- Quitting the app (also on SIGTERM) stops the gadget.

## Settings and environment variables

| Variable | Effect |
| --- | --- |
| `MUSE_GADGET_DIR=<path>` | Gadget runtime. Default `~/Library/Application Support/NotchMuse/gadget` |
| `NOTCHMUSE_STATE_DIR=<path>` | Pairing state folder. Default `~/Library/Application Support/MuseMacGadget` |
| `NOTCHMUSE_KEYCHAIN_SERVICE=<name>` | Keychain item for the token. Default `NotchMuse SDK token` |
| `NOTCHMUSE_IMPORT_ENV_FILE=<path>` | Moves the token from a muse-gadget-macos `.env` (mode 0600) into the Keychain once; does nothing if the Keychain already has one |
| `MUSE_NOTCH_FORCE=expanded` / `peek` | Pins the panel open or peeking, for screenshots |
| `MUSE_NOTCH_DEV_SEND=<text>` | Sends this text once after connecting |
| `MUSE_NOTCH_BENCH=<name>` | Runs the benchmark, writes results and quits |

`scripts/dev-firstrun.sh` builds "NotchMuse Dev" (bundle id `jp.konaito.macmuse.dev`) and starts it with a fresh state folder and a separate Keychain item, so the setup form can be checked on an already-paired Mac without touching the real pairing or token. Add `-AppleLanguages "(en)"` to the launch arguments to see the English interface without changing macOS settings.

`NOTCHMUSE_DEV_START_PAIRING=name-only` works only together with `NOTCHMUSE_STATE_DIR` and a non-default `NOTCHMUSE_KEYCHAIN_SERVICE`: it saves a synthetic token in that item and starts pairing at launch. With a script that imitates the gadget's output in `MUSE_GADGET_DIR`, the form's transitions can be checked without Bluetooth or a phone.

## Tests

| Command | Checks |
| --- | --- |
| `cd src-tauri && cargo test` | Preview line and gadget name parsing, telling gadget processes apart, SDK token shape, settings defaults, history merging, official cache reading, spring values, window size |
| `cd gadget && .venv/bin/python -m pytest` | Gadget commands, reply stream, token from stdin, gadget name |
| `scripts/ui-test.sh` | Runs the page in a browser with a Tauri stand-in: conversation, focus on click, key hint and Return while composing, setup form flow, avatar click, right side, settings, English labels |
| `scripts/bench.sh <.app> <name>` | Frame intervals and start latency while opening, closing, hovering, sending |
| `scripts/gadget-state.sh` | Prints the running gadget's GET /state |
| `scripts/peek-durations.py` | Counts how long each peek stayed, from `ui-events.log`, and lists the ones longer than 25 s with how they ended and whether a hover came first |

## Behaviour

| State | Looks | When |
| --- | --- | --- |
| Collapsed | A black strip as tall as the notch; Muse left, status right | Normally |
| Peek | One or two lines under the notch | When a reply or caption arrives (20 s) |
| Expanded | A 520 × 500 pt black panel: conversation, display card, input | Hover, click, hotkey |

- Hover does not move focus to the input, so it never takes keystrokes from the app you are using. Clicking the notch, clicking the open panel, or pressing the hotkey makes the panel key and puts the caret in the input, so you can type right away. NotchMuse itself is never activated and the frontmost app stays in front.
- Selecting text in the conversation keeps the selection instead of moving to the input.
- The key hint at the right of the input shows the hotkey (`⌃⌥M`) while the field is empty and Return (`↩`) once you type. While an input method is composing, the hint does not change and the Return that confirms the conversion does not send. Both hints share one fixed-width box, so the input never shifts.
- Settings open from the gear at the end of the input row.
- It collapses 0.1 s after the cursor leaves, but not while you are typing.
- Reopening always starts at the newest message. While you read older messages, new replies show a "new messages" pill instead of pulling you down.
- Clicking the avatar only opens Muse; it does not open or close the panel. Clicking elsewhere on the panel opens it as before.

### The right side of the notch

| Shows | When | Click |
| --- | --- | --- |
| Pending approvals count (yellow) | Muse's `approvals.snapshot` has pending items | Collapsed: opens the panel. The open panel lists each pending approval at the top: what Muse asks to do, the app, and the time left before it expires. Clicking a row or "N to approve" opens the official Muse app (or the web) |
| Unread (white dot) | A reply reached a device other than this Mac and you have not seen it in the panel | Opens the panel; cleared once you have seen the bottom of the conversation |
| Muse's activity | Otherwise, from the `activity_code` of `agent.status` on the reply stream | Opens the panel |

- You cannot approve or deny from NotchMuse: the Muse Gadget SDK has no API for sending a decision. The official app uses an undocumented API; NotchMuse does not.
- `agent.status` arrives only when the state changes. In 29 idle minutes, the only one was `online` at connect time (measured 2026-11-29).
- "Replies to another device" are those the gadget can attribute (`mine` is false) and, with official app data on, replies from the official app's transcript. Whether the stream actually carries the origin has not been confirmed yet.

Opening and closing animate a CAShapeLayer mask on the WKWebView with CASpringAnimation (`src-tauri/src/island.rs`). The spring values match [Boring Notch](https://github.com/TheBoredTeam/boring.notch); since it is GPL-3.0, no code was copied, only the values were checked in its source and rewritten. The look draws on notch apps such as [VoiceOS](https://www.voiceos.com/). No other company's logo or icon is included in this repository. The one exception is the avatar on the project website (`site/muse-avatar*.png` and the avatar in `site/og.png`): it is the author's own Muse avatar and is not covered by this project's license (see [NOTICE](NOTICE)).

## Built with

| Component | License | Used for |
| --- | --- | --- |
| [Tauri](https://tauri.app/) 2 and official plugins (global-shortcut, autostart, single-instance, opener) | MIT OR Apache-2.0 | App shell, hotkey, launch at login, single instance, links |
| [tauri-nspanel](https://github.com/ahkohd/tauri-nspanel) 2.1 | MIT OR Apache-2.0 | Turns the window into an NSPanel above the menu bar |
| [security-framework](https://github.com/kornelski/rust-security-framework) 3 | MIT OR Apache-2.0 | Keychain access |
| [marked](https://github.com/markedjs/marked) 18 | MIT | Markdown |
| [DOMPurify](https://github.com/cure53/DOMPurify) 3 | MPL-2.0 OR Apache-2.0 | Sanitizing the HTML made from Markdown |
| [muse-gadget-macos](https://github.com/rjohnt/muse-gadget-macos) (vendored in `gadget/`) | Apache-2.0 | Bluetooth pairing and the Muse session |
| [Muse Gadget SDK](https://github.com/facebookincubator/muse-gadget-sdk) (installed as a dependency) | Apache-2.0 | Pairing and the encrypted session |

## License

Apache License 2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE). The original license and notice of `gadget/` are in `gadget/LICENSE` and `gadget/NOTICE`. The Gadget SDK Terms apply to SDK tokens separately from this license.
