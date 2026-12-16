#!/usr/bin/env bash
# Downloads a NER model from Hugging Face and exports it for the anonymizer
# into models/ (not in git). build-web.sh then puts it into dist/.
#
#   scripts/export-model.sh [model-id[@commit]]
#
# The default is MASCHERA's model (semprerudi/maschera-ch-v71f, MIT, from
# github.com/semprerudi/maschera), pinned to the commit MASCHERA's
# packs/ch/modell.json names. It is mmBERT-base trained on Swiss documents in
# German, French, Italian and English, and finds 47 kinds of personal data:
# names, organizations, places, address parts, IDs, job titles, family roles,
# amounts and more (ner.rs maps them to the anonymizer's kinds). Any model
# with PER/ORG/LOC tags works too, for example Davlan/xlm-roberta-base-ner-hrl,
# the previous default. Check the license of any model before you use it. The Python environment (PyTorch for the
# export, onnxruntime for the quantization; about 1 GB) goes to
# ~/.local/share/document-anonymizer/model-venv, or to ANON_VENV.
set -euo pipefail
cd "$(dirname "$0")/.."
model="${1:-semprerudi/maschera-ch-v71f@8dc1d9f3b3bde185c17cd997775bf2d397347552}"
venv="${ANON_VENV:-$HOME/.local/share/document-anonymizer/model-venv}"

if [ ! -x "$venv/bin/python" ]; then
  python3 -m venv "$venv"
  "$venv/bin/pip" install --quiet --upgrade pip
  "$venv/bin/pip" install --quiet torch --index-url https://download.pytorch.org/whl/cpu
  "$venv/bin/pip" install --quiet transformers sentencepiece protobuf onnx onnxruntime
fi
"$venv/bin/python" -I scripts/export_model.py "$model" models
