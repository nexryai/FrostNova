FROM rust:1.97-bookworm AS toolchain
RUN apt-get update && apt-get install -y --no-install-recommends libgtk-4-dev pkg-config \
    && rm -rf /var/lib/apt/lists/* \
    && rustup component add rustfmt clippy
FROM toolchain AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src/ src/
COPY assets/ assets/
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings \
    && cargo build --release --locked -j 2 \
    && install -Dm755 target/release/sway-finder /out/sway-finder

FROM scratch AS artifact
COPY --from=build /out/sway-finder /sway-finder
