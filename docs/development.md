# 開発の手順

このリポジトリで開発するときの、検査とテストの流れです。
道具の準備とサーバーの起動は [README](../README.md)、コードの構成は [architecture.md](architecture.md)、API の振る舞いは [api.md](api.md) にあります。

## 検査とテスト

```bash
task ci            # 整形・lint・Quint の検査・Rust のテストをまとめて実行
task quint         # Quint の仕様だけを検査
task test          # Rust のテストだけを実行
task quint:verify  # Quint の仕様を Apalache で網羅的に検査
```

MBT は内部で `quint` を呼びます。
`task quint:verify` は数分かかるので `task ci` には含めず、`main` への PR で CI がまとまりごとに並列に流します。

## SQL を変えたとき

SQL は sqlx の `query_file!` 系のマクロで読み込み、コンパイル時に DB のスキーマと照合します。
列名の誤りや型の食い違いはコンパイルエラーになります。

照合に使うクエリの型情報は `.sqlx/` にコミットしてあり、`DATABASE_URL` がなくてもビルドできます。
`Dockerfile` もビルド中は DB がないので、この型情報を使います。
SQL を変えたら `task sqlx:prepare` を実行し、`.sqlx/` の変更もコミットします。
`task ci` は、`.sqlx/` が今の SQL とスキーマに合っているかも確かめます。
