# NotchMuse

[English](README.md) | 日本語

NotchMuse は、Muse を Mac のノッチに住まわせる Tauri v2 のアプリです。ノッチの左右に Muse と状態を出し、カーソルを合わせるかホットキーを押すと、ノッチから下に広がってチャットになります。

紹介ページ: https://konaito.github.io/notch-muse/?lang=ja

**NotchMuse は Meta とは無関係の非公式アプリです。** Meta が作ったものでも、認めたものでもありません。Muse は Meta の製品の名前です。

配るのはソースだけです。ビルド済みのアプリ（.app、DMG、Homebrew など）は配りません。使う人がそれぞれ自分の Mac でビルドし、自分の Muse アカウントで作った SDK トークンでつなぎます。

## できること

- ノッチの左に Muse のアバター、右に状態を出します。アバターを押すと Muse を開きます。公式の Muse デスクトップアプリが入っていればそれを前面に出し、無ければ Web 版（https://muse.ai/）をブラウザで開きます。muse.ai のトップは、Muse を「Web, iOS, Android」で使えると書き、ログインの入り口を置いています。チャットの画面に直接入る URL は確かめていません。
- 右には、ふだんは Muse がいま何をしているか（待機中、作業中、何か作っています、サブエージェント待ちなど）を出します。承認待ちがあるときは件数を、ほかの端末に来た返事をまだ見ていないときは新着の印を出します。両方あるときは承認待ちを先に出します。
- ノッチにカーソルを合わせるか `⌃⌥M` を押すと、幅520pt、高さ500ptのパネルに広がり、Muse と話せます。返事は Markdown で出します。
- 会話に出るものは、公式アプリのデータの設定で変わります。
  - オフ（既定）のときは、この Mac から送った文と、それへの返事と、ほかの端末に届いた Muse の返事を出します。スマートフォンで打った質問は出ません。受信ストリームに届くのは Muse の側だけだからです。
  - オンのときは、公式 Muse アプリのメインの会話の直近の記録も読みます。ほかの端末で打った質問も含めて、この Mac の会話と時刻順に並べます。
- 返事や Muse の表示が届くと、ノッチの下に1〜2行だけ出して、20秒で戻ります。出ている間に次が届くと、そこから20秒です。
- Muse が `display.set_caption`、`display.draw_png`、`display.draw_url` で送った文と画像を、会話の最後の表示カードに出します。
- 初めて使うときは、パネルのチャットの場所に登録のフォームが出ます。SDK トークンの入力、データの扱いの説明、Bluetooth でのペアリング、つながったことの確認までを、画面の案内だけで進められます。
- 画面の言葉は日本語と英語です。macOS の優先する言語の先頭が日本語なら日本語、それ以外なら英語で出します。Bluetooth の許可のダイアログの説明も日英を用意しています。

## 必要なもの

- ノッチのある Mac と macOS 14 以降。ノッチの無い Mac でも画面の上端に出ますが、確かめたのはノッチのある MacBook だけです。
- Muse のアカウントと、Muse アプリを入れたスマートフォン（iPhone か Android）。
- 自分の SDK トークン。https://gadgets.muse.ai/settings/sdk-tokens で、自分の Muse アカウントで作ります。
- ビルドの道具。Xcode Command Line Tools、Rust、bun、uv です。

```sh
xcode-select --install
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
curl -fsSL https://bun.sh/install | bash
curl -LsSf https://astral.sh/uv/install.sh | sh
```

## ビルドと導入

```sh
git clone https://github.com/konaito/notch-muse.git
cd notch-muse
scripts/install.sh
```

`scripts/install.sh` は次のことを順に行います。

1. 必要な道具がそろっているかを確かめます。足りないときは、入れ方を出して止まります。
2. 裏で動くガジェット（`gadget/`）の Python 環境と Bluetooth の部品を、`~/Library/Application Support/NotchMuse/gadget` に作ります。Muse Gadget SDK は `gadget/uv.lock` で決めたコミットのものを入れます。
3. NotchMuse をビルドして署名します。
4. `~/Applications/NotchMuse.app` に置いて起動します。前の版があれば `NotchMuse.app.previous` に残します。

ビルドだけして入れないときは `scripts/install.sh --build-only` を使います。できたアプリは `src-tauri/target/release/bundle/macos/NotchMuse.app` にあります。

### 署名と macOS の許可

キーチェーンに「Apple Development」の証明書があれば、それで署名します。Xcode の Settings → Accounts で Apple ID を足すと、無料で作れます。証明書が無ければ ad-hoc で署名します。使う証明書は `APPLE_SIGNING_IDENTITY` で指定できます。

ad-hoc で署名すると、ビルドし直すたびに署名が変わります。そのため macOS は、Bluetooth の許可をもう一度求めます。キーチェーンも、NotchMuse が SDK トークンを読む前に、もう一度確認を出します。どちらも許可すれば使い続けられます。何度もビルドする人は、Apple Development の証明書を使うと手間が減ります。

ログインのときに起動するよう、`~/Library/LaunchAgents/NotchMuse.plist` を登録します。`~/Applications` などに置いた .app を起動したときだけ登録し、`target/` の中から起動したときは登録しません。

## 初めてつなぐ

起動したら、ノッチにカーソルを合わせてパネルを広げます。ペアリングの情報が無いあいだは、チャットの場所に登録のフォームが出ます。

1. **トークン**: SDK トークンを貼って保存します。トークンは macOS のキーチェーン（項目名「NotchMuse SDK token」）にだけ保存します。右上の「?」ボタンで、トークンを作るページを開けます。
2. **データの扱い**: NotchMuse がこの Mac で何をするかを読み、確認の欄に印を付けます。スマートフォンが iPhone か Android かを選びます。
3. **ペアリング**: 「ペアリングを始める」を押すと、Mac が Bluetooth でガジェットとして名乗ります。スマートフォンの Muse アプリで、設定 → デバイス → デバイスを追加 を開き、フォームに出た `MuseGadgetXXXXXX` の名前を選びます。コミュニティのデバイスについての確認が出たら受け入れ、ネットワークは「今の接続を使う」を選びます。待つのは10分までです。
4. **確認**: Muse が確かめると、フォームが消えてチャットになります。右の状態が「待機中」になれば、つながっています。

Android で名前が出ないときは、ペアリングを止めて、Android を選んでやり直してください。iPhone では名前だけを知らせ、Android では名前とサービスを一緒に知らせます。iPhone で名前とサービスを一緒に知らせると、名前が途中で切れて見つからなかったためです。

ペアリングした後につながりが切れたときは、フォームには戻らず、右の状態に「再接続中」と出します。フォームが出るのは、ペアリングの情報が無いときだけです。

入力欄の行の右端の歯車で設定を開けます。公式アプリのデータを読むかどうかの切り替えと、SDK トークンの入れ直しができます。

## SDK の規約の要点

Muse Gadget SDK のトークンには、[Gadget SDK Terms](https://gadgets.muse.ai/sdk-terms) がかかります。使う前に原文を読んでください。ここには、このアプリに関わる文を原文のまま抜き出します。

- トークンは自分のアカウント専用で、個人的で非営利の用途に限られます。「personal, non-commercial use with your own Muse account」「it is personal to you. Other than by embedding it as described below, do not share or publish it.」
- 売るものや、広く公開して配るものに、トークンを入れてはいけません。「You may not embed it in any device that you sell」「that you advertise, offer, or list publicly or through any marketplace or application store」「Any other distribution requires Meta's prior written permission.」
- ほかの人がペアリングするときは、その前に、デバイスがその人の情報で何をするかを知らせる義務があります。「you must inform them, before they pair it using their Muse credentials, what the device does with their information.」
- Meta が作った、または認めたように見せてはいけません。「You may not represent in any way that the device is made by or endorsed by Meta.」
- 利用の制限を外したり、Meta が無効にした機能を有効にしたりしてはいけません。「You may not circumvent or remove any usage restriction or safety measure, or enable functionality that Meta has disabled.」
- SDK は製品としての保証がありません。「They are not a supported product and not a developer platform.」

規約には、ソースコードを公開することを直接定めた文はありません。SDK のコードは Apache License 2.0 で、規約は「The source code license does not grant any right to Gadget SDK Tokens.」と書いています。このリポジトリが配るのはソースだけで、トークンは入っていません。トークンは使う人がそれぞれ自分で作り、自分の Mac のキーチェーンに入れます。ビルドしたアプリを人に配ったり、トークンを入れたまま渡したりしないでください。

## データの扱い

- Muse との会話は、Muse Gadget SDK の暗号化されたセッションで、Muse のサーバーとこの Mac のあいだを行き来します。NotchMuse が会話をほかの場所へ送ることはありません。
- 会話の記録は `~/Library/Application Support/jp.konaito.macmuse/history.json` に保存します。権限は 0600 で、最大2000件です。
- SDK トークンはキーチェーンに保存します。ペアリングのとき、ガジェットの標準入力に1行で渡し、ガジェットが暗号化されたペアリングの手順でスマートフォンの Muse アプリへ渡します。コマンドの引数、環境変数、ファイル、ログには出しません。
- ペアリングの情報（デバイスのアクセストークンなど）は、ガジェットが `~/Library/Application Support/MuseMacGadget` に保存します。フォルダは 0700、ファイルは 0600 です。人に渡さないでください。
- ガジェットは、`127.0.0.1` の空いたポートで画面用の API を開きます。チャットの読み書きには、起動ごとに作るトークンが要ります。NotchMuse はこのトークンをメモリの中だけに置きます。
- `~/Library/Application Support/jp.konaito.macmuse/ui-events.log` には、ホバー、キー、開閉の時刻だけを残します。会話の中身は残しません。

## リスク

- **非公開の受信ストリーム**: Muse の返事は、SDK に API の無い `POST /chat/subscribe` のストリームで受け取ります（`gadget/src/muse_mac/link.py`）。SDK の内部の `LinkSession` に頼っているので、Muse 側か SDK の変更で、返事が届かなくなることがあります。規約の「Meta が無効にした機能を有効にしない」にあたるかどうかは、確かめられていません。気になる人は使わないでください。
- **公式アプリのキャッシュ**: 設定で「公式アプリのデータ」をオンにすると、公式の Muse デスクトップアプリが `~/Library/Caches/com.meta.endo/HatchEmbedDurableCache` に置いたファイル（アバター、直近の会話）を読み、`/Applications/Muse.app` に同梱の状態の動画（`Hatch*.mp4`）をノッチに出します。読むだけで、書き換え、移動、送信はしません。形式は公開されていないので、公式アプリの更新で読めなくなることがあります。既定ではオフです。
- **保証が無いこと**: Muse Gadget SDK は「not a supported product」です。予告なく動かなくなることがあります。Meta はトークンのアクセスをいつでも止められます。
- **コミュニティのデバイス**: 公式のガジェットと違い、メーカーの証明はありません。自分の Mac を自分のアカウントでペアリングするためのものです。
- **アプリの中からのペアリングは、最後まで確かめていません**: 登録のフォームと、ペアリングが済んだらチャットに切り替わることは、ガジェットをまねたスクリプトでも確かめました。NotchMuse への Bluetooth の許可、アプリの中からの広告、スマートフォンでの確定は、アプリからはまだ試していません。作者の Mac がペアリング済みだったためです。同じガジェットのコードをコマンドで動かしたペアリングは通っています。上流は iOS の Muse で通ったと書いていて、作者の Mac もその方法でペアリングしました。アプリの中からのペアリングがうまくいかないときは、issue で知らせてください。

## 公式 Muse アプリのデータ（オプトイン）

設定でオンにしたときだけ、次のファイルを読みます（`src-tauri/src/endo.rs`）。読むだけで、書き換え、移動、ロックはせず、キャッシュにある URL にも通信しません。中身はログに出しません。ファイルが無いときや形が違うときは使わずに、今の表示を続けます。

| ファイル | 使い方 |
| --- | --- |
| `avatar-image.json` | Muse のアバター画像。ノッチの左の絵にします |
| `chat-main-transcript.json` | 公式アプリのメインの会話の直近の記録。この Mac の会話と時刻順に並べ、同じ返事は messageId で重ねます。`reactions` にある Muse の絵文字リアクションを、そのメッセージの下に出します |
| `avatar-manifest.json` | 状態ごとの動画の名前 |

状態の動画には `/Applications/Muse.app/Contents/Resources` の `Hatch*.mp4` を使います。オフで起動したときは、アプリの画面からこの動画を開けません。起動中にオフにしたときは動画を出すのをやめ、次に起動したときから開けなくなります。

オフのときは、Muse が `display.draw_png` で送った画像をアバターに使います。

## 裏で動くガジェット

`gadget/` は [rjohnt/muse-gadget-macos](https://github.com/rjohnt/muse-gadget-macos)（Apache-2.0）の写しに、チャットの受信、キーチェーンからのトークンの受け取り、ガジェット名の読み出しを足したものです。上流からの変更は [gadget/README.md](gadget/README.md) にあります。

submodule や fork ではなく、写しをこのリポジトリに入れています。上流に無い変更を置くための公開リポジトリをもう1つ作らずに済み、`git clone` 1回でビルドできるためです。Muse Gadget SDK 本体は写さず、`gadget/uv.lock` でコミットを決めた依存のまま入れます。

- NotchMuse は、ガジェットを `muse-mac run`（ペアリングのときは `muse-mac pair`）で起動し、落ちたら起動し直します。
- ガジェットの標準出力の `Preview:` 行から、ポートと起動ごとのトークンを読みます。
- 同じペアリングでガジェットを2つ動かすと、トークンの更新がぶつかります。そのため、同じ状態フォルダで別の `muse-mac` が動いているあいだは起動しません。
- アプリを終了すると（SIGTERM でも）ガジェットも止めます。

## 設定と環境変数

| 環境変数 | 働き |
| --- | --- |
| `MUSE_GADGET_DIR=<パス>` | ガジェットの環境の場所。既定は `~/Library/Application Support/NotchMuse/gadget` |
| `NOTCHMUSE_STATE_DIR=<パス>` | ペアリングの状態フォルダ。既定は `~/Library/Application Support/MuseMacGadget` |
| `NOTCHMUSE_KEYCHAIN_SERVICE=<名前>` | トークンを入れるキーチェーンの項目名。既定は `NotchMuse SDK token` |
| `NOTCHMUSE_IMPORT_ENV_FILE=<パス>` | muse-gadget-macos の `.env`（権限 0600）からトークンを1回だけキーチェーンへ移します。キーチェーンに入っていればなにもしません |
| `MUSE_NOTCH_FORCE=expanded` / `peek` | 広げた状態かのぞきの状態に固定します。見た目を撮るためのものです |
| `MUSE_NOTCH_DEV_SEND=<文>` | つながったら、この文を1回だけ送ります |
| `MUSE_NOTCH_BENCH=<名前>` | 計測を流して結果を書き、終了します |

`scripts/dev-firstrun.sh` は、bundle id を `jp.konaito.macmuse.dev` に変えた「NotchMuse Dev」をビルドし、新しい状態フォルダと別のキーチェーンの項目で起動します。ペアリング済みの Mac でも、本物のペアリングとトークンに触らずに、登録のフォームを確かめられます。英語の画面は、起動の引数に `-AppleLanguages "(en)"` を付けると、macOS の設定を変えずに確かめられます。

`NOTCHMUSE_DEV_START_PAIRING=name-only` は、`NOTCHMUSE_STATE_DIR` と既定以外の `NOTCHMUSE_KEYCHAIN_SERVICE` を一緒に渡したときだけ効きます。合成の偽トークンをその項目に保存して、起動と同時にペアリングを始めます。`MUSE_GADGET_DIR` に、ガジェットの出力をまねるスクリプトを置けば、Bluetooth もスマートフォンも無しで、フォームの切り替わりを確かめられます。

## テストと確認

| コマンド | 確かめること |
| --- | --- |
| `cd src-tauri && cargo test` | プレビュー行とガジェット名の読み取り、ガジェットのプロセスの見分け方、SDK トークンの形、設定の既定値、履歴の重ね合わせ、公式キャッシュの読み取り、バネの値、窓の大きさ |
| `cd gadget && .venv/bin/python -m pytest` | ガジェットのコマンド、チャットの受信、標準入力からのトークン、ガジェット名の読み出し |
| `scripts/ui-test.sh` | 画面をブラウザで Tauri の代役につなぎ、会話の表示、クリックでのフォーカス、キーの表示と変換中の return、登録のフォームの流れ、アバターのクリック、右側の表示、設定、英語の表示を確かめます |
| `scripts/bench.sh <.app> <名前>` | 開閉、ホバー、送信のあいだの描画の間隔と、動き出しまでの時間を測ります |
| `scripts/gadget-state.sh` | 動いているガジェットの GET /state を出します |
| `scripts/peek-durations.py` | `ui-events.log` から、のぞきが出ていた秒数を数えます。25秒より長く残ったものを、終わり方とホバーの有無つきで並べます |

## 動き

| 状態 | 見た目 | 出るとき |
| --- | --- | --- |
| たたんだ状態 | ノッチと同じ高さの黒い帯。左に Muse、右に状態 | ふだん |
| のぞき | ノッチの下に1〜2行だけ広がる | 返事や caption が届いたとき（20秒で戻る） |
| 広げた状態 | 幅520pt、高さ500ptの黒いパネル。会話、表示カード、入力欄 | ホバー、クリック、ホットキー |

- ホバーで広げたときは入力欄にフォーカスを移しません。今使っているアプリのキー入力を奪わないためです。ノッチを押して開いたとき、広がったパネルを押したとき、ホットキーで開いたときは、パネルをキーウィンドウにして入力欄にフォーカスを入れるので、そのまま打てます。アプリ自体は前面に出ず、前面のアプリは変わりません。
- 会話の文字をドラッグで選んだときは、選んだ文字を残し、入力欄へは移りません。
- 入力欄の右のキーの表示は、欄が空のあいだはホットキー（`⌃⌥M`）、1文字でも入ると送信の return（`↩`）です。日本語の変換中は表示を変えず、変換を確定する return では送信しません。2つの表示は同じ幅の枠の中で入れ替えるので、入力欄の幅は変わりません。
- 設定は、入力欄の行の右端の歯車から開きます。
- カーソルが離れると 0.1 秒でたたみます。入力中はたたみません。
- 開き直すと、いつも会話の一番下から始まります。上にスクロールして読んでいるあいだに返事が届いても引き戻さず、「新しいメッセージ」の印を出します。
- アバターを押したときは、パネルの開閉はせず、Muse を開くだけです。パネルのほかの場所を押すと、これまでどおり広げます。

### ノッチの右側

| 表示 | 出るとき | 押したとき |
| --- | --- | --- |
| 承認待ちの件数（黄色） | Muse の `approvals.snapshot` に待ちがあるとき | たたんだ状態ではパネルを広げます。広げたパネルの上に、承認待ちを1件ずつ並べます。各行には、Muse が何の許可を求めているか、どのアプリか、期限までの残り時間を出します。行か「承認待ち N件」を押すと、公式の Muse（無ければ Web 版）を開きます |
| 新着（白い点） | この Mac 以外に来た返事を、まだパネルで見ていないとき | パネルを広げます。会話の一番下まで見ると消えます |
| Muse の状態 | ふだん。受信ストリームの `agent.status` の `activity_code` を短い言葉にします | パネルを広げます |

- 承認と拒否は NotchMuse からはできません。Muse Gadget SDK に、承認を送る API が無いためです。公式アプリは非公開の API で送っていますが、NotchMuse は使いません。
- `agent.status` は状態が変わったときだけ届きます。待機中に29分見て届いたのは、つないだときの `online` の1件だけでした（2026-11-29 の実測）。
- 「この Mac 以外に来た返事」は、ガジェットが返事の出所を見分けられたもの（`mine` が false）と、公式アプリのデータをオンにしたときの公式アプリの会話の記録から来た返事です。ストリームで出所が実際に届くかは、まだ確かめられていません。

開閉は、WKWebView にかけた CAShapeLayer のマスクを CASpringAnimation で動かして作ります（`src-tauri/src/island.rs`）。バネの値は [Boring Notch](https://github.com/TheBoredTeam/boring.notch) と同じです。Boring Notch は GPL-3.0 なので、コードは持ち込まず、値をソースで確かめて書き直しています。見た目は [VoiceOS](https://www.voiceos.com/) などのノッチのアプリを参考にしました。他社のロゴとアイコンは、このリポジトリに入れていません。例外は紹介ページのアバターの画像（`site/muse-avatar*.png` と `site/og.png` のアバターの部分）です。これは作者本人の Muse のアバターで、このプロジェクトのライセンスの対象外です（[NOTICE](NOTICE) を見てください）。

## 使っている部品

| 部品 | ライセンス | 用途 |
| --- | --- | --- |
| [Tauri](https://tauri.app/) 2 と公式プラグイン（global-shortcut、autostart、single-instance、opener） | MIT OR Apache-2.0 | アプリの土台、ホットキー、ログイン時の起動、二重起動の防止、リンク |
| [tauri-nspanel](https://github.com/ahkohd/tauri-nspanel) 2.1 | MIT OR Apache-2.0 | 窓を NSPanel にし、メニューバーより上に出す |
| [security-framework](https://github.com/kornelski/rust-security-framework) 3 | MIT OR Apache-2.0 | キーチェーンの読み書き |
| [marked](https://github.com/markedjs/marked) 18 | MIT | Markdown |
| [DOMPurify](https://github.com/cure53/DOMPurify) 3 | MPL-2.0 OR Apache-2.0 | Markdown から作った HTML のサニタイズ |
| [muse-gadget-macos](https://github.com/rjohnt/muse-gadget-macos)（`gadget/` に写したもの） | Apache-2.0 | Bluetooth のペアリングと Muse のセッション |
| [Muse Gadget SDK](https://github.com/facebookincubator/muse-gadget-sdk)（依存として入れる） | Apache-2.0 | ペアリングと暗号化されたセッション |

## ライセンス

Apache License 2.0 です。[LICENSE](LICENSE) と [NOTICE](NOTICE) を見てください。`gadget/` の元のライセンスと NOTICE は `gadget/LICENSE` と `gadget/NOTICE` にあります。SDK トークンの扱いには、このライセンスとは別に Gadget SDK Terms がかかります。
