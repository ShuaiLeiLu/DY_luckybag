FROM rust:1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY backend/rust-api ./backend/rust-api
COPY backend/rust-desktop ./backend/rust-desktop
ARG CARGO_NET_OFFLINE=false
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --bin zhisuan-api \
    && install -Dm755 target/release/zhisuan-api /out/zhisuan-api \
    && ldd /out/zhisuan-api | awk '/=> \// { print $3 } $1 ~ /^\// { print $1 }' \
        | xargs cp --parents --target-directory=/out

FROM scratch
USER 10001:10001
COPY --from=build /out/ /
EXPOSE 8788
ENTRYPOINT ["/zhisuan-api"]
