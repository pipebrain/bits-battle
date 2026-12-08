#!/usr/bin/env bash
set -euo pipefail
if [ -d "$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin" ]; then
  export PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$HOME/.cargo/bin:$PATH"
elif [ -d "$HOME/.cargo/bin" ]; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi
cd "$(dirname "$0")"
wasm-pack build --target web --out-dir web/pkg --release
rm -f web/pkg/.gitignore
