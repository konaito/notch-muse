# 初回の設定シートと設定

ペアリングが無いと、会話の代わりにシートが出る。SDK トークンの入力、何をするアプリかの説明と同意、Bluetooth のペアリングの順に進む。設定（歯車）では、公式アプリのデータを読むかを切り替える。

## Sub-features

- token: トークンの入力欄、取り方のページを開くボタン、非公式アプリの注記
- disclose: 同意のチェックまで「ペアリングを始める」が押せない
- pairing: ガジェット名と残り時間
- settings: 公式アプリのデータの読み取りの切り替え（既定は off）
- english: 英語の macOS で日本語が混ざらない

## How to get to it (user POV)

- 初めて起動する、歯車を押す

## Driving it with verify.sh

Preconditions: `verify.sh` の Doctor が通る。

- **全部。** `verify.sh ui`。`unpaired shows the token form in place of the chat` から `settings toggles reading the official app's data` までと、`English labels, form and errors`、`English disclosure` が PASS
- 実機で見るときは、本人に断ってから `scripts/dev-firstrun.sh` を使う。本物のトークンとペアリングには触れない

## Gotchas

- `#en` を付けた URL で読み直すと英語の検査になる（`ui-test.sh` がやる）
