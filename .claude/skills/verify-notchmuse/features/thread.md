# 会話の表示

会話は開いたときに最下部から始まり、最下部にいる間は流れてくる返事に追従する。上を読んでいる間は引き戻さず、「新しいメッセージ」を出す。Muse の返事は Markdown で描き、script などは取り除く。

## Sub-features

- reopen-bottom: 開き直すと最初の描画から最下部
- no-pull: 上を読んでいる間は引き戻さない
- follow: 最下部では追従する
- markdown: 見出し、表、コード、リンクを描き、script を除く
- order: 公式アプリの古い履歴を時刻の順に置く

## How to get to it (user POV)

- 島を開いて会話を読む、上へスクロールする

## Driving it with verify.sh

Preconditions: `verify.sh` の Doctor が通る。

- **全部。** `verify.sh ui`。`reopen starts and stays at the bottom`、`reading older messages is not interrupted`、`following the bottom while a reply streams`、`markdown renders and is sanitized`、`older history is placed in time order`、`replies to other devices are not set apart` が PASS

## Gotchas

- 代役の会話は40件の固定の文。長い返事の流れ方は `muse://update` を自分で emit して作る
