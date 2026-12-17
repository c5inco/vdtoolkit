# /// script
# requires-python = ">=3.12"
# dependencies = ["pillow==13.0.0"]
# ///
"""Compare adaptive icon recommendations with v0.7.0. See README.md."""

import csv
import io
import json
import subprocess
import tarfile
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
OUT = ROOT / "build/eval-fit"
MASKS = ("circle", "squircle", "rounded-square")
# Background, expected VDT029 with content centering at 66dp.
MARKS = {
    "Orbit": ("#3546AB", False),
    "Tiles": ("#007561", False),
    "Mail": ("#B33D35", False),
    "Pulse": ("#7435A5", False),
    "Pencil": ("#176588", False),
    "Play": ("#BE325D", True),
    "Places": ("#186E49", True),
    "Summit": ("#905020", True),
    "Chat": ("#4258AC", True),
    "Search": ("#3D4E63", True),
}


def build(source, target):
    subprocess.run(
        ["cargo", "build", "--locked", "--bin", "vdt", "--target-dir", target],
        cwd=source,
        check=True,
    )
    return target / "debug/vdt"


def inspect(binary, svg, mode, fit=66):
    report = subprocess.check_output(
        [
            binary,
            "inspect",
            svg,
            "--as",
            "adaptive-foreground",
            "--fit-to",
            mode,
            "--fit",
            str(fit),
            "--format",
            "json",
        ]
    )
    entry = json.loads(report)[0]
    notes = {d["code"]: d["message"] for d in entry["diagnostics"]}
    return entry["safe_zone"], notes


def preview(binary, svg, mode, fit, path):
    result = subprocess.run(
        [
            binary,
            "preview",
            "--foreground",
            svg,
            "--background-color",
            MARKS[svg.stem][0],
            "--fit-to",
            mode,
            "--fit",
            str(fit),
            "--size",
            "192",
            "-o",
            path,
        ],
        check=False,
        capture_output=True,
        text=True,
    )
    if result.returncode:
        raise SystemExit(result.stderr)
    # The first tile is the full layer. The next three are 192px masks.
    with Image.open(path) as sheet:
        if sheet.size != (1024, 382):
            raise SystemExit(f"Unexpected preview layout: {sheet.size}. Check tile coordinates.")
        tiles = [sheet.crop((x, 80, x + 192, 272)) for x in (352, 576, 800)]
    # All marks are white. The sheet background and every plate lie below
    # this threshold, so antialiasing at the mask edge cannot count as ink.
    ink = [tile.getchannel("R").point(lambda r: 255 if r > 245 else 0) for tile in tiles]
    if not ink[0].getbbox() or not ink[0] == ink[1] == ink[2]:
        raise SystemExit(f"{svg.stem} {mode} {fit}: missing or masked artwork")
    return tiles


def evaluate(old, current, svg, path):
    name = svg.stem
    before, _ = inspect(old, svg, "content")
    content, notes = inspect(current, svg, "content")
    if before["max_fit"] != content["max_fit"]:
        raise SystemExit(f"{name}: content max_fit changed")
    if ("VDT029" in notes) != MARKS[name][1]:
        raise SystemExit(f"{name}: unexpected optical advice at 66dp: {notes}")
    mode = "optical" if "VDT029" in notes else "content"
    guided, _ = inspect(current, svg, mode) if mode == "optical" else (content, notes)
    _, viewbox = inspect(current, svg, "viewbox")
    row = {
        "mark": name,
        "mode": mode,
        "viewBox hint at 66": viewbox.get("VDT029", ""),
        "content hint at 66": notes.get("VDT029", ""),
    }
    pictures = []
    for label, binary, target, zone in [
        ("v0.7.0", old, "content", before),
        ("content", current, "content", content),
        ("guided", current, mode, guided),
    ]:
        fit = int(zone["recommended_fit"])
        measured, diagnostics = inspect(binary, svg, target, fit)
        expected = 30 if label == "v0.7.0" else 26
        if (
            zone["recommended_reach"] != expected
            or measured["reach"] > expected
            or "VDT019" in diagnostics
        ):
            raise SystemExit(f"{name} {label}: invalid recommendation {fit}: {measured}")
        if label == "guided" and "VDT029" in diagnostics:
            raise SystemExit(f"{name}: optical hint remains at {fit}")
        row[label + " fit"] = fit
        row[label + " reach"] = measured["reach"]
        row[label + " rim"] = round(36 - measured["reach"], 1)
        row[label + " hint"] = diagnostics.get("VDT029", "")
        pictures.append((fit, preview(binary, svg, target, fit, path)))
    old_fit, old_tiles = pictures[0]
    if preview(current, svg, "content", old_fit, path) != old_tiles:
        raise SystemExit(f"{name}: pixels changed at explicit content fit {old_fit}")
    return row, pictures


def sheet(title, headers, rows, mask):
    columns = 2 if len(rows) > 5 else 1
    height = (len(rows) + columns - 1) // columns
    image = Image.new("RGB", (columns * 566, 98 + height * 146), "#eceff1")
    draw = ImageDraw.Draw(image)
    font = ImageFont.load_default(size=20)
    draw.text((24, 14), title, "#192539", font=ImageFont.load_default(size=28))
    for i, (name, pictures) in enumerate(rows):
        col, r = divmod(i, height)
        left, top = col * 566, 94 + r * 146
        draw.line((left + 20, top, left + 546, top), "#cfd7dc")
        draw.text((left + 24, top + 62), name, "#192539", font, anchor="lm")
        for j, (fit, tiles) in enumerate(pictures):
            x = left + 205 + j * 134
            if r == 0:
                draw.text((x, 69), headers[j], "#192539", font, anchor="mm")
            image.paste(tiles[mask].resize((96, 96), Image.Resampling.LANCZOS), (x - 48, top + 10))
            draw.text((x, top + 123), f"{fit}dp", "#425267", font, anchor="mm")
    return image


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    archive = subprocess.check_output(
        ["git", "archive", "v0.7.0", "Cargo.toml", "Cargo.lock", "src"], cwd=ROOT
    )
    rows, comparisons, sparse = [], [], []
    with tempfile.TemporaryDirectory(dir=OUT) as tmp:
        with tarfile.open(fileobj=io.BytesIO(archive)) as source:
            source.extractall(tmp, filter="data")
        old = build(tmp, OUT / "baseline")
        current = build(ROOT, ROOT / "target")
        path = Path(tmp) / "preview.png"
        for name in MARKS:
            svg = HERE / "fixtures" / f"{name}.svg"
            row, pictures = evaluate(old, current, svg, path)
            rows.append(row)
            comparisons.append((name, pictures))
            if name in ("Pulse", "Pencil"):
                mid = (row["content fit"] + row["v0.7.0 fit"]) // 2
                middle = (mid, preview(current, svg, "content", mid, path))
                sparse.append((name, [pictures[1], middle, pictures[0]]))

    with (OUT / "measurements.csv").open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0].keys())
        writer.writeheader()
        writer.writerows(rows)
    for i, mask in enumerate(MASKS):
        sheet(f"Adaptive fit / {mask}", ["v0.7.0", "Content", "Guided"], comparisons, i).save(
            OUT / f"{mask}.png"
        )
    sheet("Sparse marks / circle", ["Content", "Midpoint", "v0.7.0"], sparse, 0).save(
        OUT / "sparse.png"
    )
    print(f"Checked {len(rows)} marks across {len(MASKS)} masks. See {OUT}")


if __name__ == "__main__":
    main()
