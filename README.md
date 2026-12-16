# quint-tutorial

[Quint](https://github.com/quint-co/quint) で書いた仕様と、Rust で書いた API サーバーを照合する実験です。
照合には [quint-connect](https://crates.io/crates/quint-connect) によるモデルベーステスト (MBT) を使います。
題材は、商品ごとの在庫を取り置く API です。

## 構成

| パス | 中身 |
|---|---|
| `spec/inventory.qnt` | 在庫取り置きの仕様 |
| `spec/inventory_test.qnt` | 不変条件、ランダム探索の手順、ストーリーごとのテスト。MBT もこのファイルを使う |
| `spec/concurrent_operations.qnt` | 入荷・取り置き・確定・取り消しが同時に走るモデル。ロックで更新の消失・売り越し・二重出荷を防げることを確かめる。実装の構成は `spec/concurrent_operations_inductive.qnt` で、何手進めても成り立つことを帰納法でも確かめる |
| `spec/lock_order.qnt` | 複数の商品をまとめて取り置くときに、商品のロックを取る順番のモデル。名前の順に取ればデッドロックしないことを確かめる |
| `spec/expiry_clock.qnt` | 期限の判定に使う時刻を、いつ読むかのモデル。ロックの後に読めば、期限切れで他の人に渡った在庫を二重に使わないことを確かめる |
| `spec/reader_clock.qnt` | 照会が期限の判定に使う時刻を、いつ読むかのモデル。スナップショットを決める最初の文で読めば、どの時点にもなかった状態を答えないことを確かめる |
| `spec/admin_removal.qnt` | 管理者どうしが互いを同時に消すモデル。管理者の行をロックしてから数えれば、管理者が 1 人は残ることを確かめる |
| `spec/batch_reservation.qnt` | まとめての取り置き。在庫の spec を使い、全部通るか全部取り消すか、数量の誤りを在庫不足より先に拒むことを決める。サービスの MBT もこのファイルの検査用モジュールを使う |
| `crates/domain/` | 在庫と利用者の規則。HTTP も SQL も知らない。`tests/mbt/` の MBT で spec と照合する |
| `crates/services/` | ユースケース。判断はドメインに任せ、保存先は `ports.rs` の trait で受け取る。在庫は、商品の行をロックして書く `commands` と、ロックを取らずにスナップショットで読む `queries` に分ける。`tests/` はメモリ上の保存先で DB なしに確かめ、`tests/services/mbt.rs` の MBT でまとめての取り置きを含む操作を spec と照合する |
| `crates/infrastructure/` | `ports.rs` の trait を PostgreSQL で実装する。sqlx はここだけで使い、SQL は `sql/` に 1 クエリ 1 ファイルで置く |
| `crates/http/` | axum による HTTP API。`routes/` にルーティングを話題ごとに置き、`error.rs` で状態コードと本文を決める |
| `src/` | 各層をつないで起動するサーバー。`lib.rs` の `app` が PostgreSQL の実装を選ぶ。`config.rs` は環境変数の設定で、`DATABASE_URL` は必須、`BIND_ADDR` は省略時 `0.0.0.0:3000` |
| `migrations/` | DB のテーブル定義 |
| `Dockerfile` | アプリのイメージ。ビルド中は DB がないので、`.sqlx/` の型情報で SQL のマクロを展開する |
| `tests/api/` | HTTP 越しの API テスト |
| `tests/mbt_postgres/` | サービスを PostgreSQL の保存先で動かし、まとめての取り置きを含む操作を spec と照合する MBT。SQL の条件と型の変換を見る。`DATABASE_URL` のサーバーに使い捨ての DB を作る |

各 spec の検査用モジュールは、同じ名前に `_test` を付けたファイルにあります。

層は Cargo の workspace のクレートに分けてあり、依存の向きは `http` → `services` → `domain` と、`infrastructure` → `services` → `domain` です。
各クレートは自分の `Cargo.toml` に書いた依存しか使えないので、`domain` や `services` から `sqlx` や `infrastructure` を使うとコンパイルが通りません。
PostgreSQL の実装をつなぐのは、サーバーの `src/lib.rs` の `app` だけです。
新しい API は、`domain` に規則、`services` にユースケースと必要な trait、`infrastructure` にその実装、`http/src/routes/` にエンドポイントを足して作ります。

## 必要なもの

- Rust。版は `rust-toolchain.toml` で固定していて、`rustup toolchain install` で入る
- [Quint](https://quint.sh/docs/getting-started) 0.35
- Java 17 以上。`task quint:verify` が使う Apalache が JVM で動く
- [Task](https://taskfile.dev/)
- Docker (Compose v2)。API サーバーと API テストが PostgreSQL を使う
- [sqlx-cli](https://crates.io/crates/sqlx-cli) 0.9。SQL を変えたときに使う。`cargo install sqlx-cli@0.9.1 --locked --no-default-features --features postgres,rustls` で入る

## 使い方

```bash
cp .env.sample .env  # DB の接続情報とポートを設定。POSTGRES_PASSWORD は必須
task db:up    # PostgreSQL を起動
task ci       # 整形チェック・lint・Quint の検査・Rust のテストをまとめて実行
task quint    # Quint の仕様だけを検査
task quint:verify  # Quint の仕様を Apalache で網羅的に検査。数分かかるので task ci には含めず、main への PR で CI が流す
task test     # Rust のテストを実行 (MBT は内部で quint を呼ぶ)
task run      # .env を読んで API サーバーを起動。待ち受け先は BIND_ADDR (既定 0.0.0.0:3000)、ログは RUST_LOG で絞れる
task sqlx:prepare  # SQL を変えたら実行し、.sqlx の変更もコミットする
task app:up   # アプリをコンテナでビルドし、PostgreSQL と一緒に localhost の APP_PORT (既定 3000) で起動する
task app:down # アプリと PostgreSQL のコンテナを止める
```

SQL は sqlx の `query_file!` 系のマクロで読み込み、コンパイル時に DB のスキーマと照合します。
列名の誤りや型の食い違いはコンパイルエラーになります。
照合に使うクエリの型情報は `.sqlx/` にコミットしてあり、`DATABASE_URL` がなくてもビルドできます。
`task ci` は、`.sqlx/` が今の SQL とスキーマに合っているかも確かめます。

## 利用者の登録

`/health` 以外の API は `Authorization: Bearer <トークン>` が必要です。
入荷は管理者だけができ、取り置きは作った本人だけが照会・確定・取り消しできます。
取り置きは作ってから 900 秒で期限切れになり、販売可能数に戻ります。期限切れの取り置きは確定も取り消しもできません。
最初の管理者だけは `task admin:create -- <id>` で作り、それ以降の利用者は管理者が `POST /users` で登録します。
`task admin:create` は API の認証を通さず、DB に直接つないで管理者を作ります。表示されたトークンを控えておきます。
トークンは平文では保存せず、SHA-256 だけを持ちます。
`POST /users` が返すトークンは、その応答でしか見られません。
トークンは発行から 90 日で切れます。`POST /users` と再発行の応答の `expires_at` が期限 (UNIX 時刻の秒) です。
トークンを失くしたり漏れたり期限が切れたりしたら、`POST /users/{id}/token` で再発行します。
本人か管理者が呼べ、古いトークンはその時点で使えなくなります。
管理者は `DELETE /users/{id}` で利用者を削除できます。自分自身は削除できません。
削除した利用者は認証できず、同じ ID では登録し直せません。
その人の取り置きは残り、期限が来れば販売可能数に戻ります。

```bash
# 最初の管理者を作り、表示されたトークンを使う。コンテナで動かしているなら
# docker compose --profile app run --rm app create-admin admin でも作れる
ADMIN=$(task admin:create -- admin | sed -n 's/^token: //p')

# alice を一般利用者として登録し、返ってきたトークンを使う。管理者にするなら "admin": true を足す
ALICE=$(curl -s -X POST localhost:3000/users -H "Authorization: Bearer $ADMIN" \
  -H 'Content-Type: application/json' -d '{"id": "alice"}' | jq -r .token)

curl -X POST localhost:3000/products/apple/restock -H "Authorization: Bearer $ADMIN" \
  -H 'Content-Type: application/json' -d '{"quantity": 3}'
curl -X POST localhost:3000/reservations -H "Authorization: Bearer $ALICE" \
  -H 'Content-Type: application/json' -d '{"product": "apple", "quantity": 1}'
curl localhost:3000/products/apple -H "Authorization: Bearer $ALICE"
# 複数の商品をまとめて取り置く。全部成功するか、全部取り消すかのどちらか
curl -X POST localhost:3000/reservations/batch -H "Authorization: Bearer $ALICE" \
  -H 'Content-Type: application/json' \
  -d '{"items": [{"product": "apple", "quantity": 1}, {"product": "banana", "quantity": 2}]}'
# 自分の取り置きを ID の順に一覧する。limit は 1 から 100 (既定 50)。
# 応答の next が null でなければ、?after=<next> で続きを読む
curl 'localhost:3000/reservations?limit=20' -H "Authorization: Bearer $ALICE"
```

`.env` で `POSTGRES_USER` や `POSTGRES_DB` を変えた場合は、`-U` と `-d` もそろえます。

## ライセンス

[MIT](LICENSE)
