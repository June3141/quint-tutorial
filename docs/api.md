# API の仕様

API の振る舞いを、開発者向けにまとめたものです。
規則を決めているのは [`spec/`](../spec/) の仕様と [`tests/api/`](../tests/api/) のテストです。
このページと食い違ったら、仕様とテストが正しいので、このページを直します。

- [共通](#共通)
- [利用者](#利用者)
- [在庫](#在庫)
- [取り置き](#取り置き)
- [拒否の一覧](#拒否の一覧)

## 共通

### 認証

`GET /health` 以外は `Authorization: Bearer <トークン>` が必要です。
`Bearer` は大文字小文字を区別しません。
トークンがない、誤っている、期限切れ、削除された利用者のものなら `401` を返します。

トークンは発行から 90 日で切れます。
サーバーはトークンを平文では保存せず、SHA-256 だけを持ちます。

仕様: [`spec/users/users.qnt`](../spec/users/users.qnt)
テスト: [`tests/api/auth.rs`](../tests/api/auth.rs)

### 拒否の本文

拒否は `{"code": "<名前>", "error": "<説明>"}` の形で返します。
`code` はクライアントが分岐に使う固定の名前で、`error` は人が読む説明です。
`401` と `403` と `500` は `code` を持たず、`{"error": "<説明>"}` だけを返します。

在庫と取り置きの `code` は、仕様の `Outcome` と同じ名前です。

### 混雑

商品や管理者の行、削除と取り置きが取り合う利用者ごとのロックを 5 秒待っても取れなければ、`503 Busy` を返します。
時間をおいて送り直せます。

## 利用者

仕様: [`spec/users/users.qnt`](../spec/users/users.qnt)
テスト: [`tests/api/users.rs`](../tests/api/users.rs)、[`tests/api/bootstrap.rs`](../tests/api/bootstrap.rs)

### 最初の管理者

最初の管理者は API ではなく `task admin:create -- <id>` で作ります。
DB に直接つなぎ、トークンを表示します。

### `POST /users`

管理者だけが呼べます。
本文は `{"id": "<id>", "admin": false}` で、`admin` は省略でき、既定は `false` です。

成功すると `201` で `{"token": "<トークン>", "expires_at": <UNIX 時刻の秒>}` を返します。
トークンはこの応答でしか見られません。

- ID が空か NUL 文字を含む: `400 InvalidUserId`
- 同じ ID がある、または削除した利用者の ID: `409 UserExists`

### `POST /users/{id}/token`

トークンを再発行します。
本人か管理者が呼べ、古いトークンはその時点で使えなくなります。
トークンが切れた本人は自分では呼べないので、管理者が再発行します。
応答は `POST /users` と同じ形で、状態は `200` です。

- 利用者がいない: `404 UserNotFound`

### `DELETE /users/{id}`

管理者だけが呼べ、成功すると `204` を返します。
削除した利用者は認証できず、同じ ID では登録し直せません。
その人の取り置き中の取り置きは取り消し、販売可能数に戻します。
確定済みの取り置きは、在庫から引いてあるので残します。
削除の最中に届いていたその人の取り置きは、`401` で拒むか、書かれた後に取り消すかのどちらかになります。

- 自分自身: `400 CannotDeleteSelf`
- 最後の管理者: `409 LastAdmin`
- 利用者がいない: `404 UserNotFound`

仕様: [`spec/concurrency/admin_removal.qnt`](../spec/concurrency/admin_removal.qnt)、[`spec/concurrency/user_deletion.qnt`](../spec/concurrency/user_deletion.qnt)

## 在庫

仕様: [`spec/inventory/inventory.qnt`](../spec/inventory/inventory.qnt)
テスト: [`tests/api/products.rs`](../tests/api/products.rs)

### `POST /products/{product}/restock`

管理者だけが呼べます。
本文は `{"quantity": <数>}` で、成功すると `204` を返します。
入荷したことのない商品は、ここで作られます。

- 数量が 0: `400 InvalidQuantity`
- 在庫が `i64` の上限を超える: `409 StockLimitExceeded`
- 商品名が NUL 文字を含む: `400 InvalidProduct`

### `GET /products/{product}`

`{"stock": <在庫数>, "available": <販売可能数>}` を返します。
販売可能数は、在庫数から期限内の取り置きの数量を引いた数です。
入荷したことのない商品も、在庫 0 として返します。

## 取り置き

仕様: [`spec/inventory/inventory.qnt`](../spec/inventory/inventory.qnt)、[`spec/inventory/batch_reservation.qnt`](../spec/inventory/batch_reservation.qnt)
テスト: [`tests/api/reservations.rs`](../tests/api/reservations.rs)、[`tests/api/batch.rs`](../tests/api/batch.rs)、[`tests/api/expiry.rs`](../tests/api/expiry.rs)、[`tests/api/listing.rs`](../tests/api/listing.rs)

取り置きは、作った本人だけが照会・確定・取り消しできます。
ほかの人の取り置きには、取り置きがないときと同じ `404 NotFound` を返します。

取り置きは作ってから 900 秒で期限切れになり、販売可能数に戻ります。
期限切れの取り置きは、確定も取り消しもできません。

### `POST /reservations`

本文は `{"product": "<商品>", "quantity": <数>}` です。
成功すると `201` で `{"id": <取り置き ID>}` を返します。

- 数量が 0: `400 InvalidQuantity`
- 販売可能数が足りない、または入荷したことのない商品: `409 AvailableShortage`
- 商品名が NUL 文字を含む: `400 InvalidProduct`

### `POST /reservations/batch`

本文は `{"items": [{"product": "<商品>", "quantity": <数>}, ...]}` です。
全部成功するか、全部取り消すかのどちらかです。
成功すると `201` で `{"ids": [<取り置き ID>, ...]}` を、品目の順に返します。

- 品目が空、またはどれかの数量が 0: `400 InvalidQuantity`。在庫を見る前に拒むので、在庫不足より先に返る
- 品目が 100 を超える: `400 TooManyItems`
- どれかの販売可能数が足りない: `409 AvailableShortage`

### `GET /reservations/{id}`

`{"id": ..., "product": ..., "quantity": ..., "status": ...}` を返します。
`status` は `reserved`、`confirmed`、`cancelled`、`expired` のどれかです。
`expired` は、確定も取り消しもされないまま期限を過ぎた取り置きです。

### `POST /reservations/{id}/confirm` と `POST /reservations/{id}/cancel`

成功すると `204` を返します。
確かめる順は持ち主、状態、期限です。

- 取り置きがない、または本人のものでない: `404 NotFound`
- 確定済みか取り消し済み: `409 NotReserved`
- 期限切れ: `409 Expired`

### `GET /reservations`

自分の取り置きを ID の順に一覧し、`{"items": [...], "next": <ID か null>}` を返します。
`limit` は 1 から 100 で、既定は 50 です。
`next` が `null` でなければ、`?after=<next>` で続きを読みます。

- `limit` が範囲の外: `400 InvalidPageSize`

## 拒否の一覧

| 状態 | `code` | 起きる場面 |
|---|---|---|
| 400 | `InvalidQuantity` | 数量が 0、またはまとめての取り置きの品目が空 |
| 400 | `InvalidProduct` | 商品名が NUL 文字を含む |
| 400 | `TooManyItems` | まとめての取り置きの品目が 100 を超える |
| 400 | `InvalidPageSize` | 一覧の `limit` が 1 から 100 の外 |
| 400 | `InvalidUserId` | 利用者 ID が空か NUL 文字を含む |
| 400 | `CannotDeleteSelf` | 自分自身を削除しようとした |
| 401 | なし | トークンがない、または使えない |
| 403 | なし | 管理者だけの操作、または本人か管理者だけの操作 |
| 404 | `NotFound` | 取り置きがない、または本人のものでない |
| 404 | `UserNotFound` | 利用者がいない |
| 409 | `AvailableShortage` | 販売可能数が足りない |
| 409 | `StockLimitExceeded` | 入荷で在庫が上限を超える |
| 409 | `NotReserved` | 確定済みか取り消し済みの取り置きを操作した |
| 409 | `Expired` | 期限切れの取り置きを操作した |
| 409 | `UserExists` | 同じ ID の利用者がいる、またはいた |
| 409 | `LastAdmin` | 最後の管理者を削除しようとした |
| 503 | `Busy` | ロックを 5 秒待っても取れない |
