FROM rust:1.97-bookworm AS toolchain
RUN apt-get update && apt-get install -y --no-install-recommends libgtk-4-dev musl-tools pkg-config \
    && rm -rf /var/lib/apt/lists/* \
    && rustup component add rustfmt clippy \
    && rustup target add "$(rustc -vV | sed -n 's/^host: //p' | sed 's/-gnu$/-musl/')"
FROM toolchain AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src/ src/
COPY assets/ assets/
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    musl_target="$(rustc -vV | sed -n 's/^host: //p' | sed 's/-gnu$/-musl/')" \
    && cargo fmt --check \
    && cargo clippy --locked --all-targets --all-features -j 2 -- -D warnings \
    && cargo build --release --locked -j 2 \
    && cargo build --release --locked --no-default-features --features decoder \
        --target "$musl_target" -j 2 \
    && install -Dm755 target/release/sway-finder /out/sway-finder \
    && install -Dm755 "target/$musl_target/release/sway-finder-decoder" /out/sway-finder-decoder

FROM scratch AS artifact
COPY --from=build /out/ /
