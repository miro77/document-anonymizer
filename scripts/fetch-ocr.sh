#!/usr/bin/env bash
# Installs Tesseract.js (Apache-2.0) and its German, French, Italian and
# English language data, and pdf.js (Apache-2.0), into ocr/node_modules/ (not
# in git), at the versions and checksums in ocr/package-lock.json.
# build-web.sh then copies what the app needs to dist/ocr/ and dist/pdf/.
# Without it the app reads no images and no PDF files.
#
#   scripts/fetch-ocr.sh
#
# --ignore-scripts: the packages are only files to serve; nothing of theirs
# runs here. --omit=optional: pdf.js' canvas for Node is not needed.
set -euo pipefail
cd "$(dirname "$0")/../ocr"
npm ci --omit=optional --ignore-scripts --no-audit --no-fund
