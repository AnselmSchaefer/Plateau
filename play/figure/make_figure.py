"""Build the player's figure in Blender with MPFB: a 17-year-old with short dark hair, a t-shirt,
jeans and sneakers, rigged with MPFB's game-engine skeleton. Writes the .blend and the .glb.

blender -b --python make_figure.py -- OUT_DIR SHIRT_PNG
(SHIRT_PNG: male_casualsuit06's diffuse with the MakeHuman logos painted off, by clean_shirt.py.)
"""
import math
import os
import sys

import bpy
import numpy as np
from mathutils import Matrix, Vector
from bl_ext.blender_org.mpfb.services.humanservice import HumanService
from bl_ext.blender_org.mpfb.services.locationservice import LocationService
from bl_ext.blender_org.mpfb.services.rigservice import RigService
from bl_ext.blender_org.mpfb.services.targetservice import TargetService

out, shirt_png = sys.argv[sys.argv.index("--") + 1:][:2]
os.makedirs(out, exist_ok=True)
data = LocationService.get_user_data()

for o in list(bpy.data.objects):
    bpy.data.objects.remove(o, do_unlink=True)

# MakeHuman's age slider: 0.1875 is 11 years, 0.5 is 25, linear between: 17 years is 0.321.
macro = TargetService.get_default_macro_info_dict()
macro.update({"gender": 1.0, "age": 0.321, "muscle": 0.55, "weight": 0.42, "height": 0.75, "proportions": 0.6})
macro["race"] = {"caucasian": 0.9, "asian": 0.05, "african": 0.05}
human = HumanService.create_human(macro_detail_dict=macro)
human.name = "body"

HumanService.set_character_skin(os.path.join(data, "skins/young_caucasian_male/young_caucasian_male.mhmat"), human, skin_type="MAKESKIN")

HumanService.add_builtin_rig(human, "game_engine")

def add(path, kind):
    HumanService.add_mhclo_asset(os.path.join(data, path), human, asset_type=kind, subdiv_levels=0, material_type="MAKESKIN")

add("eyes/low-poly/low-poly.mhclo", "Eyes")
add("eyebrows/eyebrow001/eyebrow001.mhclo", "Eyebrows")
add("eyelashes/eyelashes01/eyelashes01.mhclo", "Eyelashes")
add("hair/short02/short02.mhclo", "Hair")
add("clothes/male_casualsuit06/male_casualsuit06.mhclo", "Clothes")
add("clothes/shoes06/shoes06.mhclo", "Clothes")

rig = next(o for o in bpy.data.objects if o.type == "ARMATURE")
rig.name = "figure"
meshes = [o for o in bpy.data.objects if o.type == "MESH"]

# Arms down at the sides, a little out from the hips (the game's figure stands so, and the pose
# turns its arms from there), then that taken as the rest pose. The legs come in to hang straight under the hips (their bend at the knee kept), the feet as they were.
bpy.context.view_layer.objects.active = rig
bpy.ops.object.mode_set(mode="POSE")
feet = {s: rig.pose.bones[f"foot_{s}"].matrix.copy() for s in ("l", "r")}
for bone, out_by, forward in (("upperarm", 0.17, 0.0), ("lowerarm", 0.12, 0.12), ("thigh", 0.03, None), ("calf", 0.03, None)):
    for side in ("l", "r"):
        pb = rig.pose.bones[f"{bone}_{side}"]
        head = pb.head.copy()
        way = (pb.tail - pb.head).normalized()
        sign = 1.0 if head.x > 0 else -1.0
        # Blender's -y is the figure's front.
        want = Vector((out_by * sign, -forward, -1.0)).normalized() if forward is not None else Vector((out_by * sign * abs(way.z), way.y, way.z)).normalized()
        turn = way.rotation_difference(want).to_matrix().to_4x4()
        pb.matrix = Matrix.Translation(head) @ turn @ Matrix.Translation(-head) @ pb.matrix
        bpy.context.view_layer.update()
# Fingers relaxed, a little curled, the thumb in toward the palm (MPFB's hand is flat and spread).
CURL, THUMB = 14.0, -20.0
for side in ("l", "r"):
    for f in ("index", "middle", "ring", "pinky"):
        for k in ("01", "02", "03"):
            pb = rig.pose.bones[f"{f}_{k}_{side}"]
            pb.rotation_mode = "XYZ"
            pb.rotation_euler.x = math.radians(CURL)
    pb = rig.pose.bones[f"thumb_01_{side}"]
    pb.rotation_mode = "XYZ"
    pb.rotation_euler.z = math.radians(THUMB if side == "l" else -THUMB)
bpy.context.view_layer.update()
for side, m in feet.items():
    pb = rig.pose.bones[f"foot_{side}"]
    pb.matrix = Matrix.Translation(pb.head) @ m.to_3x3().to_4x4()
    bpy.context.view_layer.update()
bpy.ops.object.mode_set(mode="OBJECT")
RigService.apply_pose_as_rest_pose(rig)

# Plain glTF materials: each texture straight into the colour (and alpha where there is one).
def image_of(mat, name_part=""):
    for n in mat.node_tree.nodes:
        if n.type == "TEX_IMAGE" and n.image and name_part in n.image.name:
            return n.image
    return None

def plain(name, image, *, alpha=False, rough=0.8):
    m = bpy.data.materials.get(name) or bpy.data.materials.new(name)
    m.use_nodes = True
    t = m.node_tree
    t.nodes.clear()
    out_n = t.nodes.new("ShaderNodeOutputMaterial")
    bsdf = t.nodes.new("ShaderNodeBsdfPrincipled")
    bsdf.inputs["Roughness"].default_value = rough
    t.links.new(bsdf.outputs["BSDF"], out_n.inputs["Surface"])
    tex = t.nodes.new("ShaderNodeTexImage")
    tex.image = image
    t.links.new(tex.outputs["Color"], bsdf.inputs["Base Color"])
    if alpha:
        t.links.new(tex.outputs["Alpha"], bsdf.inputs["Alpha"])
    return m

def fit(image, size):
    if image.size[0] > size:
        image.scale(size, size)
    return image

def darken(image, to):
    px = np.array(image.pixels[:], dtype=np.float32).reshape(-1, 4)
    seen = px[:, 3] > 0.5
    mean = px[seen, :3].mean() if seen.any() else 1.0
    px[:, :3] *= to / max(mean, 1e-3)
    image.pixels[:] = np.clip(px, 0, 1).ravel()

by_name = {o.name: o for o in meshes}
body = by_name["body"]
skin_img = fit(image_of(body.material_slots[0].material), 1024)
skin = plain("skin", skin_img, rough=0.55)

# Every skin slot of the body is the one skin.
for slot in body.material_slots:
    slot.material = skin

suit = by_name["body.male_casualsuit06"]
cloth_img = bpy.data.images.load(shirt_png)
cloth_img.name = "clothes.png"
fit(cloth_img, 1024)
jeans = plain("jeans", cloth_img, rough=0.9)
shirt = plain("shirt", cloth_img, rough=0.85)
suit.data.materials.clear()
suit.data.materials.append(jeans)
suit.data.materials.append(shirt)
uv = suit.data.uv_layers.active.data
for poly in suit.data.polygons:
    v = sum(uv[i].uv.y for i in poly.loop_indices) / poly.loop_total
    # The t-shirt is the texture's upper part, the jeans its lower.
    poly.material_index = 1 if v > 0.58 else 0

hair_obj = by_name["body.short02"]
hair_img = fit(image_of(hair_obj.material_slots[0].material), 1024)
darken(hair_img, 0.075)
hair_obj.material_slots[0].material = plain("hair", hair_img, alpha=True, rough=0.6)

for key, name, size, alpha, rough in (("body.eyebrow001", "brows", 256, True, 0.7), ("body.eyelashes01", "lashes", 256, True, 0.7), ("body.low-poly", "eyes", 256, False, 0.15), ("body.shoes06", "shoes", 512, False, 0.6)):
    o = by_name[key]
    img = fit(image_of(o.material_slots[0].material), size)
    if name == "brows":
        darken(img, 0.06)
    o.material_slots[0].material = plain(name, img, alpha=alpha, rough=rough)

tex_dir = os.path.join(out, "textures")
os.makedirs(tex_dir, exist_ok=True)
for m in bpy.data.materials:
    for n in (m.node_tree.nodes if m.use_nodes else []):
        if n.type == "TEX_IMAGE" and n.image and m.users:
            img = n.image
            if not img.filepath_raw.startswith(tex_dir):
                img.filepath_raw = os.path.join(tex_dir, m.name + ".png")
                img.file_format = "PNG"
                img.save()

names = {"body": "body", "body.male_casualsuit06": "clothes", "body.short02": "hair", "body.eyebrow001": "brows", "body.eyelashes01": "lashes", "body.low-poly": "eyes", "body.shoes06": "shoes"}
for o in meshes:
    o.name = names.get(o.name, o.name)
    o.data.name = o.name

# How tall he stands, hair and all: made TALL, the game's player (1.7 m) with his hair over it.
TALL = 1.72

def top():
    dg = bpy.context.evaluated_depsgraph_get()
    return max((o.evaluated_get(dg).matrix_world @ v.co).z for o in meshes for v in o.evaluated_get(dg).to_mesh().vertices)

k = TALL / top()
rig.scale = (k, k, k)
bpy.ops.object.select_all(action="DESELECT")
for o in [rig] + meshes:
    o.select_set(True)
bpy.context.view_layer.objects.active = rig
bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
print("TOP", top())

# Keep the sole with the foot and flex only the forefoot around the ball.
# MPFB's automatic weights let the calf pull the heel through the ground.
def shoe_weights(up, forward):
    def ease(t):
        t = min(1.0, max(0.0, t))
        return t * t * (3.0 - 2.0 * t)

    calf = ease((up - 0.06) / 0.11)
    ball = (1.0 - calf) * ease((forward - 0.09) / 0.08)
    return (calf, (1.0 - calf) - ball, ball)


shoes = by_name["body.shoes06"]
shoes.vertex_groups.clear()
for side in ("l", "r"):
    groups = [shoes.vertex_groups.new(name=f"{bone}_{side}") for bone in ("calf", "foot", "ball")]
    for v in shoes.data.vertices:
        x, y, z = shoes.matrix_world @ v.co
        if (x > 0) == (side == "l"):
            for group, weight in zip(groups, shoe_weights(z, -y)):
                if weight > 0:
                    group.add([v.index], weight, "REPLACE")

bpy.ops.wm.save_as_mainfile(filepath=os.path.join(out, "figure.blend"))
bpy.ops.export_scene.gltf(
    filepath=os.path.join(out, "figure.glb"), export_format="GLB", export_apply=True, export_skins=True,
    export_animations=False, export_morph=False, export_yup=True, export_image_format="AUTO",
    export_extras=False, export_cameras=False, export_lights=False,
)
