#!/usr/bin/env bash
# Builds the PWA into dist/: the wasm module, the web files, and the model
# from models/ if scripts/export-model.sh has made one.
#
#   ./build-web.sh            then   ./serve-web.py   and open http://localhost:8080
#
# Needs wasm-bindgen-cli in the version of the wasm-bindgen crate in
# Cargo.lock: the one on the PATH, the one in ~/.local/share (see the error
# below), or the one WASM_BINDGEN points at.
set -euo pipefail
cd "$(dirname "$0")"
PATH="$HOME/.cargo/bin:$PATH"

ver="$(sed -n '/^name = "wasm-bindgen"$/{n;s/^version = "\(.*\)"$/\1/p}' Cargo.lock)"
local_bindgen="$HOME/.local/share/wasm-bindgen-$ver/bin/wasm-bindgen"
if [ -z "${WASM_BINDGEN:-}" ]; then
  if [ "$(wasm-bindgen --version 2>/dev/null)" = "wasm-bindgen $ver" ]; then
    WASM_BINDGEN=wasm-bindgen
  else
    WASM_BINDGEN="$local_bindgen"
  fi
fi
if ! "$WASM_BINDGEN" --version >/dev/null 2>&1; then
  echo "error: wasm-bindgen $ver not found. Install it with" >&2
  echo "  cargo install wasm-bindgen-cli --version $ver --locked --root ~/.local/share/wasm-bindgen-$ver" >&2
  exit 1
fi

cargo build -p anon-web --release
rm -rf dist
mkdir -p dist
cp -r web/. dist/
cp LICENSE THIRD_PARTY_NOTICES.md dist/
"$WASM_BINDGEN" --target web --no-typescript --out-dir dist/pkg \
  target/wasm32-unknown-unknown/release/anon_web.wasm

# OCR for images, if scripts/fetch-ocr.sh has installed it: Tesseract.js, its
# LSTM-only cores (with relaxed SIMD, SIMD, and neither; it picks one at run
# time) and the integer "best" language data.
ocr=ocr/node_modules
if [ -f "$ocr/tesseract.js/dist/worker.min.js" ]; then
  mkdir -p dist/ocr/core dist/ocr/lang
  cp "$ocr/tesseract.js/dist/tesseract.esm.min.js" "$ocr/tesseract.js/dist/worker.min.js" dist/ocr/
  cp "$ocr/tesseract.js/LICENSE.md" dist/ocr/LICENSE-tesseract.js.md
  for v in "" -simd -relaxedsimd; do cp "$ocr/tesseract.js-core/tesseract-core$v-lstm.wasm.js" dist/ocr/core/; done
  for l in deu fra ita eng; do cp "$ocr/@tesseract.js-data/$l/4.0.0_best_int/$l.traineddata.gz" dist/ocr/lang/; done
else
  echo "note: no OCR in ocr/node_modules, the app will not read images (see scripts/fetch-ocr.sh)"
fi

# PDF files, from the same install: pdf.js and its worker (the legacy build:
# the other one needs the newest browsers), the CMaps and the 14
# standard fonts some PDFs use without embedding them, the decoders for JPEG
# 2000 and JBIG2 scans and for colour profiles (WebAssembly), and the CMYK
# profile.
pdfjs=ocr/node_modules/pdfjs-dist
if [ -f "$pdfjs/legacy/build/pdf.worker.min.mjs" ]; then
  mkdir -p dist/pdf/wasm
  cp "$pdfjs/legacy/build/pdf.min.mjs" "$pdfjs/legacy/build/pdf.worker.min.mjs" dist/pdf/
  cp "$pdfjs/LICENSE" dist/pdf/LICENSE-pdf.js
  cp -r "$pdfjs/cmaps" "$pdfjs/standard_fonts" "$pdfjs/iccs" dist/pdf/
  cp "$pdfjs"/wasm/{openjpeg.wasm,jbig2.wasm,qcms_bg.wasm,LICENSE_*} dist/pdf/wasm/
  rm dist/pdf/wasm/LICENSE_*QUICKJS
else
  echo "note: no pdf.js in ocr/node_modules, the app will not read PDF files (see scripts/fetch-ocr.sh)"
fi

model_files=(models/config.json models/tokenizer.json models/ner.onnx)
if ls "${model_files[@]}" >/dev/null 2>&1; then
  mkdir -p dist/models
  for f in "${model_files[@]}"; do ln "$f" "dist/$f" 2>/dev/null || cp "$f" "dist/$f"; done
  model_version="$(cat "${model_files[@]}" | sha256sum | cut -c1-12)"
else
  model_version=none
  echo "note: no model in models/, the app will use rules only (see scripts/export-model.sh)"
fi

# Stamp the service worker with the file list and a version from the content,
# and the worker with the model version.
python3 - "$model_version" <<'PY'
import hashlib, json, sys
from pathlib import Path
dist = Path("dist")
worker = dist / "worker.js"
worker.write_text(worker.read_text().replace("__MODEL_VERSION__", sys.argv[1]))
files = sorted(p for p in dist.rglob("*") if p.is_file()
               and p.parts[1] != "models" and p.name != "sw.js")
digest = hashlib.sha256(b"".join(p.read_bytes() for p in files)).hexdigest()[:12]
urls = ["./"] + [p.relative_to(dist).as_posix() for p in files]
sw = dist / "sw.js"
sw.write_text(sw.read_text().replace("__VERSION__", digest).replace("__FILES__", json.dumps(urls, indent=2)))
print(f"dist/: app {digest}, model {sys.argv[1]}, {len(urls)} files cached for offline use")
PY
