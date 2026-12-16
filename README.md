# quint-tutorial

[Quint](https://github.com/quint-co/quint) で書いた仕様と、Rust で書いた API サーバーを照合する実験です。
照合には [quint-connect](https://crates.io/crates/quint-connect) によるモデルベーステスト (MBT) を使います。
題材は、商品ごとの在庫を取り置く API です。

- [必要なもの](#必要なもの)
- [準備](#準備)
- [サーバーの起動](#サーバーの起動)
- [使用例](#使用例)
- [ドキュメント](#ドキュメント)

## 必要なもの

- Rust。版は `rust-toolchain.toml` で固定していて、`rustup toolchain install` で入る
- [Quint](https://quint.sh/docs/getting-started) 0.35
- Java 17 以上。`task quint:verify` が使う Apalache が JVM で動く
- [Task](https://taskfile.dev/)
- Docker (Compose v2)。API サーバーと API テストが PostgreSQL を使う
- [jq](https://jqlang.org/)。使用例でトークンを取り出すのに使う
- [sqlx-cli](https://crates.io/crates/sqlx-cli) 0.9。SQL を変えたときに使う

sqlx-cli は次のコマンドで入ります。

```bash
cargo install sqlx-cli@0.9.1 --locked --no-default-features --features postgres,rustls
```

## 準備

`.env.sample` を `.env` に写し、DB の接続情報とポートを設定します。
`POSTGRES_PASSWORD` は必須です。

```bash
cp .env.sample .env
task db:up    # PostgreSQL を起動
```

## サーバーの起動

```bash
task run       # .env を読んで API サーバーを起動
task app:up    # アプリをコンテナでビルドし、PostgreSQL と一緒に起動
task app:down  # アプリと PostgreSQL のコンテナを止める
```

`task run` は `.env` の `DATABASE_URL` を必須とし、`BIND_ADDR` で待ち受けます。
`BIND_ADDR` の既定は `0.0.0.0:3000` で、ログは `RUST_LOG` で絞れます。
`task app:up` は DB の接続先を `.env` の `POSTGRES_*` から組み立て、localhost の `APP_PORT` で待ち受けます。
`APP_PORT` の既定は 3000 です。

最初の管理者は `task admin:create -- <id>` で作ります。
API の認証を通さず、`.env` の `DATABASE_URL` に直接つないで管理者を作り、トークンを表示します。

## 使用例

サーバーを起動した後の例です。
`/health` 以外の API は `Authorization: Bearer <トークン>` が必要です。

### 利用者を登録する

最初の管理者のトークンを控え、管理者が一般利用者を登録します。

```bash
ADMIN=$(task admin:create -- admin | sed -n 's/^token: //p')
ALICE=$(curl -s -X POST localhost:3000/users -H "Authorization: Bearer $ADMIN" \
  -H 'Content-Type: application/json' -d '{"id": "alice"}' | jq -r .token)
```

コンテナで動かしているなら、管理者は次のコマンドで作ります。

```bash
ADMIN=$(docker compose --profile app run --rm app create-admin admin | sed -n 's/^token: //p')
```

### 入荷して取り置く

```bash
curl -X POST localhost:3000/products/apple/restock -H "Authorization: Bearer $ADMIN" \
  -H 'Content-Type: application/json' -d '{"quantity": 3}'
curl -X POST localhost:3000/reservations -H "Authorization: Bearer $ALICE" \
  -H 'Content-Type: application/json' -d '{"product": "apple", "quantity": 1}'
```

### 在庫と取り置きを見る

```bash
curl localhost:3000/products/apple -H "Authorization: Bearer $ALICE"
curl localhost:3000/reservations -H "Authorization: Bearer $ALICE"
```

ほかのエンドポイントと拒否の一覧は [docs/api.md](docs/api.md) にあります。

## ドキュメント

| 文書 | 中身 |
|---|---|
| [docs/development.md](docs/development.md) | 検査とテストの流れ、SQL を変えたときの手順 |
| [docs/architecture.md](docs/architecture.md) | 仕様・クレート・テストの構成と、層の依存の向き |
| [docs/api.md](docs/api.md) | エンドポイントごとの振る舞いと拒否の一覧 |

## ライセンス

[MIT](LICENSE)
