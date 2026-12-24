# NotchMuse の検証の地図

NotchMuse の利用者が触る動きを、機能ごとに確かめる手順の置き場。走らせる前にこの索引を読み、当たる機能のファイルを手順として使う。

## 前提

- `.claude/skills/verify-notchmuse/verify.sh` が Doctor を通ること
- page の検査は Tauri の代役の上で走る。Rust の `set_mode` や NSPanel の key は動かないので、`__mock.calls` で呼び出しを見る
- 実カーソル、実クリック、ノッチの実際の形は、この地図では確かめられない。各機能の「本人の実機確認」に書く

## 機能

- [panel-open-close.md](panel-open-close.md): ノッチの開閉（クリック、ホバー、Esc、外のクリック、ホットキー）
- [composer.md](composer.md): 入力欄（IME、Shift+Return、Return で送る、高さ）
- [thread.md](thread.md): 会話の表示（最下部への追従、Markdown、時刻の順）
- [first-run.md](first-run.md): 初回の設定シートと設定
- [status.md](status.md): 右側の状態表示、承認待ち、未読
- [peek.md](peek.md): 返事が届いたときにノッチの下に出る1〜2行（のぞき）と、20秒で戻る期限

## 報告のしかた

- 確かめた機能と、使った入口（page の検査か、cargo test か、実機か）を書く
- 実機で確かめていない入口を、別の入口で確かめたと書かない
