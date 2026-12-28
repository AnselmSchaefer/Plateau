"""Give the t-shirt's hem two bones of its own, so it lies on the lap when he sits.

    python3 play/figure/lap.py IN.glb OUT.glb

Hung from the pelvis and the thighs as MPFB leaves it, the front of the hem folds into the belly as
the thighs come up, and the jeans stick out through it. `lap_l` and `lap_r` are hinges across the
belly just over the lap; what of the shirt's front is below them hangs from them alone, and
`play/src/figure.rs` turns each as far forward as the thigh under it holds the cloth
(`RigJoint::Lap`, which has the same numbers).
"""
import json
import struct
import sys

import numpy as np

# The hinge: how high, how far before him, and how far to each side (metres, he faces +z).
UP, AHEAD, ASIDE = 1.06, 0.147, 0.1
NAMES = ("lap_l", "lap_r")
TYPES = {5121: "u1", 5123: "<u2", 5125: "<u4", 5126: "<f4"}
WIDE = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}


def ease(t):
    t = np.clip(t, 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def quaternion(m):
    """`[x, y, z, w]` of a turn's matrix."""
    w = 0.5 * np.sqrt(max(0.0, 1.0 + np.trace(m)))
    assert w > 0.1, "the pelvis rests turned nearly round"
    return [float(v) for v in ((m[2, 1] - m[1, 2]) / (4 * w), (m[0, 2] - m[2, 0]) / (4 * w), (m[1, 0] - m[0, 1]) / (4 * w), w)]


src, dst = sys.argv[-2:]
data = open(src, "rb").read()
n = struct.unpack("<I", data[12:16])[0]
doc = json.loads(data[20 : 20 + n])
binary = bytearray(data[28 + n : 28 + n + struct.unpack("<I", data[20 + n : 24 + n])[0]])


def values(index):
    """An accessor's values, to be read and written in place."""
    a = doc["accessors"][index]
    view = doc["bufferViews"][a["bufferView"]]
    assert "byteStride" not in view
    at = view.get("byteOffset", 0) + a.get("byteOffset", 0)
    return np.frombuffer(binary, TYPES[a["componentType"]], a["count"] * WIDE[a["type"]], at).reshape(a["count"], -1)


skin = doc["skins"][0]
names = [doc["nodes"][k]["name"] for k in skin["joints"]]
assert not set(NAMES) & set(names), "it has its lap already"
binds = values(skin["inverseBindMatrices"]).copy()
pelvis = names.index("pelvis")
# As column vectors: from the figure's frame into the pelvis's.
into = binds[pelvis].reshape(4, 4).T
first = len(names)
for name, side in zip(NAMES, (1.0, -1.0)):
    at = np.array([side * ASIDE, UP, AHEAD, 1.0])
    doc["nodes"].append({"name": name, "translation": [float(v) for v in (into @ at)[:3]], "rotation": quaternion(into[:3, :3])})
    doc["nodes"][skin["joints"][pelvis]].setdefault("children", []).append(len(doc["nodes"]) - 1)
    skin["joints"].append(len(doc["nodes"]) - 1)
    bind = np.eye(4)
    bind[:3, 3] = -at[:3]
    binds = np.vstack([binds, bind.T.reshape(1, 16).astype("<f4")])

for mesh in doc["meshes"]:
    for part in mesh["primitives"]:
        if doc["materials"][part["material"]]["name"] != "shirt":
            continue
        a = part["attributes"]
        pos, joints, weights = values(a["POSITION"]), values(a["JOINTS_0"]), values(a["WEIGHTS_0"])
        whole = {"f": 1.0, "u": float(np.iinfo(weights.dtype).max) if weights.dtype.kind == "u" else 1.0}[weights.dtype.kind]
        x, y, z = pos.T
        # Below the hinge and before him; the one side's going over into the other's.
        hem = ease((UP + 0.015 - y) / 0.045) * ease((z + 0.01) / 0.07)
        left = ease((x + 0.04) / 0.08)
        many = np.zeros((len(pos), first + 2))
        for k in range(4):
            np.add.at(many, (np.arange(len(pos)), joints[:, k]), weights[:, k] / whole)
        many *= (1.0 - hem)[:, None]
        many[:, first] += hem * left
        many[:, first + 1] += hem * (1.0 - left)
        most = np.argsort(-many, axis=1, kind="stable")[:, :4]
        kept = np.take_along_axis(many, most, axis=1)
        kept /= kept.sum(axis=1, keepdims=True)
        joints[:] = np.where(kept > 0, most, 0)
        weights[:] = kept if weights.dtype.kind == "f" else np.round(kept * whole)
        print("HEM", int((hem > 0.5).sum()), "of", len(pos))

binary = bytes(binary) + b"\0" * (-len(binary) % 4)
doc["bufferViews"].append({"buffer": 0, "byteOffset": len(binary), "byteLength": binds.size * 4})
binary += binds.astype("<f4").tobytes()
doc["accessors"].append({"bufferView": len(doc["bufferViews"]) - 1, "componentType": 5126, "count": len(binds), "type": "MAT4"})
skin["inverseBindMatrices"] = len(doc["accessors"]) - 1
doc["buffers"][0]["byteLength"] = len(binary)
text = json.dumps(doc, separators=(",", ":")).encode()
text += b" " * (-len(text) % 4)
with open(dst, "wb") as f:
    f.write(struct.pack("<III", 0x46546C67, 2, 28 + len(text) + len(binary)))
    f.write(struct.pack("<II", len(text), 0x4E4F534A) + text)
    f.write(struct.pack("<II", len(binary), 0x004E4942) + binary)
