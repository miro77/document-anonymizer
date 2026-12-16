#!/usr/bin/env bash
# Installs Tesseract.js (Apache-2.0) and its German, French, Italian and
# English language data into ocr/node_modules/ (not in git), at the versions
# and checksums in ocr/package-lock.json. build-web.sh then copies what the
# app needs to dist/ocr/. Without it the app reads no images.
#
#   scripts/fetch-ocr.sh
#
# --ignore-scripts: the packages are only files to serve; nothing of theirs
# runs here.
set -euo pipefail
cd "$(dirname "$0")/../ocr"
npm ci --ignore-scripts --no-audit --no-fund
