---
name: verify-notchmuse
description: NotchMuse（Muse がノッチに住む Tauri の macOS アプリ）の動きを、本人のフォーカスと常駐アプリを奪わずに確かめる台本。ノッチの開閉（クリック、ホバー、Esc、ホットキー）、入力欄、会話の表示、初回の設定シート、右側の状態表示を変えたときに使う。page は Tauri の代役つきのブラウザで、カーソルの判定は cargo test で確かめる。
---

# verify-notchmuse

NotchMuse の画面は `index.html` と `src/*.ts` の page で、ノッチの形と開閉の判定は `src-tauri/src/`（Rust）にある。
この台本は、本人の画面に何も出さずに2つを確かめる。

- page: `scripts/ui-test.sh` が page をビルドし、Tauri の代役（`scripts/ui-test/mock.js`）を入れて、headless の agent-browser で `scripts/ui-test/tests.js` を走らせる
- Rust: `cargo test --lib`。カーソルによる開閉の判定は `Hover::step`（`src-tauri/src/lib.rs`）にあり、実カーソルなしで確かめられる
- gadget: `gadget/` の pytest。Muse の返事のストリームを会話にまとめる部分（本文、リアクション、リンクカード）は `gadget/src/muse_mac/live.py` にある

## Launch

アプリ本体は起動しない。`verify.sh` が毎回、一時ディレクトリに page を置き、空いているポートで配って、終わると消す。

```sh
.claude/skills/verify-notchmuse/verify.sh          # page、Rust、gadget の全部
.claude/skills/verify-notchmuse/verify.sh ui       # page だけ（約40秒）
.claude/skills/verify-notchmuse/verify.sh rust     # Rust だけ
.claude/skills/verify-notchmuse/verify.sh gadget   # gadget の pytest だけ（初回は uv が gadget/.venv を作る）
```

worktree でも動く。cargo は本体の checkout の `src-tauri/target` を使うので、全体のビルドをやり直さない。

実機のアプリを動かす方法もあるが、どれも本人の環境に触れるので、本人に断ってから使う。

- `scripts/bench.sh <.app> <label>`: 常駐の NotchMuse を止め、bench モード（`MUSE_NOTCH_BENCH`）で開閉の速さを測り、常駐を起動し直す。bench は `pinned` なので、クリックとカーソルの判定は通らない
- `scripts/dev-firstrun.sh`: 別の bundle id の「NotchMuse Dev」で初回の設定シートを出す。ノッチに実際に表示される
- `scripts/install.sh`: ビルドして `~/Applications` の常駐アプリを入れ替える

## Doctor

`verify.sh` は最初に `doctor.txt` を書く。中身はブランチ、コミット、未コミットのファイル数、`bun`・`agent-browser`・`cargo`・`python3` の場所（gadget と全部のときは `uv` も）。
どれかが無ければ終了コード2で止まる。`node_modules` が無ければ `bun install` する。

## Drive

page の検査は `scripts/ui-test/tests.js` の `window.__runTests` に足す。代役の使い方は次のとおり。

- ホバーで開く・離れる: `__mock.emit("notch://hover", true)` と `__mock.emit("notch://mode", "expanded")`。Rust のカーソル監視が出すイベントと同じ
- クリック: `el.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }))`。ノッチの帯は `.top`、会話は `.thread`、入力欄は `.composer [name=text]`、アバターは `.avatar`、右側の文字は `.status-text`
- 状態の読み方: `#island` の `data-mode`（collapsed、peek、expanded）、`data-status`、`data-sheet`。Rust への呼び出しは `__mock.calls`（`set_mode`、`focus_panel`、`release_panel`、`send_chat`、`open_muse`）
- 実キー: Shift+Return と Return だけは合成イベントで代わりにならないので、`ui-test.sh` の後半が agent-browser の `press` で打つ
- 検査の長さ: agent-browser は、返事の無いコマンドを30秒で打ち切る。日本語の検査は約23秒かかる（どちらも 2026-12-25 に1回測った）。`ui-test.sh` は検査を始めてから、結果（`window.__results`）を1秒ごとに聞きに行く。150回聞いても結果が無いと `could not run tests` で終了コード2になる

Rust の判定を変えたら、`src-tauri/src/lib.rs` の `mod tests` に、読み取りの列（カーソルが島の上か、mode、key か）と期待する mode の変化を書く。

機能ごとの手順は `features/README.md` から引く。

## Evidence

本体の checkout の `artifacts/verify-notchmuse/<日時>-<コミット>/` に残る。`artifacts/` は gitignore してあり、worktree を消しても残る。

- `doctor.txt`: どのコミットをどの道具で確かめたか
- `ui-test.txt`: 検査ごとの PASS か FAIL と、判定に使った値（JSON）
- `cargo-test.txt`: cargo test の全出力
- `gadget-test.txt`: gadget の pytest の出力
- `summary.json`: 部分ごとの終了コードと件数

判定は文言ではなく、`data-mode`、`__mock.calls`、`document.activeElement` で見る。
不具合を直すときは、先に検査を足し、直す前のコードで FAIL するのを見て、その出力も残す。

## Cleanup

`ui-test.sh` は自分が立てた `http.server` を pid で止め、一時ディレクトリを消し、agent-browser のセッション `notchmuse-uitest` を閉じる。
途中で止めたときは `agent-browser --session notchmuse-uitest close` を走らせる。証拠の `artifacts/` は消さない。

## Helpers

- `verify.sh [ui|rust|all]`: 上の Doctor、Drive、Evidence をまとめて走らせる。終了コードは、全部通れば0、検査の失敗で1、Doctor の失敗で2
