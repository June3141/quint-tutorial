# syntax=docker/dockerfile:1
# ベースイメージは digest で固定する。版を上げたら docker buildx imagetools inspect <image> で digest を取り直す。
# rust の版は rust-toolchain.toml とそろえる
FROM rust:1.100.1-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578 AS build
WORKDIR /src
# rust-toolchain.toml は入れない。入れると clippy と rustfmt をビルドのたびに取りに行く
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY src src
COPY migrations migrations
COPY .sqlx .sqlx
# ビルド中に DB はないので、.sqlx のクエリの型情報でマクロを展開する
ENV SQLX_OFFLINE=true
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --bin stock-reservation-api \
    && cp target/release/stock-reservation-api /usr/local/bin/

FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
RUN useradd --system --no-create-home app
COPY --from=build /usr/local/bin/stock-reservation-api /usr/local/bin/
USER app
# コンテナの中のポートは 3000 に固定する。ホストに公開するポートは compose.yaml の APP_PORT で変える。
# ここを変えるときは compose.yaml の ports のコンテナ側もそろえる
ENV BIND_ADDR=0.0.0.0:3000
EXPOSE 3000
ENTRYPOINT ["stock-reservation-api"]
