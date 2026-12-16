"""Exports a Hugging Face token-classification (NER) model for the
anonymizer: models/ner.onnx (int8), models/tokenizer.json, models/config.json.
Run through scripts/export-model.sh, which sets up the Python environment."""
import sys
import tempfile
from pathlib import Path

import numpy as np
import onnx
from onnx import helper, numpy_helper
import torch
from onnxruntime.quantization import QuantType, quantize_dynamic
from transformers import AutoModelForTokenClassification, AutoTokenizer

model_id, _, revision = sys.argv[1].partition("@")  # id or id@commit
revision = revision or None
out = Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)

tokenizer = AutoTokenizer.from_pretrained(model_id, revision=revision)  # the fast tokenizer has tokenizer.json
model = AutoModelForTokenClassification.from_pretrained(model_id, revision=revision).eval()
print("labels:", model.config.id2label)

# A fixed shape of one window of WINDOW tokens (anon-core/src/ner.rs): tract
# cannot infer the types in the shape computations of a dynamic-shape export.
WINDOW = 256
sample = tokenizer("Anna Müller wohnt in Berlin. Jean Dupont habite à Lyon.", return_tensors="pt",
                   padding="max_length", max_length=WINDOW)
with tempfile.TemporaryDirectory() as tmp:
    fp32 = Path(tmp) / "ner-fp32.onnx"
    torch.onnx.export(
        model,
        (sample["input_ids"], sample["attention_mask"]),
        str(fp32),
        input_names=["input_ids", "attention_mask"],
        output_names=["logits"],
        opset_version=17,
        dynamo=False,
    )
    # The embedding table, most of a multilingual model (250k tokens in
    # XLM-R), as int8: only the looked-up rows are converted back.
    gather = Path(tmp) / "ner-gather.onnx"
    quantize_dynamic(str(fp32), str(gather), weight_type=QuantType.QInt8, op_types_to_quantize=["Gather"])
    m = onnx.load(str(gather))

# The matrix weights as int8 too, with one scale per column, converted back by
# Cast and Mul on constants: tract folds them into fp32 weights when it loads
# the model, so the download is small and the model runs on fast fp32
# kernels. (Integer matrix products, MatMulInteger, run about 20 times slower
# in tract, and its per-axis DequantizeLinear gives wrong results.)
inits = {i.name: i for i in m.graph.initializer}
convert = []
for node in list(m.graph.node):
    w = inits.pop(node.input[1], None) if node.op_type == "MatMul" else None
    if w is None or len(w.dims) != 2:
        continue
    a = numpy_helper.to_array(w)
    scale = (np.abs(a).max(axis=0, keepdims=True) / 127).astype(np.float32)
    scale[scale == 0] = 1
    q = np.clip(np.round(a / scale), -127, 127).astype(np.int8)
    m.graph.initializer.remove(w)
    m.graph.initializer.extend([numpy_helper.from_array(q, w.name + "_int8"),
                                numpy_helper.from_array(scale, w.name + "_scale")])
    convert += [helper.make_node("Cast", [w.name + "_int8"], [w.name + "_f32"], to=onnx.TensorProto.FLOAT),
                helper.make_node("Mul", [w.name + "_f32", w.name + "_scale"], [w.name])]
# Nodes must be in topological order: the new ones only read initializers.
nodes = list(m.graph.node)
del m.graph.node[:]
m.graph.node.extend(convert + nodes)

# tract infers the shapes itself and trips over some of the exporter's hints.
del m.graph.value_info[:]
onnx.save(m, str(out / "ner.onnx"))

tokenizer.backend_tokenizer.no_padding()  # ner.rs pads the windows itself
tokenizer.backend_tokenizer.no_truncation()
tokenizer.backend_tokenizer.save(str(out / "tokenizer.json"))
model.config.to_json_file(str(out / "config.json"))
for f in sorted(out.iterdir()):
    print(f"{f.stat().st_size / 1e6:8.1f} MB  {f}")
