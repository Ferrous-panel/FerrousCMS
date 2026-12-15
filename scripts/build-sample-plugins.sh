#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SAMPLES_DIR="${ROOT_DIR}/plugins/samples"
BUNDLED_DIR="${ROOT_DIR}/plugins/bundled"

cargo build \
  --manifest-path "${SAMPLES_DIR}/Cargo.toml" \
  --target wasm32-unknown-unknown \
  --release

WASM_OUT="${SAMPLES_DIR}/target/wasm32-unknown-unknown/release"

copy_plugin() {
  local slug="$1"
  local wasm_name="$2"
  mkdir -p "${BUNDLED_DIR}/${slug}"
  cp "${SAMPLES_DIR}/${slug}/plugin.toml" "${BUNDLED_DIR}/${slug}/plugin.toml"
  cp "${WASM_OUT}/${wasm_name}" "${BUNDLED_DIR}/${slug}/${wasm_name}"
  ls -lh "${BUNDLED_DIR}/${slug}/${wasm_name}"
}

copy_plugin "ferrous-seo" "ferrous_seo.wasm"
copy_plugin "ferrous-contact-autoresponder" "ferrous_contact_autoresponder.wasm"
copy_plugin "ferrous-dev-payment" "ferrous_dev_payment.wasm"

echo "Built and bundled 3 sample WASM plugins into ${BUNDLED_DIR}"
