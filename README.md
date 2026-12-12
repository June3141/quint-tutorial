# quint-tutorial

[Quint](https://github.com/quint-co/quint) で書いた仕様と、Rust で書いた API サーバーを照合する実験です。
照合には [quint-connect](https://crates.io/crates/quint-connect) によるモデルベーステスト (MBT) を使います。
題材は、1 種類の商品を対象にした在庫取り置き API です。

## 構成

| パス | 中身 |
|---|---|
| `spec/inventory.qnt` | 仕様、不変条件、ストーリーごとのテスト |
| `spec/concurrency.qnt` | 2 人が最後の 1 個を同時に取り置くモデル。ロックで売り越しを防げることを確かめる |
| `src/domain/` | 在庫取り置きのドメインロジック |
| `src/http.rs` | axum による HTTP API |
| `src/db.rs` | PostgreSQL への読み書き |
| `migrations/` | DB のテーブル定義 |
| `tests/mbt/` | 仕様から生成した操作列で実装を検査する MBT |
| `tests/api/` | HTTP 越しの API テスト |

## 必要なもの

- Rust。版は `rust-toolchain.toml` で固定していて、`rustup toolchain install` で入る
- [Quint](https://quint.sh/docs/getting-started) 0.35
- [Task](https://taskfile.dev/)
- Docker (Compose v2)。API サーバーと API テストが PostgreSQL を使う

## 使い方

```bash
cp .env.sample .env  # DB の接続情報を設定。POSTGRES_PASSWORD は必須
task db:up    # PostgreSQL を起動
task ci       # 整形チェック・lint・Quint の検査・Rust のテストをまとめて実行
task quint    # Quint の仕様だけを検査
task test     # Rust のテストを実行 (MBT は内部で quint を呼ぶ)
cargo run     # localhost:3000 で API サーバーを起動 (.env は読まないので DATABASE_URL を export しておく)
```

## ライセンス

[MIT](LICENSE)
