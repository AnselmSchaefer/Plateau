"""Give the t-shirt shapes for sitting, so its hem gathers at the waist in folds.

    python3 play/figure/hem.py IN.glb OUT.glb

As MPFB leaves it, the hem goes partly with the thighs: as they come up it folds into the belly, and
the jeans stick out through it. Here it goes with the pelvis alone, and for each of `KEYS` (how far a
thigh is turned forward, radians) and each side there is a shape (a morph target): what of the shirt
hangs lower than the thigh lets it is pushed up over it and lies in folds round the waist, and none
of it is inside the jeans. `play/src/figure.rs` shows of these shapes what is right for how each
thigh is turned (`hem`, which has the same `KEYS`).
"""
import json
import struct
import sys

import numpy as np

KEYS = (-0.6, 0.4, 0.8, 1.2, 1.6, 2.0, 2.4)
# The middle of the trunk (he faces +z), and where the shirt starts to gather over the lap.
AXIS = 0.03
TOP = 1.21
# No higher than this does it end between the thighs: the jeans' waist is not much over it.
WAIST = 0.968
# How far cloth is kept off the jeans, how much cloth goes into a fold, and how far folds stand out.
OFF = 0.006
FOLD = 0.074
PROUD = 0.017
TYPES = {5121: "u1", 5123: "<u2", 5125: "<u4", 5126: "<f4"}
WIDE = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}


def ease(t):
    t = np.clip(t, 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def unit(v):
    return v / np.maximum(np.linalg.norm(v, axis=-1, keepdims=True), 1e-12)


class Glb:
    def __init__(self, path):
        data = open(path, "rb").read()
        n = struct.unpack("<I", data[12:16])[0]
        self.doc = json.loads(data[20 : 20 + n])
        self.binary = bytearray(data[28 + n : 28 + n + struct.unpack("<I", data[20 + n : 24 + n])[0]])
        skin = self.doc["skins"][0]
        self.bones = [self.doc["nodes"][k]["name"] for k in skin["joints"]]
        binds = self.values(skin["inverseBindMatrices"]).reshape(-1, 4, 4).transpose(0, 2, 1)
        self.at = {name: np.linalg.inv(b)[:3, 3] for name, b in zip(self.bones, binds)}

    def values(self, index):
        a = self.doc["accessors"][index]
        view = self.doc["bufferViews"][a["bufferView"]]
        assert "byteStride" not in view
        at = view.get("byteOffset", 0) + a.get("byteOffset", 0)
        return np.frombuffer(self.binary, TYPES[a["componentType"]], a["count"] * WIDE[a["type"]], at).reshape(a["count"], -1)

    def part(self, material):
        parts = [(m, p) for m in self.doc["meshes"] for p in m["primitives"] if self.doc["materials"][p["material"]]["name"] == material]
        assert len(parts) == 1, material
        return parts[0]

    def weights(self, part):
        """Each vertex's share of every bone."""
        joints, weights = (self.values(part["attributes"][k]) for k in ("JOINTS_0", "WEIGHTS_0"))
        share = weights / weights.sum(axis=1, keepdims=True, dtype=float)
        many = np.zeros((len(joints), len(self.bones)))
        for k in range(4):
            np.add.at(many, (np.arange(len(joints)), joints[:, k]), share[:, k])
        return many

    def add(self, values, kind, **more):
        """A new accessor of `values`."""
        component = {"u1": 5121, "<u2": 5123, "<u4": 5125, "<f4": 5126}[kind]
        values = np.asarray(values).astype(kind)
        self.doc["accessors"].append({"bufferView": self.view(values), "componentType": component, "count": len(values), "type": {1: "SCALAR", 2: "VEC2", 3: "VEC3", 4: "VEC4"}[values.shape[1] if values.ndim > 1 else 1], **more})
        return len(self.doc["accessors"]) - 1

    def view(self, values):
        self.binary += b"\0" * (-len(self.binary) % 4)
        self.doc["bufferViews"].append({"buffer": 0, "byteOffset": len(self.binary), "byteLength": values.nbytes})
        self.binary += values.tobytes()
        return len(self.doc["bufferViews"]) - 1

    def add_sparse(self, values):
        """A new accessor of `values`, only those that are not nothing kept."""
        values = values.astype("<f4")
        some = np.flatnonzero(np.abs(values).max(axis=1) > 1e-5)
        if len(some) == 0:
            some = np.array([0])
        sparse = {"count": len(some), "indices": {"bufferView": self.view(some.astype("<u2")), "componentType": 5123}, "values": {"bufferView": self.view(values[some])}}
        kept = np.zeros_like(values)
        kept[some] = values[some]
        self.doc["accessors"].append({"componentType": 5126, "count": len(values), "type": "VEC3", "min": kept.min(axis=0).tolist(), "max": kept.max(axis=0).tolist(), "sparse": sparse})
        return len(self.doc["accessors"]) - 1

    def write(self, path):
        """Written with what is no longer used left out."""
        doc = self.doc
        used = set()
        for m in doc["meshes"]:
            for p in m["primitives"]:
                used |= {p["indices"], *p["attributes"].values()}
                for t in p.get("targets", []):
                    used |= set(t.values())
        used |= {s["inverseBindMatrices"] for s in doc["skins"]}
        assert not doc.get("animations")
        used = sorted(used)
        new = {a: k for k, a in enumerate(used)}
        doc["accessors"] = [doc["accessors"][a] for a in used]
        for m in doc["meshes"]:
            for p in m["primitives"]:
                p["indices"] = new[p["indices"]]
                p["attributes"] = {k: new[a] for k, a in p["attributes"].items()}
                if "targets" in p:
                    p["targets"] = [{k: new[a] for k, a in t.items()} for t in p["targets"]]
        for s in doc["skins"]:
            s["inverseBindMatrices"] = new[s["inverseBindMatrices"]]
        # Whatever tells of a view, to be told its new number.
        tell = [a for a in doc["accessors"] if "bufferView" in a] + [a["sparse"][k] for a in doc["accessors"] if "sparse" in a for k in ("indices", "values")] + doc.get("images", [])
        views, binary, place = [], bytearray(), {}
        for t in tell:
            old = t["bufferView"]
            if old not in place:
                v = dict(doc["bufferViews"][old])
                at = v.get("byteOffset", 0)
                binary += b"\0" * (-len(binary) % 4)
                chunk = self.binary[at : at + v["byteLength"]]
                v["byteOffset"] = len(binary)
                binary += chunk
                place[old] = len(views)
                views.append(v)
            t["bufferView"] = place[old]
        doc["bufferViews"] = views
        binary += b"\0" * (-len(binary) % 4)
        doc["buffers"][0]["byteLength"] = len(binary)
        text = json.dumps(doc, separators=(",", ":")).encode()
        text += b" " * (-len(text) % 4)
        with open(path, "wb") as f:
            f.write(struct.pack("<III", 0x46546C67, 2, 28 + len(text) + len(binary)))
            f.write(struct.pack("<II", len(text), 0x4E4F534A) + text)
            f.write(struct.pack("<II", len(binary), 0x004E4942) + binary)


def merged(pos):
    """Which place each vertex is at (cut along the texture's seams, one place has several)."""
    places = {}
    of = np.array([places.setdefault(tuple(p), len(places)) for p in np.round(pos, 5)])
    first = np.zeros(len(places), int)
    first[of[::-1]] = np.arange(len(pos))[::-1]
    return of, first


def normals(pos, tris):
    n = np.zeros_like(pos)
    a, b, c = (pos[tris[:, k]] for k in range(3))
    face = np.cross(b - a, c - a)
    for k in range(3):
        np.add.at(n, tris[:, k], face)
    return unit(n)


def finer(tris, pos, low, extra):
    """Each edge below `low` halved, the new vertex where the surface bends between its ends (`extra`:
    what else each vertex has, halved plainly)."""
    of, first = merged(pos)
    n = normals(pos[first], of[tris])[of]
    middle, new, more = {}, [], [[] for _ in extra]

    def mid(a, b):
        e = (min(a, b), max(a, b))
        if 0.5 * (pos[a, 1] + pos[b, 1]) > low(0.5 * (pos[a] + pos[b])):
            return None
        if e not in middle:
            a, b = e
            along = pos[b] - pos[a]
            middle[e] = len(pos) + len(new)
            new.append(0.5 * (pos[a] + pos[b]) - (along @ n[a] * n[a] - along @ n[b] * n[b]) / 8)
            for m, v in zip(more, extra):
                m.append(0.5 * (v[a] + v[b]))
        return middle[e]

    out = []
    for t in tris:
        a, b, c = map(int, t)
        m = [mid(a, b), mid(b, c), mid(c, a)]
        for _ in range(3):
            if (m[0] is not None and (m[2] is None or m[1] is not None)) or m == [None] * 3:
                break
            a, b, c, m = b, c, a, m[1:] + m[:1]
        ab, bc, ca = m
        if ab is None:
            out += [(a, b, c)]
        elif bc is None:
            out += [(a, ab, c), (ab, b, c)]
        elif ca is None:
            out += [(ab, b, bc), (a, ab, bc), (a, bc, c)]
        else:
            out += [(a, ab, ca), (ab, b, bc), (ca, bc, c), (ab, bc, ca)]
    return np.array(out), np.vstack([pos, new]), [np.vstack([v, m]) for v, m in zip(extra, more)]


def turned(glb, pos, weights, by):
    """The jeans with both thighs turned `by` forward."""
    out = pos.copy()
    c, s = np.cos(by), np.sin(by)
    turn = np.array([[1, 0, 0], [0, c, s], [0, -s, c]])
    for side in "lr":
        bones = [glb.bones.index(f"{b}_{side}") for b in ("thigh", "calf", "foot", "ball")]
        at = glb.at[f"thigh_{side}"]
        out += weights[:, bones].sum(axis=1, keepdims=True) * ((pos - at) @ turn.T + at - pos)
    return out


def hits(origins, ways, a, b, c):
    """How far from each origin its way meets a triangle, the furthest and the nearest (nan: none)."""
    far, near = np.full(len(origins), np.nan), np.full(len(origins), np.nan)
    ab, ac = b - a, c - a
    for k, (o, d) in enumerate(zip(origins, ways)):
        p = np.cross(d, ac)
        det = (ab * p).sum(axis=1)
        det = np.where(np.abs(det) < 1e-12, np.inf, det)
        t = o - a
        u = (t * p).sum(axis=1) / det
        q = np.cross(t, ab)
        v = (q @ d) / det
        w = (q * ac).sum(axis=1) / det
        ok = (u > -1e-6) & (v > -1e-6) & (u + v < 1 + 1e-6) & (w > 0)
        if ok.any():
            far[k], near[k] = w[ok].max(), w[ok].min()
    return far, near


def nearest(points, a, b, c):
    """The nearest point of the triangles to each point, and which triangle has it."""
    ab, ac, n = b - a, c - a, unit(np.cross(b - a, c - a))
    best, which = np.zeros_like(points), np.zeros(len(points), int)
    for k, p in enumerate(points):
        ap = p - a
        d00, d01, d11 = (ab * ab).sum(1), (ab * ac).sum(1), (ac * ac).sum(1)
        d20, d21 = (ap * ab).sum(1), (ap * ac).sum(1)
        den = np.maximum(d00 * d11 - d01 * d01, 1e-18)
        v, w = (d11 * d20 - d01 * d21) / den, (d00 * d21 - d01 * d20) / den
        inside = (v >= 0) & (w >= 0) & (v + w <= 1)
        q = a + v[:, None] * ab + w[:, None] * ac
        dist = np.where(inside, ((p - q) ** 2).sum(1), np.inf)
        for s, e in ((a, ab), (a, ac), (b, c - b)):
            t = np.clip(((p - s) * e).sum(1) / np.maximum((e * e).sum(1), 1e-18), 0, 1)
            r = s + t[:, None] * e
            dr = ((p - r) ** 2).sum(1)
            q = np.where((dr < dist)[:, None], r, q)
            dist = np.minimum(dist, dr)
        # Of those equally near (it is nearest an edge), the one that faces it most.
        close = np.flatnonzero(dist < dist.min() + 1e-10)
        which[k] = close[np.argmax(np.abs((n[close] * (p - q[close])).sum(1)))]
        best[k] = q[which[k]]
    return best, which, n


def main(src, dst):
    glb = Glb(src)
    _, jeans = glb.part("jeans")
    jeans_at = glb.values(jeans["attributes"]["POSITION"]).astype(float)
    jeans_by = glb.weights(jeans)
    jeans_tris = glb.values(jeans["indices"]).reshape(-1, 3).astype(int)
    mesh, shirt = glb.part("shirt")
    at = shirt["attributes"]
    pos, uv = glb.values(at["POSITION"]).astype(float), glb.values(at["TEXCOORD_0"]).astype(float)
    by = glb.weights(shirt)
    tris = glb.values(shirt["indices"]).reshape(-1, 3).astype(int)
    # What went with the thighs goes with the pelvis.
    thighs = [k for k, n in enumerate(glb.bones) if n.split("_")[0] in ("thigh", "calf")]
    by[:, glb.bones.index("pelvis")] += by[:, thighs].sum(axis=1)
    by[:, thighs] = 0.0
    trunk = lambda p: np.where(np.abs(p[..., 0]) < 0.19, TOP + 0.01, -1.0)
    smooth = glb.values(at["NORMAL"]).astype(float)
    tris, pos, (uv, by, smooth) = finer(tris, pos, trunk, [uv, by, smooth])
    smooth = unit(smooth)
    of, first = merged(pos)
    place, faces = pos[first], of[tris]
    a, b, c = (place[faces[:, k]] for k in range(3))
    hem = np.flatnonzero((place[:, 1] < TOP) & (np.abs(place[:, 0]) < 0.19))
    here = place[hem]
    round_ = np.arctan2(here[:, 0], here[:, 2] - AXIS)
    # The hem's height all round, by the lowest there is in each direction.
    ways = np.linspace(-np.pi, np.pi, 73)[:-1]
    gap = lambda x: np.abs((x + np.pi) % (2 * np.pi) - np.pi)
    lowest = np.array([here[gap(round_ - w) < 0.12][:, 1].min() for w in ways])
    about = lambda v, x: np.interp(x, np.append(ways, np.pi), np.append(v, v[0]))
    soft = np.exp(-0.5 * (gap(ways[:, None] - ways[None]) / 0.12) ** 2)
    soft /= soft.sum(axis=1, keepdims=True)
    edges = np.unique(np.sort(np.vstack([faces[:, [0, 1]], faces[:, [1, 2]], faces[:, [2, 0]]]), axis=1), axis=0)

    def spread(v, times):
        """`v` of every place evened out among neighbours."""
        for _ in range(times):
            total, count = v.copy(), np.ones(len(v))
            for i, j in (edges.T, edges.T[::-1]):
                np.add.at(total, i, v[j])
                np.add.at(count, i, 1)
            v = total / count.reshape(-1, *[1] * (v.ndim - 1))
        return v

    def shape(key):
        posed = turned(glb, jeans_at, jeans_by, key)
        near_hip = (posed[jeans_tris][:, :, 1].max(axis=1) > 0.8) & (posed[jeans_tris][:, :, 2].min(axis=1) < 0.35)
        ja, jb, jc = (posed[jeans_tris[near_hip][:, k]] for k in range(3))
        # How high the lap is under the cloth, all round.
        gather = ease((key - 0.3) / 0.9)
        out = np.stack([np.sin(ways), 0 * ways, np.cos(ways)], axis=1)
        far, _ = hits(np.stack([0 * ways, 0 * ways + 1.04, 0 * ways + AXIS], axis=1), out, a, b, c)
        stand = np.array([0.0, 0.0, AXIS]) + out * (far + 0.006)[:, None]
        _, drop = hits(np.where([[0, 1, 0]], 1.4, stand), np.tile([0.0, -1.0, 0.0], (len(ways), 1)), ja, jb, jc)
        lap = np.where(np.isnan(drop) | (np.abs(ways) > 1.9), 0.0, 1.4 - np.nan_to_num(drop) + OFF)
        ends = np.maximum(lowest, lap)
        # Between the thighs it hangs across, not down.
        ends = np.where(np.abs(ways) < 0.7, np.maximum(ends, WAIST), ends)
        ends = lowest + gather * (np.maximum(soft @ ends, ends * (np.abs(ways) < 1.0)) - lowest)
        long, short = TOP - about(lowest, round_), TOP - about(ends, round_)
        u = np.clip((TOP - here[:, 1]) / long, 0.0, 1.0)
        tight = np.maximum(long / np.maximum(short, 0.02), 1.0)
        down = short * (0.45 * (1.0 - (1.0 - u) ** tight) + 0.55 * u)
        now = here.copy()
        now[:, 1] = TOP - down
        # On the shirt as it hangs, at its new height; and out from it in folds, slanting and uneven.
        way = np.stack([np.sin(round_), 0 * round_, np.cos(round_)], axis=1)
        middle = np.array([0.0, 0.0, AXIS])
        r0, _ = hits(middle + here * [0, 1, 0], way, a, b, c)
        r1, _ = hits(middle + now * [0, 1, 0], way, a, b, c)
        moved = np.where(np.isnan(r0) | np.isnan(r1), 0.0, r1 - r0)
        slack = np.clip((long - short) / 0.14, 0.0, 1.0)
        slant = 0.9 * np.sin(1.0 * round_ + 0.6) + 0.45 * np.sin(3.0 * round_ + 1.1) + 0.2 * np.sin(7.0 * round_)
        wave = np.abs(np.sin(np.pi * (u * long / FOLD + 0.35 * slant))) ** 0.8
        uneven = 0.75 + 0.25 * np.sin(2.0 * round_ + 9.0 * u + 0.5)
        proud = PROUD * slack * ease(u / 0.35) * wave * uneven
        now += way * (moved + proud)[:, None]
        all_ = place.copy()
        all_[hem] = now
        # Out of the jeans, those beside giving way with it.
        for turn_ in range(12):
            q, which, n = nearest(all_[hem], ja, jb, jc)
            out_by = ((all_[hem] - q) * n[which]).sum(axis=1)
            push = np.zeros_like(place)
            low = np.clip(OFF - out_by, 0.0, 0.05)
            near = np.linalg.norm(all_[hem] - q, axis=1) < 0.04
            low[~near] = 0.0
            push[hem] = n[which] * low[:, None]
            if low.max() < 5e-4:
                break
            wide = spread(push, 2 if turn_ < 8 else 0)
            keep = np.linalg.norm(push, axis=1) > np.linalg.norm(wide, axis=1)
            wide[keep] = push[keep]
            still = np.ones(len(place), bool)
            still[hem] = False
            wide[still] = 0.0
            all_ += wide
        print(f"KEY {key}: hem ahead at {all_[hem][np.abs(round_) < 0.6][:, 1].min():.3f} m, {all_[hem][:, 2].max():.3f} m out, {out_by[near].min() * 1000:.1f} mm off the jeans")
        return all_

    # Each side's part of a shape, the one going over into the other.
    left = ease((place[:, 0] + 0.05) / 0.1)[:, None]
    base = normals(place, faces)
    targets = []
    for key in KEYS:
        whole = shape(key)
        n = normals(whole, faces)
        for side in (left, 1.0 - left):
            targets.append({"POSITION": glb.add_sparse(((whole - place) * side)[of]), "NORMAL": glb.add_sparse(((n - base) * side)[of])})
    most = np.argsort(-by, axis=1, kind="stable")[:, :4]
    kept = np.take_along_axis(by, most, axis=1)
    kept /= kept.sum(axis=1, keepdims=True)
    shirt["indices"] = glb.add(tris.reshape(-1), "<u2")
    shirt["attributes"] = {
        "POSITION": glb.add(pos, "<f4", min=pos.astype("<f4").min(axis=0).tolist(), max=pos.astype("<f4").max(axis=0).tolist()),
        "NORMAL": glb.add(smooth, "<f4"),
        "TEXCOORD_0": glb.add(uv, "<f4"),
        "JOINTS_0": glb.add(np.where(kept > 0, most, 0), "u1"),
        "WEIGHTS_0": glb.add(kept, "<f4"),
    }
    shirt["targets"] = targets
    others = [p for p in mesh["primitives"] if p is not shirt]
    if others:
        # Every part of a mesh has as many shapes as the others: the shirt becomes a mesh of its own.
        mesh["primitives"] = others
        glb.doc["meshes"].append({"name": "shirt", "primitives": [shirt]})
        node = next(n for n in glb.doc["nodes"] if "mesh" in n and glb.doc["meshes"][n["mesh"]] is mesh)
        glb.doc["nodes"].append({**node, "name": "shirt", "mesh": len(glb.doc["meshes"]) - 1})
        k, new = glb.doc["nodes"].index(node), len(glb.doc["nodes"]) - 1
        for n in glb.doc["nodes"] + glb.doc["scenes"]:
            for of_ in ("children", "nodes"):
                if k in n.get(of_, []):
                    n[of_].append(new)
        mesh = glb.doc["meshes"][-1]
    mesh["weights"] = [0.0] * len(targets)
    mesh["extras"] = {"keys": KEYS}
    glb.write(dst)


if __name__ == "__main__":
    main(*sys.argv[-2:])
