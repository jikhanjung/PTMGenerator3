"""Regenerates tests/fixtures/golden with PTMGenerator2's own code.

    ~/venv/Modan2/bin/python make_reference.py ../../../../../PTMGenerator

Needs numpy and Pillow and a PTMGenerator2 checkout. The images are PNG, so the
decoder cannot differ and tests/ptmgenerator2_reference.rs may compare bytes.
"""

import json
import os
import shutil
import sys
from pathlib import Path

import numpy as np
from PIL import Image

sys.path.insert(0, sys.argv[1])
from core import image_data, ptm_builder  # noqa: E402
from core.image_data import MISSING, CaptureSlot  # noqa: E402
from core.light_positions import light_vectors  # noqa: E402

os.chdir(Path(__file__).parent)
shutil.rmtree("golden", ignore_errors=True)
Path("golden").mkdir()

HEIGHT, WIDTH, ADJUSTMENT = 23, 37, 15
LEDS = [0, 3, 7, 12, 18, 22, 27, 31, 36, 41, 45, 49]
rng = np.random.default_rng(20261223)
lights = light_vectors(ADJUSTMENT)

y, x = np.mgrid[0:HEIGHT, 0:WIDTH]
height_map = np.sin(x / 4.0) * np.cos(y / 3.0)
normal = np.dstack([-np.cos(x / 4.0) * np.cos(y / 3.0) / 4, np.sin(x / 4.0) * np.sin(y / 3.0) / 3, np.ones_like(height_map)])
normal /= np.linalg.norm(normal, axis=2, keepdims=True)
albedo = rng.uniform(0.3, 1.0, (HEIGHT, WIDTH, 3))
albedo[:2, :2] = 0  # black in every image: no colour to preserve

slots = []
for led in range(50):
    if led not in LEDS:
        slots.append(CaptureSlot(led, MISSING, MISSING, False))
        continue
    shade = np.clip(normal @ np.array(lights[led]), 0, 1)
    image = np.clip(albedo * shade[:, :, None] * 255 + rng.normal(0, 2, albedo.shape), 0, 255)
    image[:2, :2] = 0
    name = f"IMG_{led:04d}.PNG"
    Image.fromarray(image.astype(np.uint8)).save(f"golden/{name}", format="PNG")
    slots.append(CaptureSlot(led, "golden", name, led != 45))  # one unchecked by the user

ptm_builder.generate_native(slots, lights, "golden/expected.ptm")
image_data.write_csv("golden/image_data.csv", slots)
json.dump(
    {str(a): light_vectors(a) for a in (0, 15, -400)}, open("golden/light_vectors.json", "w")
)

jpegs = [CaptureSlot(i, ".", f"IMG_{i:04d}.jpg", True) for i in range(12)]
lp = [line.split() for line in open("reference_8x5.lp").read().splitlines()[1:] if line.strip()]
ptm_builder.generate_native(
    jpegs, [[float(v) for v in row[1:4]] for row in lp], "golden/expected_jpeg.ptm"
)
for stray in Path(".").glob("*.lp"):
    if stray.name != "reference_8x5.lp":
        stray.unlink()
