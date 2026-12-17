# 構成

仕様、Rust のクレート、テストがどこにあり、何を確かめるかの案内です。

## 仕様

`spec/` に Quint の仕様を置きます。
規則そのものの spec と、実装の構成で規則が壊れないことを示す並行性のモデルを、ディレクトリで分けます。

### 規則

| ファイル | 確かめること |
|---|---|
| `inventory/inventory.qnt` | 在庫取り置きの仕様そのもの |
| `inventory/batch_reservation.qnt` | まとめての取り置きは全部通るか全部取り消し、数量の誤りを在庫不足より先に拒む |
| `users/users.qnt` | トークンで操作する人を決め、古いトークン・期限切れのトークン・削除した利用者では認証できない。ID は削除しても再登録できない |

### 並行性のモデル

`concurrency/` に置きます。
どれも、実装の構成を変えた版と並べ、その構成でなければ壊れることも示します。

| ファイル | 確かめること |
|---|---|
| `concurrent_operations.qnt` | 入荷・取り置き・確定・取り消しが同時に走っても、ロックで更新の消失・売り越し・二重出荷を防げる |
| `lock_order.qnt` | まとめて取り置くとき、商品のロックを名前の順に取ればデッドロックしない |
| `expiry_clock.qnt` | 期限の判定に使う時刻をロックの後に読めば、期限切れで他の人に渡った在庫を二重に使わない |
| `reader_clock.qnt` | 照会が時刻をスナップショットを決める最初の文で読めば、どの時点にもなかった状態を答えない |
| `admin_removal.qnt` | 管理者の行をロックしてから数えれば、管理者どうしが互いを同時に消しても 1 人は残る |
| `user_deletion.qnt` | 利用者を削除すると取り置き中の取り置きを取り消し、確定済みは残す。取り置きを書くときに利用者をロックして削除済みかを確かめ直せば、削除の最中の取り置きも残らない |

### テストと帰納法

各 spec の不変条件やテストは、同じディレクトリの、同じ名前に `_test` を付けたファイルにあります。
`inventory/inventory_test.qnt`、`inventory/batch_reservation_test.qnt`、`users/users_test.qnt` は MBT も使います。

`_inductive` を付けたファイルは、不変条件が何手進めても成り立つことを Apalache の帰納法で確かめます。
在庫 (まとめての取り置きを含む)、並行性のモデルの実装の構成、利用者が対象です。

## Rust のクレート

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

## テスト

| パス | 確かめること |
|---|---|
| `crates/domain/tests/mbt/` | ドメインを spec と照合する MBT |
| `crates/services/tests/` | サービスを、メモリ上の保存先で DB なしに確かめる。`services/mbt.rs` はまとめての取り置きを含む操作を spec と照合する MBT |
| `tests/api/` | HTTP 越しの API テスト |
| `tests/mbt_postgres/` | 在庫と利用者の操作を PostgreSQL の保存先で spec と照合する MBT。SQL の条件、型の変換、トークンの照合と期限を見る。`http.rs` は同じ照合を HTTP 越しに行い、状態コードと `code` の対応、Bearer、本文と応答の形を見る |

`tests/mbt_postgres/` は `DATABASE_URL` のサーバーに使い捨ての DB を作り、終わったら消します。
