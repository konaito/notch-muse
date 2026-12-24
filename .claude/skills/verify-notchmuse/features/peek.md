# のぞき（peek）

返事、caption、表示の画像が届くと、ノッチの下に1〜2行が出る。出てから20秒で、たたんだ状態に戻る。出ている間に次が届くと、文を差し替えて、そこから20秒を数え直す。広げている間は出さない。

20秒は page と Rust の両方で数える。page は `notch://mode` の peek を受け取った時から数える（`src/main.ts` の `holdPeek`）。Rust はカーソルの監視ループで、peek を最後に頼まれた時から数える（`src-tauri/src/lib.rs` の `peek_is_over`）。時間の正本は Rust の `PEEK_SHOWN` で、snapshot の `peek_ms` で page に渡す。

## Sub-features

- expire: peek に入ってから `peek_ms` で `set_mode` の collapsed を頼む
- late-start: 描画が止まっていて peek に入るのが遅れても、入った時から数える（画面が消えている間に返事が届いた場合）
- restart: peek の間に次が届くと、時間を数え直す
- native-guard: page のタイマーが遅れても、Rust の監視ループが戻す。`MUSE_NOTCH_FORCE=peek` で固定した peek は戻さない

## How to get to it (user POV)

- Muse から返事が届くのを待つ。ほかの端末で Muse に話しかけてもよい

## Driving it with verify.sh

Preconditions: `verify.sh` の Doctor が通る。

- **expire、late-start、restart。** `verify.sh ui` を走らせる。`ui-test.txt` に次の行が PASS で出る。判定は `#island` の `data-mode` と、`__mock.calls` の `set_mode` の並び
  - `a peek goes back to collapsed after its time`（`setModes` が peek、collapsed）
  - `a peek that starts late (frames were stopped) still goes back after its time`（`whileStopped` が空、`enteredLate` と `halfway` が peek、`end` が collapsed）
  - `a second reply while peeking shows for its full time`（`pastTheFirst` が peek、`setModes` が peek、peek、collapsed）
- **native-guard。** `verify.sh rust` を走らせる。`cargo-test.txt` に次が ok で出る
  - `tests::a_peek_is_over_after_its_time_and_not_before`
  - `tests::a_peek_asked_for_again_gets_its_full_time`
  - `tests::only_an_unpinned_peek_runs_out`
  - `tests::a_reading_older_than_the_request_does_not_end_the_peek`

検査の書き方:

- 時間は `await update({ peek_ms: 1000 })` で差し替える。20秒は待たない。短くしすぎると、2通目が1通目の期限より先に届く余裕（`PEEK` の4割から150msを引いた時間）が無くなり、検査が不安定になる
- 描画が止まった状態は、`window.requestAnimationFrame` を、コールバックを溜めるだけの関数に差し替えて作る。本物に戻してから、溜めた分を本物に渡す。`peek()` は rAF を2回重ねて呼ぶので、戻す前に流すと2回目がまた溜まる
- peek を出すには、新しい `key` の `role: "muse"`、`status: "done"` のメッセージを足して `muse://update` を emit する。`mine: true` にすると未読の印は動かない

実機の記録で確かめる方法（常駐のアプリには触れず、ログを読むだけ）:

```sh
scripts/peek-durations.py --since 2026-12-26
```

`longer than 25s` が0件なら、残った peek は無い。1件以上のときは `ended by` と `hover` を見る。

本人の実機確認:

1. ほかの端末で Muse に話しかけ、返事がノッチの下に出て、約20秒で戻ることを見る
2. 画面を消している間に返事を届かせ、画面を点けて、出た1行が約20秒で戻ることを見る

## Gotchas

- 代役の `set_mode` は、Rust の `set_mode_now` と同じく、いまと同じ mode を頼まれてもイベントを出さない。peek の間の2通目では `notch://mode` が来ないので、page は自分で数え直す。代役が毎回イベントを出すと、数え直しを外しても検査が通ってしまう
- `ui-events.log` を書くのは page。画面が消えている間に Rust が peek を戻しても、`mode:collapsed` が記録されるのは page が動き出した後になる。集計では長く見える行が残りうるので、`ended by` と `hover` で読み分ける
- Rust の時間は `Instant` で数える。Mac がスリープしている間は進まないので、スリープをまたいだ peek は、復帰してから残りの時間で戻る
- 返事、caption、画像が20秒以内に続けて届く間は、数え直すので peek が出続ける。集計では「25秒より長い、`ended by` が collapsed、`hover` が no」の行になり、残った peek と同じ見え方になる
- 右側の「新着」の印は peek と別で、開くまで残る
- 2026-12-25 までの版は、peek を頼んだ時から6.5秒を数えていた。描画が止まっている間にタイマーが切れ、後から入った peek が残った（issue #19）
