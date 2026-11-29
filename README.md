# mac-muse

Muse がこの Mac のノッチに住む Tauri v2 アプリです。ノッチの左右に Muse と状態を出し、カーソルを合わせるかホットキーを押すと、ノッチから下に広がってチャットになります。裏側では [muse-gadget-macos](https://github.com/rjohnt/muse-gadget-macos) のガジェット「MacMuse」をアプリが起動し、落ちたら起動し直します。

## 動き

| 状態 | 見た目 | 出るとき |
| --- | --- | --- |
| たたんだ状態 | ノッチと同じ高さの黒い帯。左に Muse、右に状態の印 | ふだん |
| のぞき | ノッチの下に1〜2行だけ広がる | 返事や caption が届いたとき（6.5秒で戻る） |
| 広げた状態 | 幅520pt、高さ500ptの黒いパネル。会話、表示カード、入力欄 | ホバー、クリック、ホットキー |

- 状態の印は、緑の点が待機中、縦の3本線が考え中、白い点が新着、灰色の点滅が接続中です。
- ホットキーは `⌃⌥M` です。押すと広がって入力欄に文字が入ります。もう一度押すか `Esc` でたたみます。
- ホバーで広げたときは入力欄にフォーカスを移しません。クリックかホットキーのときだけ、パネルをキーウィンドウにします。アプリ自体は前面に出ません（nonactivating panel）。
- Muse が `display.set_caption` と `display.draw_png` / `display.draw_url` で送った caption と画像は、会話の最後の白い表示カードに出ます。画像はたたんだ状態の左の Muse の絵にも使います。
- 別の端末での会話に Muse が返した文がストリームに流れてきたら、「別の端末での会話」として薄い色で出します。

## 参考にした製品と写したもの

- [VoiceOS](https://www.voiceos.com/)。Siri の代わりとして自社を1位に置いて比べている、ノッチに住む Mac の AI アシスタントです。依頼にあった「打倒 Siri を掲げるプロダクト」はこの言葉そのままでは検索で特定できず、VoiceOS を仮に当てています。写したのは、ノッチから下へ伸びる黒いパネル、質問を濃い灰色の角丸の面で出し返事を大きな白い文字で出す並び、白い角丸カードで結果を見せる形、下端の入力欄とキーの表示、話した部分から白くなる返事の出し方です。
- [Boring Notch](https://github.com/TheBoredTeam/boring.notch)。ホバーでばねのように広がる動き、ノッチの左右に絵と状態を出すたたんだ状態、上の角が外へ反る形を写しました。GPL-3.0 のため、コードは持ち込んでいません。動きと形を CSS で書き直しています。
- NotchNook、Alcove、DynamicNotch などのノッチ系アプリと iPhone の Dynamic Island からは、返事が届いたときだけ少し広がる「のぞき」の考え方を写しました。
- 他社のロゴ、アイコン、画像は使っていません。

## 使っている部品

| 部品 | ライセンス | 用途 |
| --- | --- | --- |
| [tauri-nspanel](https://github.com/ahkohd/tauri-nspanel) 2.1 | MIT OR Apache-2.0（Cargo.toml の license） | 窓を NSPanel にし、メニューバーより上（level 27）に出す。ホバーの検出 |
| tauri-plugin-global-shortcut 2 | MIT OR Apache-2.0 | ホットキー |
| tauri-plugin-autostart 2 | MIT OR Apache-2.0 | ログイン時の起動（LaunchAgent） |
| tauri-plugin-single-instance 2 | MIT OR Apache-2.0 | 二重起動の防止 |

窓の部品は、tauri-nspanel のほかに DynamicNotchKit（MIT、SwiftUI 用）と Boring Notch（GPL-3.0、アプリ本体）を比べました。Tauri の窓をそのまま NSPanel にでき、ホバーの検出まで持っているのは tauri-nspanel だけでした。

## 裏側との関係

- アプリ名は MacMuse です。Meta 公式の Muse アプリ（`/Applications/Muse.app`）と見分けられるよう、表示名と bundle id（`jp.konaito.macmuse`）を分けています。
- アプリは `~/Documents/muse-gadget-macos/.venv/bin/muse-mac run --no-browser --name MacMuse` を絶対パスで起動します。場所は環境変数 `MUSE_GADGET_DIR` で変えられます。
- ガジェットの標準出力の `Preview:` 行から、ポートと起動ごとのトークンを読みます。トークンはアプリのメモリの中だけに置き、ログ、ファイル、画面には出しません。
- 同じペアリングでガジェットを2つ動かすと、トークンの更新がぶつかります。そのため、ほかに `muse-mac run` が動いているあいだは起動せず、10秒ごとに確かめます。アプリが前回落ちて残したガジェットは、pid ファイルを見て止めます。アプリを終了するとガジェットも止めます。
- 会話の履歴は `~/Library/Application Support/jp.konaito.macmuse/history.json`（権限 0600）に保存します。最大2000件です。Muse が送った最後の画像は同じ場所の `avatar.png` に残します。

## ビルドと導入

```sh
bun install
APPLE_SIGNING_IDENTITY="Apple Development" bun run tauri build
cp -R src-tauri/target/release/bundle/macos/MacMuse.app ~/Applications/
open -g ~/Applications/MacMuse.app
```

署名は手元の Apple Development 証明書で行います。ad-hoc 署名だとビルドのたびに署名が変わり、macOS の「書類フォルダへのアクセス」の許可がやり直しになります。許可されるまで、裏側のガジェットは `~/Documents` の中で止まったままになります。

`~/Applications` などに置いた .app を起動すると、ログイン時の起動が `~/Library/LaunchAgents/MacMuse.plist` に登録されます。`target/` の中から起動したときは登録しません。

テストは `cd src-tauri && cargo test` です。

## 開発用のフラグ

| 環境変数 | 働き |
| --- | --- |
| `MUSE_NOTCH_FORCE=expanded` | 広げた状態に固定します。マウスを動かさずに見た目を撮るためのものです |
| `MUSE_NOTCH_FORCE=peek` | のぞきの状態に固定します |
| `MUSE_NOTCH_DEV_SEND=<文>` | Muse につながったら、この文を1回だけ送ります |
| `MUSE_GADGET_DIR=<パス>` | muse-gadget-macos の場所 |

確認用のスクリプトが2つあります。

- `scripts/gadget-state.sh` は、動いているガジェットの GET /state を出します。
- `~/Library/Application Support/jp.konaito.macmuse/ui-events.log` には、ホバー、キーウィンドウ、形の切り替えの時刻だけが残ります。中身は残しません。
- `swift scripts/notch-window.swift` は、ノッチの位置と Muse の窓の layer と位置を並べて出します。画面収録の権限は要りません。
