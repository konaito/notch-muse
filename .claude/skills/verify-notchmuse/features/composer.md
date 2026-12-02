# 入力欄

入力欄は textarea で、Return で送り、Shift+Return で改行する。6行まで伸び、その先は中でスクロールする。IME の変換を確定する Return では送らない。空のときはホットキーの表示、文字があるときは ↩ の表示になる。

## Sub-features

- send: Return で送り、欄を空にして1行に戻す
- newline: Shift+Return で改行し、送らない
- ime: 変換中と確定の Return（keyCode 229）では送らない
- grow: 6行まで伸び、会話の下端を同じだけ上げる

## How to get to it (user POV)

- 島を開き、入力欄に打つ

## Driving it with verify.sh

Preconditions: `verify.sh` の Doctor が通る。

- **send、newline。** `verify.sh ui`。`real keys: Shift+Return adds a line and does not send` と `real keys: Return sends the lines as typed and clears the field` が PASS。agent-browser の実キーで打っている
- **ime。** `key hint switches to Return after typing, not while composing` と `a late IME Return (229) never sends, with or without Shift` が PASS
- **grow。** `multi-line input grows to six lines, then scrolls; back to one line after sending` が PASS

## Gotchas

- 合成の KeyboardEvent では改行も送信も起きない。実キーの検査は `ui-test.sh` の後半にある
