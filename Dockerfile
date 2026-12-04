FROM node:24-bookworm-slim AS frontend
ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0 CI=1
RUN corepack enable
WORKDIR /app
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
RUN --mount=type=cache,target=/root/.local/share/pnpm/store \
    pnpm install --frozen-lockfile
COPY .gitignore biome.json components.json index.html vite.config.ts tsconfig.json tsconfig.app.json tsconfig.node.json ./
COPY src/ src/
RUN pnpm check && pnpm build

FROM rust:1.97-bookworm AS toolchain
RUN apt-get update && apt-get install -y --no-install-recommends \
        libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev \
        librsvg2-dev libmpv-dev libegl-dev libepoxy-dev libpolkit-agent-1-dev \
        libavformat-dev libavcodec-dev libavutil-dev pkg-config \
        clang-16 lld-16 llvm-16 \
    && rm -rf /var/lib/apt/lists/* \
    && for tool in clang clang++ ld.lld llvm-ar; do \
        ln -s "/usr/bin/$tool-16" "/usr/local/bin/$tool"; \
    done \
    && rustup component add rustfmt clippy

# The list form of Checks in .clang-tidy needs clang-tidy 17 or later, which
# Debian ships from trixie. The build itself stays on bookworm and clang 16.
FROM debian:trixie-slim AS native-lint
RUN apt-get update && apt-get install -y --no-install-recommends \
        clang-format-19 clang-tidy-19 libwebkit2gtk-4.1-dev libmpv-dev libepoxy-dev libegl-dev libpolkit-agent-1-dev \
        libavformat-dev libavcodec-dev libavutil-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY .clang-format .clang-tidy ./
COPY src-tauri/native/ src-tauri/native/
RUN clang-format-19 --dry-run --Werror src-tauri/native/include/frostnova/player/*.hpp src-tauri/native/include/frostnova/media/*.hpp \
        src-tauri/native/player/*.cpp src-tauri/native/polkit/*.cpp src-tauri/native/media/*.cpp \
    && clang-tidy-19 --quiet --warnings-as-errors='*' src-tauri/native/player/*.cpp -- \
        -std=c++20 -Isrc-tauri/native/include \
        $(pkg-config --cflags-only-I webkit2gtk-4.1 mpv epoxy | sed 's/-I/-isystem /g') \
    && clang-tidy-19 --quiet --warnings-as-errors='*' src-tauri/native/polkit/*.cpp -- \
        -std=c++20 $(pkg-config --cflags-only-I polkit-agent-1 | sed 's/-I/-isystem /g') \
    && clang-tidy-19 --quiet --warnings-as-errors='*' src-tauri/native/media/*.cpp -- \
        -std=c++20 -Isrc-tauri/native/include $(pkg-config --cflags-only-I glib-2.0 libavformat libavcodec libavutil | sed 's/-I/-isystem /g') \
    && touch /native-lint.ok

FROM toolchain AS test
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY .cargo/ .cargo/
COPY assets/me.nexryai.frostnova.desktop assets/
COPY src-tauri/ src-tauri/
COPY --from=frontend /app/dist/ dist/
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo test --locked --workspace -j 4

FROM toolchain AS build
WORKDIR /app
COPY --from=native-lint /native-lint.ok /tmp/
COPY Cargo.toml Cargo.lock ./
COPY .cargo/ .cargo/
COPY assets/me.nexryai.frostnova.desktop assets/
COPY src-tauri/ src-tauri/
COPY --from=frontend /app/dist/ dist/
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo fmt --all --check \
    && cargo clippy --locked --workspace --all-targets --all-features -j 4 -- -D warnings \
    && cargo test --locked --workspace -j 4 \
    && cargo build --release --locked -p frostnova --features custom-protocol -j 4 \
    && install -Dm755 target/release/frostnova /out/frostnova

FROM scratch AS artifact
COPY --from=build /out/ /
