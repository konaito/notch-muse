# 右側の状態表示

ノッチの右側は Muse の状態（考え中、サブエージェント待ち、待機中など）を出す。承認待ちがあれば件数を出し、押すと Muse を開く。ほかの端末への返事が来たら未読にし、見たら消す。

## Sub-features

- activity: activity_code に合った文言
- approvals: 承認待ちが未読より優先し、押すと Muse を開く
- approvals list: 広げたパネルの上に承認待ちを1件ずつ並べる（題、アプリ、残り時間、期限切れ）。行を押すと Muse を開く。承認と拒否は送れない（SDK に API が無く、公式の sentinel の API はガジェットの認証を 403 で断る。2026-12-09 に確認）
- unread: ほかの端末への返事で未読、この Mac への返事では未読にしない、開いて見たら消える

## How to get to it (user POV)

- ノッチの右側を見る、承認待ちの文字を押す

## Driving it with verify.sh

Preconditions: `verify.sh` の Doctor が通る。

- **全部。** `verify.sh ui`。`right side shows Muse's activity`、`approvals outrank unread and open Muse`、`unread clears when seen; this Mac's replies do not mark it`、`panel lists pending approvals with app and time left; a row opens Muse` が PASS。判定は `#island` の `data-status`、`.status` の `data-count`、`.approval` の `data-approval-id` と `data-expired`
- **一覧の中身の取り出し。** `verify.sh gadget` の `test_pending_approvals_keep_title_app_and_expiry_for_the_token_guarded_chat_only` と、`verify.sh rust` の `approvals_keep_id_title_app_and_times_and_drop_entries_without_an_id`

## Gotchas

- 文言は i18n で変わるので、判定は `data-status` を先に見る
- 承認待ちの題には `{assistant}` が入ることがある。page が `state.muse_name`（無ければ Muse）に置き換える
- 実際の承認待ちの `display` のキーは、公式アプリの同梱の見本（card_title、permission_question.text、summary_title、reason、display_name）から決めた。実物の承認待ちでは、まだ見ていない
