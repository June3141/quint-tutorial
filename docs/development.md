# 開発の手順

このリポジトリで開発するときの、道具の準備と検査の流れです。
コードの構成は [architecture.md](architecture.md)、API の振る舞いは [api.md](api.md) にあります。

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

## 準備

`.env.sample` を `.env` に写し、DB の接続情報とポートを設定します。
`POSTGRES_PASSWORD` は必須です。

```bash
cp .env.sample .env
task db:up    # PostgreSQL を起動
```

## 検査とテスト

```bash
task ci            # 整形・lint・Quint の検査・Rust のテストをまとめて実行
task quint         # Quint の仕様だけを検査
task test          # Rust のテストだけを実行
task quint:verify  # Quint の仕様を Apalache で網羅的に検査
```

MBT は内部で `quint` を呼びます。
`task quint:verify` は数分かかるので `task ci` には含めず、`main` への PR で CI がまとまりごとに並列に流します。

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

## SQL を変えたとき

SQL は sqlx の `query_file!` 系のマクロで読み込み、コンパイル時に DB のスキーマと照合します。
列名の誤りや型の食い違いはコンパイルエラーになります。

照合に使うクエリの型情報は `.sqlx/` にコミットしてあり、`DATABASE_URL` がなくてもビルドできます。
`Dockerfile` もビルド中は DB がないので、この型情報を使います。
SQL を変えたら `task sqlx:prepare` を実行し、`.sqlx/` の変更もコミットします。
`task ci` は、`.sqlx/` が今の SQL とスキーマに合っているかも確かめます。
