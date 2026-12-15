#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."

if [[ "${RENDER_SERVICE_NAME:-}" != legura-dinamik-preview ]]; then
  echo "This script is only for the dedicated Dinamik Plus preview service." >&2
  exit 1
fi

: "${AX_SECRET_SESSION_KEY:?Set a unique Render preview session key}"
: "${AX_SECRET_SETUP_TOKEN:?Set a unique Render preview setup token}"
export AX_SECRET_DB_URL=sqlite://data/render-preview.db
export AX_SECRET_DB_DIALECT=sqlite
export AX_SECRET_SESSION_COOKIE_SECURE=true
export CARGO_TARGET_DIR="$PWD/target"
mkdir -p data

case "${1:-}" in
  build)
    cargo install cargo-axonyx --version '=0.8.18' --locked --root "$PWD/.render-tools"
    .render-tools/bin/cargo-axonyx db migrate
    cargo run --locked --bin legura-editor-assets -- install "$PWD"
    .render-tools/bin/cargo-axonyx check
    .render-tools/bin/cargo-axonyx build --clean --compiled
    cargo build --release --locked --bin legura-preview-seed
    ;;
  start)
    .render-tools/bin/cargo-axonyx db migrate
    target/release/legura-preview-seed
    exec .render-tools/bin/cargo-axonyx run start --compiled --host 0.0.0.0 --port "${PORT:?Render must supply PORT}"
    ;;
  *)
    echo "Usage: $0 build|start" >&2
    exit 2
    ;;
esac
