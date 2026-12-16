# quint-tutorial

[Quint](https://github.com/quint-co/quint) で書いた仕様と、Rust で書いた API サーバーを照合する実験です。
照合には [quint-connect](https://crates.io/crates/quint-connect) によるモデルベーステスト (MBT) を使います。
題材は、商品ごとの在庫を取り置く API です。

- [必要なもの](#必要なもの)
- [使い方](#使い方)
- [API の使い方](#api-の使い方)
- [構成](#構成)

## 必要なもの

- Rust。版は `rust-toolchain.toml` で固定していて、`rustup toolchain install` で入る
- [Quint](https://quint.sh/docs/getting-started) 0.35
- Java 17 以上。`task quint:verify` が使う Apalache が JVM で動く
- [Task](https://taskfile.dev/)
- Docker (Compose v2)。API サーバーと API テストが PostgreSQL を使う
- [sqlx-cli](https://crates.io/crates/sqlx-cli) 0.9。SQL を変えたときに使う

sqlx-cli は次のコマンドで入ります。

```bash
cargo install sqlx-cli@0.9.1 --locked --no-default-features --features postgres,rustls
```

## 使い方

### 準備

`.env.sample` を `.env` に写し、DB の接続情報とポートを設定します。
`POSTGRES_PASSWORD` は必須です。

```bash
cp .env.sample .env
task db:up    # PostgreSQL を起動
```

### 検査とテスト

```bash
task ci            # 整形・lint・Quint の検査・Rust のテストをまとめて実行
task quint         # Quint の仕様だけを検査
task test          # Rust のテストだけを実行
task quint:verify  # Quint の仕様を Apalache で網羅的に検査
```

MBT は内部で `quint` を呼びます。
`task quint:verify` は数分かかるので `task ci` には含めず、`main` への PR で CI がまとまりごとに並列に流します。

### サーバーの起動

```bash
task run       # .env を読んで API サーバーを起動
task app:up    # アプリをコンテナでビルドし、PostgreSQL と一緒に起動
task app:down  # アプリと PostgreSQL のコンテナを止める
```

`task run` は `.env` の `DATABASE_URL` を必須とし、`BIND_ADDR` で待ち受けます。
`BIND_ADDR` の既定は `0.0.0.0:3000` で、ログは `RUST_LOG` で絞れます。
`task app:up` は DB の接続先を `.env` の `POSTGRES_*` から組み立て、localhost の `APP_PORT` で待ち受けます。
`APP_PORT` の既定は 3000 です。

### SQL を変えたとき

SQL は sqlx の `query_file!` 系のマクロで読み込み、コンパイル時に DB のスキーマと照合します。
列名の誤りや型の食い違いはコンパイルエラーになります。

照合に使うクエリの型情報は `.sqlx/` にコミットしてあり、`DATABASE_URL` がなくてもビルドできます。
`Dockerfile` もビルド中は DB がないので、この型情報を使います。
SQL を変えたら `task sqlx:prepare` を実行し、`.sqlx/` の変更もコミットします。
`task ci` は、`.sqlx/` が今の SQL とスキーマに合っているかも確かめます。

## API の使い方

### 認証

`/health` 以外の API は `Authorization: Bearer <トークン>` が必要です。
トークンは平文では保存せず、SHA-256 だけを持ちます。
トークンは発行から 90 日で切れ、応答の `expires_at` が期限 (UNIX 時刻の秒) です。

### 利用者の管理

最初の管理者だけは `task admin:create -- <id>` で作ります。
これは API の認証を通さず、DB に直接つないで管理者を作るコマンドです。
表示されたトークンを控えておきます。

```bash
ADMIN=$(task admin:create -- admin | sed -n 's/^token: //p')
```

コンテナで動かしているなら、`docker compose --profile app run --rm app create-admin admin` でも作れます。

それ以降の利用者は、管理者が `POST /users` で登録します。
返ってきたトークンは、その応答でしか見られません。
管理者として登録するなら、本文に `"admin": true` を足します。

```bash
ALICE=$(curl -s -X POST localhost:3000/users -H "Authorization: Bearer $ADMIN" \
  -H 'Content-Type: application/json' -d '{"id": "alice"}' | jq -r .token)
```

トークンを失くしたり、漏れたり、期限が切れたりしたら、`POST /users/{id}/token` で再発行します。
本人か管理者が呼べ、古いトークンはその時点で使えなくなります。

管理者は `DELETE /users/{id}` で利用者を削除できます。
自分自身と、最後の管理者は削除できません。
削除した利用者は認証できず、同じ ID では登録し直せません。
その人の取り置きは残り、期限が来れば販売可能数に戻ります。

### 在庫と取り置き

ここからの例は、上で作った `$ADMIN` と `$ALICE` のトークンを使います。

入荷は管理者だけができます。

```bash
curl -X POST localhost:3000/products/apple/restock -H "Authorization: Bearer $ADMIN" \
  -H 'Content-Type: application/json' -d '{"quantity": 3}'
curl -X POST localhost:3000/products/banana/restock -H "Authorization: Bearer $ADMIN" \
  -H 'Content-Type: application/json' -d '{"quantity": 3}'
```

在庫数と販売可能数は、管理者でなくても照会できます。

```bash
curl localhost:3000/products/apple -H "Authorization: Bearer $ALICE"
```

取り置きは、作った本人だけが照会・確定・取り消しできます。
取り置きは作ってから 900 秒で期限切れになり、販売可能数に戻ります。
期限切れの取り置きは、確定も取り消しもできません。

```bash
curl -X POST localhost:3000/reservations -H "Authorization: Bearer $ALICE" \
  -H 'Content-Type: application/json' -d '{"product": "apple", "quantity": 1}'
```

複数の商品をまとめて取り置けます。
全部成功するか、全部取り消すかのどちらかです。

```bash
curl -X POST localhost:3000/reservations/batch -H "Authorization: Bearer $ALICE" \
  -H 'Content-Type: application/json' \
  -d '{"items": [{"product": "apple", "quantity": 1}, {"product": "banana", "quantity": 2}]}'
```

自分の取り置きは、ID の順に一覧できます。
`limit` は 1 から 100 で、既定は 50 です。
応答の `next` が `null` でなければ、`?after=<next>` で続きを読みます。

```bash
curl 'localhost:3000/reservations?limit=20' -H "Authorization: Bearer $ALICE"
```

## 構成

### 仕様

`spec/` に Quint の仕様を置きます。

| ファイル | 確かめること |
|---|---|
| `inventory.qnt` | 在庫取り置きの仕様そのもの |
| `concurrent_operations.qnt` | 入荷・取り置き・確定・取り消しが同時に走っても、ロックで更新の消失・売り越し・二重出荷を防げる |
| `lock_order.qnt` | まとめて取り置くとき、商品のロックを名前の順に取ればデッドロックしない |
| `expiry_clock.qnt` | 期限の判定に使う時刻をロックの後に読めば、期限切れで他の人に渡った在庫を二重に使わない |
| `reader_clock.qnt` | 照会が時刻をスナップショットを決める最初の文で読めば、どの時点にもなかった状態を答えない |
| `admin_removal.qnt` | 管理者の行をロックしてから数えれば、管理者どうしが互いを同時に消しても 1 人は残る |
| `batch_reservation.qnt` | まとめての取り置きは全部通るか全部取り消し、数量の誤りを在庫不足より先に拒む |

各 spec の不変条件やテストは、同じ名前に `_test` を付けたファイルにあります。
`inventory_test.qnt` と `batch_reservation_test.qnt` は MBT も使います。

`_inductive` を付けたファイルは、不変条件が何手進めても成り立つことを Apalache の帰納法で確かめます。
在庫 (まとめての取り置きを含む) と、並行性のモデルの実装の構成が対象です。

### Rust のクレート

| パス | 中身 |
|---|---|
| `crates/domain/` | 在庫と利用者の規則。HTTP も SQL も知らない |
| `crates/services/` | ユースケース。判断はドメインに任せ、保存先は `ports.rs` の trait で受け取る |
| `crates/infrastructure/` | `ports.rs` の trait の PostgreSQL による実装。SQL は `sql/` に 1 クエリ 1 ファイルで置く |
| `crates/http/` | axum による HTTP API。`routes/` に話題ごとのルーティング、`error.rs` に状態コードと本文 |
| `src/` | 各層をつないで起動するサーバー |
| `migrations/` | DB のテーブル定義 |

層は Cargo の workspace のクレートに分けてあります。
依存の向きは `http` → `services` → `domain` と、`infrastructure` → `services` → `domain` です。
各クレートは自分の `Cargo.toml` に書いた依存しか使えないので、`domain` や `services` から `sqlx` や `infrastructure` を使うとコンパイルが通りません。
PostgreSQL の実装をつなぐのは、サーバーの `src/lib.rs` の `app` だけです。

サービスの在庫は、書く側と読む側に分けています。
`commands` は商品の行をロックして書き、`queries` はロックを取らずにスナップショットで読みます。

新しい API は次の順に足して作ります。

1. `domain` に規則
2. `services` にユースケースと必要な trait
3. `infrastructure` にその実装
4. `http/src/routes/` にエンドポイント

### テスト

| パス | 確かめること |
|---|---|
| `crates/domain/tests/mbt/` | ドメインを spec と照合する MBT |
| `crates/services/tests/` | サービスを、メモリ上の保存先で DB なしに確かめる。`services/mbt.rs` はまとめての取り置きを含む操作を spec と照合する MBT |
| `tests/api/` | HTTP 越しの API テスト |
| `tests/mbt_postgres/` | サービスを PostgreSQL の保存先で spec と照合する MBT。SQL の条件と型の変換を見る |

`tests/mbt_postgres/` は `DATABASE_URL` のサーバーに使い捨ての DB を作り、終わったら消します。

## ライセンス

[MIT](LICENSE)
