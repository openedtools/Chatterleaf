"""Makes the speaker turn model the app downloads (plan Phase Z).

NVIDIA Nemotron-3-Diarization, as exported to ONNX in altunenes/parakeet-rs, uses the Attention
step of opset 23, which ONNX Runtime 1.22 does not know. This writes each one out as the maths it
stands for, then stores the weights in 8 bits (reduced range, so older processors do not overflow).

    python convert-speaker-turns.py nemotron3_diar_v3.onnx full.onnx nemotron3-diarization-int8.onnx

Made with onnx 1.19.1 and onnxruntime 1.19.2 from the file with SHA-256
c32d6056f1ca52bdd50a74e1e7c66d91e5147bc29f19ffa4c39cbe5452397d15.
"""
import sys

import numpy as np
import onnx
from onnx import helper, numpy_helper
from onnxruntime.quantization import QuantType, quantize_dynamic

source, full, small = sys.argv[1:4]
model = onnx.load(source)
graph = model.graph
graph.initializer.append(numpy_helper.from_array(np.array(1 / np.sqrt(64), np.float32), "attn_scale"))
graph.initializer.append(numpy_helper.from_array(np.array(-1e9, np.float32), "attn_masked"))
nodes, count = [], 0
for node in graph.node:
    node.ClearField("metadata_props")
    if node.op_type != "Attention":
        nodes.append(node)
        continue
    q, k, v, mask = node.input
    p = f"attn{count}_"
    count += 1
    nodes += [
        helper.make_node("Transpose", [k], [p + "kt"], perm=[0, 1, 3, 2]),
        helper.make_node("Mul", [q, "attn_scale"], [p + "q"]),
        helper.make_node("MatMul", [p + "q", p + "kt"], [p + "s"]),
        helper.make_node("Where", [mask, p + "s", "attn_masked"], [p + "m"]),
        helper.make_node("Softmax", [p + "m"], [p + "w"], axis=-1),
        helper.make_node("MatMul", [p + "w", v], [node.output[0]]),
    ]
del graph.node[:]
graph.node.extend(nodes)
del graph.value_info[:]
for opset in model.opset_import:
    if opset.domain == "":
        opset.version = 22
for tensor in graph.initializer:
    tensor.ClearField("metadata_props")
graph.ClearField("metadata_props")
onnx.checker.check_model(model)
onnx.save(model, full)
print(count, "Attention steps rewritten")
quantize_dynamic(full, small, weight_type=QuantType.QInt8, per_channel=True, reduce_range=True, op_types_to_quantize=["MatMul"])
