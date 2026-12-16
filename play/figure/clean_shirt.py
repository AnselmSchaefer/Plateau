"""Paint the MakeHuman logos off male_casualsuit06's t-shirt (front, back, sleeve): blender -b --python clean_shirt.py -- IN.png OUT.png"""
import sys

import bpy
import numpy as np

src, dst = sys.argv[sys.argv.index("--") + 1:][:2]
img = bpy.data.images.load(src)
w, h = img.size
px = np.array(img.pixels[:], dtype=np.float32).reshape(h, w, 4)  # rows bottom to top

# The logos' boxes, as fractions of the image from its top-left: front chest, back, sleeve.
boxes = [(0.17, 0.09, 0.32, 0.17), (0.39, 0.08, 0.64, 0.22), (0.71, 0.13, 0.78, 0.19)]
rgb = px[..., :3]
lum = rgb.mean(-1)
sat = rgb.max(-1) - rgb.min(-1)
mask = np.zeros((h, w), bool)
for x0, y0, x1, y1 in boxes:
    r0, r1 = int((1 - y1) * h), int((1 - y0) * h)
    c0, c1 = int(x0 * w), int(x1 * w)
    sub = (sat[r0:r1, c0:c1] > 0.06) | (lum[r0:r1, c0:c1] < 0.80)
    mask[r0:r1, c0:c1] |= sub

# Grow the mask a few pixels so no fringe of the print is left.
def grow(m, n):
    for _ in range(n):
        g = m.copy()
        g[1:] |= m[:-1]; g[:-1] |= m[1:]; g[:, 1:] |= m[:, :-1]; g[:, :-1] |= m[:, 1:]
        m = g
    return m

mask = grow(mask, 6)

def box_blur(a, r):
    # Separable box blur by cumulative sums, edges clamped.
    for axis in (0, 1):
        pad = [(0, 0)] * a.ndim
        pad[axis] = (r + 1, r)
        c = np.cumsum(np.pad(a, pad, mode="edge"), axis=axis)
        n = a.shape[axis]
        a = (np.take(c, range(2 * r + 1, 2 * r + 1 + n), axis=axis) - np.take(c, range(0, n), axis=axis)) / (2 * r + 1)
    return a

# Fill from the cloth around it (normalized convolution), coarse then finer.
keep = (~mask).astype(np.float32)
fill = rgb.copy()
for r in (48, 24, 10):
    num = box_blur(rgb * keep[..., None], r)
    den = box_blur(keep, r)[..., None]
    est = num / np.maximum(den, 1e-4)
    fill = np.where((den > 0.02), est, fill)
out = np.where(mask[..., None], fill, rgb)
px[..., :3] = np.clip(out, 0, 1)
img.pixels[:] = px.ravel()
img.filepath_raw = dst
img.file_format = "PNG"
img.save()
print("CLEANED", int(mask.sum()))
