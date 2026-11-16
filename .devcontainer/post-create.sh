#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"

WASM_BINDGEN_VERSION="0.2.130"

install_system_dependencies() {
    local packages=(
        build-essential
        pkg-config
        libasound2-dev
        libudev-dev
        libx11-dev
        libxcursor-dev
        libxi-dev
        libxkbcommon-dev
        libxkbcommon-x11-0
        libxrandr-dev
        libwayland-dev
        binaryen
    )

    if [ "$(id -u)" = "0" ]; then
        apt-get update
        apt-get install -y --no-install-recommends "${packages[@]}"
    elif command -v sudo >/dev/null 2>&1 && sudo -n true 2>/dev/null; then
        sudo apt-get update
        sudo apt-get install -y --no-install-recommends "${packages[@]}"
    else
        printf 'warning: skipping native build dependencies; no root or passwordless sudo\n' >&2
    fi
}

install_system_dependencies

if ! command -v rustup >/dev/null 2>&1; then
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | sh -s -- -y --profile minimal --default-toolchain stable
fi

rustup toolchain install stable --profile minimal
rustup default stable
rustup component add clippy rustfmt
rustup target add wasm32-unknown-unknown

install_wasm_bindgen() {
    if command -v wasm-bindgen >/dev/null 2>&1; then
        local installed
        installed="$(wasm-bindgen --version | awk '{print $2}')"
        if [ "$installed" = "$WASM_BINDGEN_VERSION" ]; then
            return
        fi
    fi

    local triple
    case "$(uname -m)" in
        x86_64)
            triple="x86_64-unknown-linux-musl"
            ;;
        aarch64 | arm64)
            triple="aarch64-unknown-linux-gnu"
            ;;
        *)
            cargo install wasm-bindgen-cli --version "$WASM_BINDGEN_VERSION" --locked
            return
            ;;
    esac

    local archive="wasm-bindgen-${WASM_BINDGEN_VERSION}-${triple}.tar.gz"
    local url="https://github.com/wasm-bindgen/wasm-bindgen/releases/download/${WASM_BINDGEN_VERSION}/${archive}"
    local temp
    temp="$(mktemp -d)"

    if curl -sSfL "$url" -o "$temp/$archive"; then
        tar -xzf "$temp/$archive" -C "$temp"
        cp "$temp/wasm-bindgen-${WASM_BINDGEN_VERSION}-${triple}/wasm-bindgen" "$HOME/.cargo/bin/"
    else
        cargo install wasm-bindgen-cli --version "$WASM_BINDGEN_VERSION" --locked
    fi

    rm -rf "$temp"
}

install_wasm_bindgen

npm install -g @anthropic-ai/claude-code opencode-ai

printf '\nToolchain ready:\n'
rustc --version
cargo --version
wasm-bindgen --version
