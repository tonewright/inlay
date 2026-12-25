# SPDX-FileCopyrightText: 2026 stringwright
# SPDX-License-Identifier: GPL-3.0-or-later

"""Round-trip a synthetic triangle in two clean, headless Blender processes."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def roundtrip():
    root = Path(__file__).resolve().parents[1]
    scratch = root / "target/scratch"
    scratch.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=scratch) as work:
        def blender(action):
            subprocess.run([sys.argv[1] if len(sys.argv) > 1 else "blender", "--background",
                            "--factory-startup", "--disable-autoexec", "--python-exit-code", "1",
                            "--python", str(Path(__file__).resolve()), "--", action, work], check=True)

        blender("export")
        subprocess.run(["cargo", "test", "--manifest-path", "tools/comparison/Cargo.toml", "--locked", "--test", "interoperability", "--",
                        "--ignored", "--exact", "blender"], cwd=root, check=True,
                       env=dict(os.environ, INLAY_BLENDER_TEST=work))
        blender("import")


def scene(action, folder):
    import bpy
    bpy.ops.wm.read_factory_settings(use_empty=True)
    if action == "export":
        mesh = bpy.data.meshes.new("Panel")
        mesh.from_pydata([(0, 0, 0), (1, 0, 0), (0, 1, 0)], [], [(0, 1, 2)])
        mesh.update()
        bpy.context.collection.objects.link(bpy.data.objects.new("Panel", mesh))
        result = bpy.ops.export_scene.gltf(filepath=str(folder / "source.glb"), export_format="GLB")
        if "FINISHED" not in result:
            raise RuntimeError("Blender export failed")
    else:
        bpy.ops.import_scene.gltf(filepath=str(folder / "edited.glb"))
        mesh, = bpy.data.meshes
        coords = sorted(tuple(round(x, 6) for x in v.co) for v in mesh.vertices)
        if coords != [(0.25, 0, 0), (0.25, 1, 0), (1.25, 0, 0)] or len(mesh.polygons) != 1:
            raise ValueError(f"Unexpected edited triangle {coords}")
        if mesh.polygons[0].normal.z < 0.99999:
            raise ValueError("Triangle winding changed")


if __name__ == "__main__":
    if "--" in sys.argv:
        scene(sys.argv[-2], Path(sys.argv[-1]))
    else:
        roundtrip()
