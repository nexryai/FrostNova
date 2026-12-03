FROM node:24-bookworm-slim AS frontend
ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0 CI=1
RUN corepack enable
WORKDIR /app
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
RUN --mount=type=cache,target=/root/.local/share/pnpm/store \
    pnpm install --frozen-lockfile
COPY index.html vite.config.ts tsconfig.json tsconfig.app.json tsconfig.node.json \
    eslint.config.js .prettierrc .prettierignore components.json ./
COPY src/ src/
RUN pnpm format:check && pnpm lint && pnpm build

FROM rust:1.97-bookworm AS toolchain
RUN apt-get update && apt-get install -y --no-install-recommends \
        libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev \
        librsvg2-dev musl-tools pkg-config \
    && rm -rf /var/lib/apt/lists/* \
    && rustup component add rustfmt clippy \
    && rustup target add "$(rustc -vV | sed -n 's/^host: //p' | sed 's/-gnu$/-musl/')"

FROM toolchain AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
COPY src-tauri/ src-tauri/
COPY --from=frontend /app/dist/ dist/
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    musl_target="$(rustc -vV | sed -n 's/^host: //p' | sed 's/-gnu$/-musl/')" \
    && cargo fmt --all --check \
    && cargo clippy --locked --workspace --all-targets --all-features -j 4 -- -D warnings \
    && cargo test --locked --workspace -j 4 \
    && cargo build --release --locked -p frostnova --features custom-protocol -j 4 \
    && cargo build --release --locked -p frostnova-decoder --target "$musl_target" -j 4 \
    && install -Dm755 target/release/frostnova /out/frostnova \
    && install -Dm755 "target/$musl_target/release/frostnova-decoder" /out/frostnova-decoder

FROM scratch AS artifact
COPY --from=build /out/ /
