# ノッチの開閉

ノッチの島は、ホバー（120ms）で開き、離れて100ms後に閉じる。クリックで開くか、ホバーで開いた島をクリックすると、パネルが key になって固定され、離れても閉じない。固定した島は、ノッチの帯（`.top`）をもう一度クリックするか、Esc、島の外のクリック、ホットキー（⌃⌥M）で閉じる。閉じたときにカーソルが島の上に残っていても、ホバーで開き直さない。

## Sub-features

- click-open: 畳んだ島のクリックで開き、入力欄にフォーカスする
- click-close: クリックで開いた（固定した）島を、帯のクリックで閉じる。会話、入力欄、ボタンのクリックでは閉じない
- hover: ホバーで開き、離れると閉じる。ホバーだけではフォーカスしない
- hover-then-click: ホバーで開いた島の1回目のクリックで固定し、2回目の帯のクリックで閉じる
- no-reopen: 閉じたあとカーソルが島の上に残っても開き直さない。離れて戻れば開く
- esc-reset: Esc などで閉じたあとの次のホバーでは、1回目の帯のクリックで閉じない

## How to get to it (user POV)

- カーソルをノッチに乗せる、離す
- ノッチをクリックする、もう一度ノッチの帯（カメラの横の行）をクリックする
- 入力欄で Esc、島の外をクリック、⌃⌥M

## Driving it with verify.sh

Preconditions: `verify.sh` の Doctor が通る。

- **click-open、click-close、hover-then-click、esc-reset。** `verify.sh ui` を走らせる。`ui-test.txt` に次の行が PASS で出る
  - `a click-opened panel closes on a click on the notch row, not inside`（`afterRowClick` が `collapsed`、`released` が1）
  - `hover-opened: the first row click holds it, the second closes`
  - `after Esc, a hover-open does not close on its first row click`
  - `a click on the notch row lands in .top, also over the settings sheet`（帯の5点が `.top` に当たる）
  - `clicking the open panel focuses the input; hover does not`
- **hover、no-reopen。** `verify.sh rust` を走らせる。`cargo-test.txt` に次が ok で出る
  - `tests::hover_opens_and_leaving_closes`
  - `tests::leaving_a_key_panel_keeps_it_open`
  - `tests::closed_by_a_click_while_over_it_stays_closed`
  - `tests::closed_after_coming_back_stays_closed`

本人の実機確認（自分ではカーソルを動かさない）:

1. ノッチを素早くクリックして開き、入力欄にカーソルが出ることを見る
2. カーソルを帯から動かさずにもう一度クリックし、閉じたまま開き直さないことを見る
3. ホバーで開いて離れ、閉じることを見る
4. クリックで開き、会話と入力欄をクリックしても閉じないことを見る

## Gotchas

- 代役では `set_mode` を呼ぶと `notch://mode` がすぐ返る。実機では Rust のバネのあとで、`data-mode` が変わるまで少し遅れる
- bench モード（`scripts/bench.sh`）は `pinned` なので、カーソル監視の判定もクリックも通らない。開閉の速さだけを測る
- 帯のアバターは公式アプリを開き、承認待ちのときの右の文字は Muse を開く。どちらも `mousedown` を止めるので、開閉には使われない
