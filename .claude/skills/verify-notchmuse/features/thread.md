# 会話の表示

会話は開いたときに最下部から始まり、最下部にいる間は流れてくる返事に追従する。上を読んでいる間は引き戻さず、「新しいメッセージ」を出す。Muse の返事は Markdown で描き、script などは取り除く。

## Sub-features

- reopen-bottom: 開き直すと最初の描画から最下部
- no-pull: 上を読んでいる間は引き戻さない
- follow: 最下部では追従する
- markdown: 見出し、表、コード、リンクを描き、script を除く
- order: 公式アプリの古い履歴を時刻の順に置く
- link-card: Muse のリンクカード（公式アプリでは画像と題の付いたカード）を、題をリンク文字にしたリンクで出す。カードの URL は返事の本文に入っていない

## How to get to it (user POV)

- 島を開いて会話を読む、上へスクロールする

## Driving it with verify.sh

Preconditions: `verify.sh` の Doctor が通る。

- **全部。** `verify.sh ui`。`reopen starts and stays at the bottom`、`reading older messages is not interrupted`、`following the bottom while a reply streams`、`markdown renders and is sanitized`、`link cards show as links`、`older history is placed in time order`、`replies to other devices are not set apart` が PASS

- **link-card の組み立て。** `verify.sh rust` の `endo::tests::transcript_keeps_link_cards_as_links`、`presentation_links_only_take_web_urls`、`backend::tests::merge_shows_link_cards_as_links`、`transcript_card_is_hidden_when_the_reply_already_shows_its_link` 、`merge_skips_finished_replies_with_no_text_and_no_links` と、`verify.sh gadget` の `test_chat_log_keeps_link_cards_*`、`test_chat_log_shows_a_delta_presentation_card_on_its_owner_message`、`test_chat_log_hides_a_finished_reply_with_no_text_and_no_links` が PASS

## Gotchas

- リンクカードは、公式アプリのキャッシュでは本文が空の別メッセージ（`presentationCarrier: true`、`presentations[].kind` が `external_link`）として入る。返事のストリームでは、カード1枚ごとに `delta.presentation` イベントの最上位（`kind`、`data.url`、`display_text`、持ち主の `message_id`）で届く。持ち主のメッセージは、本文が空の `delta.message_done`（`chat_context` に `device_id` が無い）で終わる（2026-12-03 に実機で確認）。形は `gadget/tests/fixtures/delta_presentation_turn.json` にある。gadget の `/state` の `link.rich_shapes` と `link.presentation_kinds` に、届いた形（キーと型だけ）が残る

- 代役の会話は40件の固定の文。長い返事の流れ方は `muse://update` を自分で emit して作る
