# gadget/: vendored Muse Gadget for macOS

NotchMuse runs this directory as its background gadget. It is a copy of
[rjohnt/muse-gadget-macos](https://github.com/rjohnt/muse-gadget-macos)
(Apache-2.0), with changes listed below. The license and notice of that
project are kept unchanged in [LICENSE](LICENSE) and [NOTICE](NOTICE).

The Muse Gadget SDK itself is not copied. It stays a pinned dependency
(`facebookincubator/muse-gadget-sdk` at commit
`b1a3822995a51c0203cd1f3d72c1c656b8c3e620`, Apache-2.0), installed by
`scripts/install.sh` from `uv.lock`.

## Base

- Upstream commit: `098532c00fe530933a92fe7266b9c83d420aa8aa` (upstream `main`)
- Copied on 2026-11-29 from a local branch that adds the chat stream.
- Not copied: the upstream README and its hero image (the NOTICE explains that
  the Jolly-derived artwork is outside the Apache grant), `diagram/`, and
  local debugging tools.

## Changes from upstream

Each changed file says so in its first lines.

| File | Change |
| --- | --- |
| `src/muse_mac/link.py` | Added. Opens Muse's reply stream (`POST /chat/subscribe`) on the SDK's `LinkSession`. The pinned SDK has no API for this stream. |
| `src/muse_mac/live.py` | Added. Chat log and the token-guarded `/chat` route; activity codes up to 32 characters; Muse's emoji reactions from `reactions.updated`, by message id. Link cards (`external_link` presentations, from `delta.presentation` events or `presentations` lists) kept on their owner message as `presentations`; finished replies with no text and no links are left out of `/chat`; and the key/type shapes of cards and widgets in `/state` (`rich_shapes`, `presentation_kinds`). |
| `src/muse_mac/commands.py` | Chat-related state and display commands. |
| `src/muse_mac/host.py` | Chat routes; `--token-stdin` (the SDK token from the launching app's Keychain, never argv or environment); `identity` mode that prints the public discovery name and whether a pairing exists. |
| `src/muse_mac/secrets.py` | `read_token_stdin`. |
| `src/muse_mac/preview.html` | Chat and display console. |
| `scripts/build-native.sh` | Optional output bundle path. |
| `tests/test_live.py`, `tests/test_notchmuse.py` | Added tests for the above. |
| `.gitignore` | Trimmed to this directory. |

## Tests

```sh
cd gadget
uv venv && uv pip install -e '.[test]'
.venv/bin/python -m pytest
```
