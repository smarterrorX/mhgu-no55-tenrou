"""Run in Blender in background mode. All inputs and outputs stay in the local build."""
from pathlib import Path
import os
import sys

import bpy
import numpy as np

ROOT = Path(sys.argv[sys.argv.index("--") + 1])
EXPORT = bool(os.environ.get("DUREMUDIRA_STUDIO"))
VERTEX = np.dtype([("xyz", "<f4", 3), ("n", "<f4", 3), ("uv", "<f4", 2),
                   ("weight", "<f4", 4), ("bone", "u1", 4)])


def unit(x):
    return x / np.maximum(1.e-8, np.linalg.norm(x, axis=-1, keepdims=True))


def png(path):
    image = bpy.data.images.load(str(path), check_existing=False)
    image.colorspace_settings.name = "Non-Color"
    image.alpha_mode = "CHANNEL_PACKED"
    data = np.empty(len(image.pixels), np.float32)
    image.pixels.foreach_get(data)
    data = data.reshape(image.size[1], image.size[0], 4)
    bpy.data.images.remove(image)
    return data


def save(data, path):
    image = bpy.data.images.new(path.stem, width=data.shape[1], height=data.shape[0],
                                alpha=True, is_data=True)
    image.alpha_mode = "CHANNEL_PACKED"
    image.file_format = "PNG"
    image.filepath_raw = str(path)
    image.pixels.foreach_set(data.ravel())
    image.update()
    image.save()
    bpy.data.images.remove(image)


def double(x):
    # Catmull-Rom at 1/4 and 3/4. Clamp each phase to its adjacent pair.
    # The 2x2 footprint stays local at atlas islands and cutouts.
    a, b, c = np.roll(x, 1, 0), np.roll(x, -1, 0), np.roll(x, -2, 0)
    a[0], b[-1], c[-2:] = x[0], x[-1], x[-1]
    y = np.empty((len(x)*2, *x.shape[1:]), np.float32)
    lo, hi = np.minimum(x, b), np.maximum(x, b)
    y[1::2] = np.clip((-9*a+111*x+29*b-3*c)/128, lo, hi)
    y[2::2] = np.clip(((-3*a+29*x+111*b-9*c)/128)[:-1], lo[:-1], hi[:-1])
    y[0], y[-1] = x[0], x[-1]
    return y


def upscale(i):
    image = png(ROOT / f"base_{i:02}.png")
    return np.ascontiguousarray(double(double(image).swapaxes(0, 1)).swapaxes(0, 1))


def surround(x):
    return (np.roll(x, 1, 0) + np.roll(x, -1, 0) +
            np.roll(x, 1, 1) + np.roll(x, -1, 1)) * 0.25


def paint(i):
    color, normal = upscale(i), upscale(i+1)
    n = unit(normal[:, :, :3]*2 - 1)
    # Use the authored normal field as a mask for the scale rims. Leave flat
    # fills, the eyes, ice cutouts and all alpha channels out of relief work.
    energy = np.minimum(1, np.linalg.norm(n[:, :, :2], axis=2) * 2.8)
    if i < 24:
        # Lift only the tangential slope and the coherent scale bevels.
        # No height is inferred from blue paint or transparent outlines.
        high = n - surround(n)
        high[0] = high[-1] = high[:, 0] = high[:, -1] = 0
        n[:, :, :2] += energy[:, :, None] * (n[:, :, :2]*0.065 +
                                              np.clip(high[:, :, :2], -0.09, 0.09)*0.23)
    normal[:, :, :3] = unit(n)*0.5 + 0.5
    for j, data in enumerate((color, normal), i):
        if not np.isfinite(data).all():
            raise ValueError("invalid PNG values")
        save(data, ROOT / f"detail_{j:02}.png")


def material(k):
    m = bpy.data.materials.new(f"em167_{k:02}")
    m.use_nodes = True
    tree = m.node_tree
    shader = tree.nodes.get("Principled BSDF")

    def tex(i):
        node = tree.nodes.new("ShaderNodeTexImage")
        prefix = "detail" if i < 30 and i % 3 != 2 else "base"
        node.image = bpy.data.images.load(str(ROOT / f"{prefix}_{i:02}.png"), check_existing=True)
        node.location = (-650, 220 if i == k else -120)
        return node

    albedo = tex(k)
    tree.links.new(albedo.outputs["Color"], shader.inputs["Base Color"])
    if k < 30:
        normal = tex(k+1)
        normal.image.colorspace_settings.name = "Non-Color"
        mapping = tree.nodes.new("ShaderNodeNormalMap")
        mapping.location = (-310, -110)
        tree.links.new(normal.outputs["Color"], mapping.inputs["Color"])
        tree.links.new(mapping.outputs["Normal"], shader.inputs["Normal"])
    if k >= 27:
        tree.links.new(albedo.outputs["Alpha"], shader.inputs["Alpha"])
        if hasattr(m, "blend_method"):
            m.blend_method = "CLIP"
    return m


def body(i, src, dst):
    count, nfaces = np.fromfile(src, "<u4", 2)
    vs = np.fromfile(src, VERTEX, int(count))
    fs = np.fromfile(src, "<u2", int(nfaces)*4).reshape(-1, 4)
    tri = fs[:, :3]
    mesh = bpy.data.meshes.new(f"em167_{i:02}")
    mesh.from_pydata(vs["xyz"].tolist(), [], tri.tolist())
    mesh.update()
    # Use Blender's angle-weighted vertex normals on smooth closed fans.
    # No welding across a UV seam, material cut or a joint. Inconsistent
    # winding or a sharp authored/smoothed difference keeps the source.
    n = vs["n"].copy()
    before = n.copy()
    if i < 5:  # remaining four groups are additive and cutout overlays
        geom = np.empty_like(n)
        mesh.vertices.foreach_get("normal", geom.ravel())
        dot = (geom*n).sum(1)
        geom[dot < 0] *= -1
        edges = np.concatenate([tri[:, [0, 1]], tri[:, [1, 2]], tri[:, [2, 0]]])
        edges, counts = np.unique(np.sort(edges, axis=1), axis=0, return_counts=True)
        ok = (abs(dot) > 0.91) & (abs(dot) < 0.99999)
        ok[edges[counts != 2].ravel()] = False
        n[ok] = unit(n[ok]*0.84 + geom[ok]*0.16)
    print(f"em167 group {i} {count} vertices {nfaces} triangles "
          f"{np.count_nonzero(np.any(n != before, axis=1))} normals", flush=True)
    n.astype("<f4").tofile(dst)
    if not EXPORT:
        bpy.data.meshes.remove(mesh)
        return
    obj = bpy.data.objects.new(mesh.name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    obj.rotation_euler.x = np.pi/2
    obj.scale = (0.01,)*3
    uv = vs["uv"][tri.ravel()].copy()
    uv[:, 1] = 1-uv[:, 1]
    mesh.uv_layers.new().data.foreach_set("uv", uv.ravel())
    mesh.polygons.foreach_set("use_smooth", np.ones(len(tri), bool))
    if hasattr(mesh, "use_auto_smooth"):
        mesh.use_auto_smooth = True
    mesh.normals_split_custom_set_from_vertices(n.tolist())
    ids, inv = np.unique(fs[:, 3], return_inverse=True)
    for k in ids:
        mat = bpy.data.materials.get(f"em167_{k:02}") or material(int(k))
        mesh.materials.append(mat)
    mesh.polygons.foreach_set("material_index", inv.astype(np.int32).ravel())
    for bone in np.unique(vs["bone"]):
        weights = (vs["weight"] * (vs["bone"] == bone)).sum(1)
        if weights.max() > 0:
            group = obj.vertex_groups.new(name=f"bone_{bone:02}")
            for j in np.flatnonzero(weights > 0):
                group.add([int(j)], float(weights[j]), "REPLACE")
    mesh.update()


bpy.ops.wm.read_factory_settings(use_empty=True)
for i in range(0, 30, 3):
    paint(i)
with (ROOT / "body.bin").open("rb") as src, (ROOT / "normals.bin").open("wb") as dst:
    for i in range(9):
        body(i, src, dst)
    assert not src.read(1)
if EXPORT:
    bpy.context.preferences.filepaths.save_version = 0
    bpy.ops.wm.save_as_mainfile(filepath=str(ROOT / "em167.blend"), relative_remap=True)
