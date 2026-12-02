# 右側の状態表示

ノッチの右側は Muse の状態（考え中、サブエージェント待ち、待機中など）を出す。承認待ちがあれば件数を出し、押すと Muse を開く。ほかの端末への返事が来たら未読にし、見たら消す。

## Sub-features

- activity: activity_code に合った文言
- approvals: 承認待ちが未読より優先し、押すと Muse を開く
- unread: ほかの端末への返事で未読、この Mac への返事では未読にしない、開いて見たら消える

## How to get to it (user POV)

- ノッチの右側を見る、承認待ちの文字を押す

## Driving it with verify.sh

Preconditions: `verify.sh` の Doctor が通る。

- **全部。** `verify.sh ui`。`right side shows Muse's activity`、`approvals outrank unread and open Muse`、`unread clears when seen; this Mac's replies do not mark it` が PASS。判定は `#island` の `data-status` と `.status` の `data-count`

## Gotchas

- 文言は i18n で変わるので、判定は `data-status` を先に見る
