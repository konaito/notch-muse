# NotchMuse

Muse がこの Mac のノッチに住む Tauri v2 アプリです。ノッチの左右に Muse と状態を出し、カーソルを合わせるかホットキーを押すと、ノッチから下に広がってチャットになります。裏側では [muse-gadget-macos](https://github.com/rjohnt/muse-gadget-macos) のガジェット「NotchMuse」をアプリが起動し、落ちたら起動し直します。

アプリ名は NotchMuse、bundle id は `jp.konaito.macmuse` です。Meta 公式の Muse アプリ（`/Applications/Muse.app`、`com.meta.endo`）と見分けられるよう、名前を分けています。bundle id は前の名前のときのまま残しています。変えると、macOS の書類フォルダの許可をもう一度求められるためです。

## 動き

| 状態 | 見た目 | 出るとき |
| --- | --- | --- |
| たたんだ状態 | ノッチと同じ高さの黒い帯。左に Muse、右に状態の印 | ふだん |
| のぞき | ノッチの下に1〜2行だけ広がる | 返事や caption が届いたとき（6.5秒で戻る） |
| 広げた状態 | 幅520pt、高さ500ptの黒いパネル。会話、表示カード、入力欄 | ホバー、クリック、ホットキー |

- 状態の印は、緑の点が待機中、縦の3本線が考え中、白い点が新着、灰色の点滅が接続中です。
- ホットキーは `⌃⌥M` です。押すと広がって入力欄に文字が入ります。もう一度押すか `Esc` でたたみます。
- ホバーで広げたときは入力欄にフォーカスを移しません。クリックかホットキーのときだけ、パネルをキーウィンドウにします。アプリ自体は前面に出ません（nonactivating panel）。
- カーソルが離れると 0.1 秒でたたみます。入力中（キーウィンドウのあいだ）はたたみません。
- 開き直すと、いつも会話の一番下から始まります。上にスクロールして読んでいるあいだに返事が届いても引き戻さず、「新しいメッセージ」の印を出します。印を押すと一番下へ移ります。
- Muse の返事は Markdown で出します。見出し、リスト、強調、コード、表、リンクに対応しています。リンクは既定のブラウザで開きます。
- 公式アプリの会話の記録と、この Mac でのやりとりを、時刻順に1本の会話として並べます。どの端末での会話かは画面に出しません。
- Muse が `display.set_caption` と `display.draw_png` / `display.draw_url` で送った caption と画像は、会話の最後の白い表示カードに出ます。

## 滑らかさのための作り

- 開閉の形は、WKWebView にかけた CAShapeLayer のマスクを CASpringAnimation で動かして作ります（`src-tauri/src/island.rs`）。ページ自体は、いつも広げた大きさで描いておきます。WebKit は、低電力モードでは描画を 30fps に落とし、しばらく変化のない窓では 1fps に落とします。開閉を CSS で動かしていたときは、動き出しが最大 1.2 秒遅れていました。
- バネの値は Boring Notch の `ContentView.swift` と同じです。開くときは `spring(response: 0.42, dampingFraction: 0.8)`、閉じるときは `spring(response: 0.45, dampingFraction: 1.0)` です。
- 窓の大きさは変えません。カーソルの位置を 60Hz で見て（離れているときは 10Hz）、ホバーを判定します。見えている形の外では窓がマウスを無視するので、クリックは下のアプリに届きます。
- ページの中で動かすのは transform と opacity だけです。
- 返事の Markdown は、確定したブロックを使い回し、伸びている最後のブロックだけを描き直します。
- 待機中にたたんでいるときは、動画もアニメも止めます。「考え中」は、直近30秒の活動か、返事待ち2分以内の送信があるときだけにしています。

## 参考にした製品と写したもの

- [VoiceOS](https://www.voiceos.com/)。Siri の代わりとして自社を1位に置いて比べている、ノッチに住む Mac の AI アシスタントです。依頼にあった「打倒 Siri を掲げるプロダクト」はこの言葉そのままでは検索で特定できず、VoiceOS を仮に当てています。写したのは、ノッチから下へ伸びる黒いパネル、質問を濃い灰色の角丸の面で出し返事を大きな白い文字で出す並び、白い角丸カードで結果を見せる形、下端の入力欄とキーの表示です。
- [Boring Notch](https://github.com/TheBoredTeam/boring.notch)。ホバーで広がる動きとバネの値、離れたら 0.1 秒でたたむこと、ノッチの左右に絵と状態を出すたたんだ状態、上の角が外へ反る形を写しました。GPL-3.0 のため、コードは持ち込んでいません。値をソースで確かめ、Rust と CSS で書き直しています。
- NotchNook、Alcove、DynamicNotch などのノッチ系アプリと iPhone の Dynamic Island からは、返事が届いたときだけ少し広がる「のぞき」の考え方を写しました。
- 他社のロゴ、アイコン、画像は、このリポジトリに入れていません。

## 公式 Muse アプリのキャッシュから読むもの

公式アプリが入っている Mac では、`~/Library/Caches/com.meta.endo/HatchEmbedDurableCache` にある次のファイルを読むだけで使います（`src-tauri/src/endo.rs`）。書き換え、移動、ロックはせず、キャッシュにある URL にも通信しません。中身はログに出しません。形式は非公開なので、ファイルが無い、形が違うときは使わずに今の表示を続けます。2秒ごとに更新時刻と大きさを見て追従します。

| ファイル | 使い方 |
| --- | --- |
| `avatar-image.json` | Muse のアバター画像（WebP、480×480）。左の絵にします |
| `chat-main-transcript.json` | 公式アプリのメインの会話の直近の記録。履歴に重ねて保存します。同じ返事は messageId で、この Mac から送った文は本文と時刻（10分以内）で重複を除きます |
| `avatar-manifest.json` | 状態ごとの動画の名前。本人の Muse の動画そのものは、この Mac には残っていませんでした |

状態ごとの動画には、公式アプリに同梱の `Hatch*.mp4`（`/Applications/Muse.app/Contents/Resources`）を使います。考え中は HatchWorking、新着は HatchWave、広げた状態は HatchIdle です。asset プロトコルで開けるのは、このファイル名の型に合うものだけです。

公式アプリが入っていない Mac では、Muse が `display.draw_png` で送った画像を絵に使います。

## 使っている部品

| 部品 | ライセンス | 用途 |
| --- | --- | --- |
| [tauri-nspanel](https://github.com/ahkohd/tauri-nspanel) 2.1 | MIT OR Apache-2.0（Cargo.toml の license） | 窓を NSPanel にし、メニューバーより上（level 27）に出す |
| tauri-plugin-global-shortcut 2 | MIT OR Apache-2.0 | ホットキー |
| tauri-plugin-autostart 2 | MIT OR Apache-2.0 | ログイン時の起動（LaunchAgent） |
| tauri-plugin-single-instance 2 | MIT OR Apache-2.0 | 二重起動の防止 |
| tauri-plugin-opener 2 | MIT OR Apache-2.0 | リンクを既定のブラウザで開く |
| [marked](https://github.com/markedjs/marked) 18 | MIT | Markdown の字句解析と HTML 化 |
| [DOMPurify](https://github.com/cure53/DOMPurify) 3 | MPL-2.0 OR Apache-2.0 | Markdown から作った HTML のサニタイズ |

窓の部品は、tauri-nspanel のほかに DynamicNotchKit（MIT、SwiftUI 用）と Boring Notch（GPL-3.0、アプリ本体）を比べました。Tauri の窓をそのまま NSPanel にできるのは tauri-nspanel だけでした。Markdown は marked、markdown-it、micromark（いずれも MIT）を比べました。marked を選んだのは、ブロックごとの字句解析の結果に元の文字列が付き、確定したブロックを使い回しやすいためです。

## 裏側との関係

- アプリは `~/Documents/muse-gadget-macos/.venv/bin/muse-mac run --no-browser --name NotchMuse` を絶対パスで起動します。場所は環境変数 `MUSE_GADGET_DIR` で変えられます。`--name` は Muse のデバイス一覧に出る名前で、ペアリングに使う発見用の名前は変わりません。
- ガジェットの標準出力の `Preview:` 行から、ポートと起動ごとのトークンを読みます。トークンはアプリのメモリの中だけに置き、ログ、ファイル、画面には出しません。
- 同じペアリングでガジェットを2つ動かすと、トークンの更新がぶつかります。そのため、ほかに `muse-mac run` が動いているあいだは起動せず、10秒ごとに確かめます。アプリが前回落ちて残したガジェットは、pid ファイルを見て止めます。アプリを終了すると（SIGTERM でも）ガジェットも止めます。
- 会話の履歴は `~/Library/Application Support/jp.konaito.macmuse/history.json`（権限 0600）に保存します。最大2000件です。

## ビルドと導入

```sh
bun install
APPLE_SIGNING_IDENTITY="Apple Development" bun run tauri build
cp -R src-tauri/target/release/bundle/macos/NotchMuse.app ~/Applications/
open -g ~/Applications/NotchMuse.app
```

署名は手元の Apple Development 証明書で行います。ad-hoc 署名だとビルドのたびに署名が変わり、書類フォルダへのアクセスの許可がやり直しになります。許可されるまで、裏側のガジェットは `~/Documents` の中で止まったままになります。

`~/Applications` などに置いた .app を起動すると、ログイン時の起動が `~/Library/LaunchAgents/NotchMuse.plist` に登録されます。`target/` の中から起動したときは登録しません。

## テストと確認

| コマンド | 確かめること |
| --- | --- |
| `cd src-tauri && cargo test` | プレビュー行の読み取り、履歴の重ね合わせと重複の除き方、公式キャッシュの読み取り、バネの値、窓の大きさ |
| `scripts/ui-test.sh` | 画面をブラウザで Tauri の代役につなぎ、開き直したら一番下、読んでいる途中は引き戻さない、Markdown とサニタイズ、時刻順、端末で区別しないことを確かめる |
| `scripts/bench.sh <.app> <名前>` | 開閉、ホバー、ホットキー、送信、返事の流れのあいだの rAF の間隔と、動き出しまでの時間を測る。結果は `bench/<名前>-*.json` |
| `scripts/bench-compare.py <dir> before after` | 測った結果を並べる |
| `scripts/idle-cpu.sh <WebKit の pid...>` | 待機中の CPU を、アプリ、ガジェット、WebKit のプロセスごとに測る |
| `scripts/gadget-state.sh` | 動いているガジェットの GET /state を出す |
| `swift scripts/notch-window.swift` | ノッチの位置と、窓の layer と位置を並べて出す（画面収録の権限は要りません） |

`~/Library/Application Support/jp.konaito.macmuse/ui-events.log` には、ホバー、キーウィンドウ、形と状態の切り替えの時刻だけが残ります。中身は残しません。

## 開発用のフラグ

| 環境変数 | 働き |
| --- | --- |
| `MUSE_NOTCH_FORCE=expanded` | 広げた状態に固定します。マウスを動かさずに見た目を撮るためのものです |
| `MUSE_NOTCH_FORCE=peek` | のぞきの状態に固定します |
| `MUSE_NOTCH_DEV_SEND=<文>` | Muse につながったら、この文を1回だけ送ります |
| `MUSE_NOTCH_BENCH=<名前>` | 計測を流して結果を書き、終了します。パネルをキーウィンドウにはしません |
| `MUSE_GADGET_DIR=<パス>` | muse-gadget-macos の場所 |
