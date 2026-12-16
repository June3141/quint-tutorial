# quint-tutorial

[Quint](https://github.com/quint-co/quint) で書いた仕様と、Rust で書いた API サーバーを照合する実験です。
照合には [quint-connect](https://crates.io/crates/quint-connect) によるモデルベーステスト (MBT) を使います。
題材は、商品ごとの在庫を取り置く API です。

## 動かしてみる

[Docker](https://docs.docker.com/get-docker/) (Compose v2)、[Task](https://taskfile.dev/)、[jq](https://jqlang.org/) があれば、コンテナで動かせます。

```bash
cp .env.sample .env
task app:up

# 最初の管理者を作り、表示されたトークンを使う
ADMIN=$(docker compose --profile app run --rm app create-admin admin | sed -n 's/^token: //p')

# 一般利用者 alice を登録する
ALICE=$(curl -s -X POST localhost:3000/users -H "Authorization: Bearer $ADMIN" \
  -H 'Content-Type: application/json' -d '{"id": "alice"}' | jq -r .token)

# 入荷して、取り置いて、在庫と取り置きを見る
curl -X POST localhost:3000/products/apple/restock -H "Authorization: Bearer $ADMIN" \
  -H 'Content-Type: application/json' -d '{"quantity": 3}'
curl -X POST localhost:3000/reservations -H "Authorization: Bearer $ALICE" \
  -H 'Content-Type: application/json' -d '{"product": "apple", "quantity": 1}'
curl localhost:3000/products/apple -H "Authorization: Bearer $ALICE"
curl localhost:3000/reservations -H "Authorization: Bearer $ALICE"

task app:down
```

## ドキュメント

| 文書 | 中身 |
|---|---|
| [docs/development.md](docs/development.md) | 開発に必要な道具と、検査・テスト・起動の手順 |
| [docs/architecture.md](docs/architecture.md) | 仕様・クレート・テストの構成と、層の依存の向き |
| [docs/api.md](docs/api.md) | エンドポイントごとの振る舞いと拒否の一覧 |

## ライセンス

[MIT](LICENSE)
