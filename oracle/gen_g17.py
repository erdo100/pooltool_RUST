"""Reference data of the image file formats (package G17) -> fixtures/gui/g17/.

Every file is written by pooltool's own classes (``pooltool.ani.image.io`` and
``pooltool.ani.image.utils``), so the Rust readers are tested against files that
Python produced, and the Rust writers are tested by reading their output back
here (``--verify``).

    .\\oracle\\run.ps1 oracle\\gen_g17.py                         write the fixtures
    .\\oracle\\run.ps1 oracle\\gen_g17.py --verify <dir>          read the files that the Rust
                                                                 test wrote into <dir> with
                                                                 pooltool and compare them

Files written to ``fixtures/gui/g17/`` (binary files are normalised so that two
runs give identical bytes: zip timestamps and the gzip mtime are fixed, which
changes no content):

* ``cases.json``   the manifest: for every file its kind, the source array (what
                   was saved), the array pooltool reads back from it, and for GIFs
                   the raw frame delays, the loop extension and the decoded frames
* ``rgb.zip`` ``rgba.zip`` ``gray.zip`` ``jpg.zip``   ``ImageZip(...).save``
* ``dir_png/``     ``ImageZip(compress=False)``: a directory of PNGs
* ``decoys.zip``   hand made: entries that the file name pattern must skip
* ``rgb.npy`` ``rgb.gz`` ``rgb.h5``   ``NpyImages``, ``GzipArrayImages``, ``HDF5Images``
* ``gif_*.gif``    ``pooltool.ani.image.utils.gif``
"""

from __future__ import annotations

import argparse
import gzip
import io
import shutil
import sys
import tempfile
import zipfile
from pathlib import Path
from typing import Any

import common as c
import numpy as np
from PIL import Image, ImageSequence

from pooltool.ani.image.io import GzipArrayImages, HDF5Images, ImageZip, NpyImages
from pooltool.ani.image.utils import gif, img2array, path2imgarray, rgb2gray

SUB = ("gui", "g17")
DATE = (2020, 1, 1, 0, 0, 0)


# --------------------------------------------------------------------------------------
# Source images
# --------------------------------------------------------------------------------------


def smooth_stack(name: str, n: int, h: int, w: int, ch: int | None) -> np.ndarray:
    """Gradients plus a little noise, one frame moves relative to the previous one."""
    rng = c.rng_for(name)
    yy, xx = np.mgrid[0:h, 0:w]
    frames = []
    for i in range(n):
        base = 90 + 60 * np.sin((xx + 3 * i) / 5.0) + 50 * np.cos((yy - 2 * i) / 4.0)
        bands = 1 if ch is None else ch
        chans = []
        for b in range(bands):
            chans.append(base * (0.6 + 0.2 * b) + rng.integers(0, 6, size=(h, w)))
        a = np.stack(chans, axis=-1)
        if ch is None:
            a = a[..., 0]
        frames.append(np.clip(a, 0, 255).astype(np.uint8))
    return np.stack(frames)


def flat_frames(n: int, h: int, w: int, repeat_second: bool) -> list[np.ndarray]:
    """Few flat colours: a GIF palette holds them exactly."""
    palette = np.array([[255, 0, 0], [0, 128, 255], [250, 250, 20], [20, 20, 20]], dtype=np.uint8)
    frames = []
    for i in range(n):
        f = np.zeros((h, w, 3), dtype=np.uint8)
        f[:] = palette[3]
        x0 = 2 + 3 * i
        f[3 : h - 3, x0 : x0 + 6] = palette[i % 3]
        f[h - 6 : h - 2, 1:5] = palette[(i + 1) % 3]
        frames.append(f)
    if repeat_second:
        frames.insert(2, frames[1].copy())
    return frames


def lst(a: np.ndarray) -> dict[str, Any]:
    return {"shape": list(a.shape), "data": a.reshape(-1).tolist()}


def normalise_zip(path: Path) -> None:
    """Rewrite a zip with fixed timestamps and sorted entries (content unchanged)."""
    with zipfile.ZipFile(path) as zf:
        items = [(n, zf.read(n)) for n in sorted(zf.namelist())]
    with zipfile.ZipFile(path, "w") as out:
        for name, data in items:
            info = zipfile.ZipInfo(name, DATE)
            info.compress_type = zipfile.ZIP_STORED
            out.writestr(info, data)


def normalise_gzip(path: Path) -> None:
    b = bytearray(path.read_bytes())
    b[4:8] = b"\0\0\0\0"
    path.write_bytes(bytes(b))


def gif_raw(path: Path) -> dict[str, Any]:
    """Frame delays (centiseconds), loop extension and decoded frames of a GIF."""
    data = path.read_bytes()
    delays = []
    i = 0
    while True:
        i = data.find(b"\x21\xf9\x04", i)
        if i < 0:
            break
        delays.append(int.from_bytes(data[i + 4 : i + 6], "little"))
        i += 3
    loop_ext = data.find(b"NETSCAPE2.0")
    loop = None if loop_ext < 0 else int.from_bytes(data[loop_ext + 13 + 1 : loop_ext + 13 + 3], "little")
    frames = []
    with Image.open(path) as im:
        for fr in ImageSequence.Iterator(im):
            frames.append(lst(np.asarray(fr.convert("RGB"))))
    return {"delays_cs": delays, "loop": loop, "frames": frames}


# --------------------------------------------------------------------------------------
# generate
# --------------------------------------------------------------------------------------


def generate(out: Path) -> None:
    dest = out.joinpath(*SUB)
    if dest.exists():
        shutil.rmtree(dest)
    dest.mkdir(parents=True)
    cases: list[dict[str, Any]] = []

    rgb = smooth_stack("g17_rgb", 5, 16, 24, 3)
    rgba = smooth_stack("g17_rgba", 3, 9, 11, 4)
    gray = smooth_stack("g17_gray", 4, 9, 7, None)
    jpg_src = smooth_stack("g17_jpg", 3, 16, 16, 3)

    # ImageZip, compress=True
    for name, arr, ext in (
        ("rgb.zip", rgb, "png"),
        ("rgba.zip", rgba, "png"),
        ("gray.zip", gray, "png"),
        ("jpg.zip", jpg_src, "jpg"),
    ):
        path = dest / name
        ImageZip(path, ext).save(arr)
        normalise_zip(path)
        back = ImageZip.read(path)
        cases.append({"file": name, "kind": "zip", "ext": ext, "source": lst(arr), "read": lst(back)})
        with zipfile.ZipFile(path) as zf:
            cases[-1]["entries"] = sorted(zf.namelist())

    # ImageZip, compress=False (a directory), custom prefix
    d = dest / "dir_png"
    zipper = ImageZip(d, "png", prefix="frame", compress=False)
    zipper.save(rgb)
    cases.append(
        {
            "file": "dir_png",
            "kind": "dir",
            "ext": "png",
            "prefix": "frame",
            "source": lst(rgb),
            "read": lst(ImageZip.read(d)),
            "entries": sorted(p.name for p in d.iterdir()),
        }
    )

    # Entries the pattern ".*_[0-9]{6,6}\.(png|jpg)" (re.match, anchored at the start only) skips
    decoys = dest / "decoys.zip"
    keep = rgb[:3]
    names = ["shot_000002.png", "readme.txt", "shot_00001.png", "shot_000000.png", "x_000001.PNG", "shot_000001.png", "sub/shot_000003.png"]
    with zipfile.ZipFile(decoys, "w") as zf:
        for nm in names:
            if nm == "readme.txt":
                data = b"not an image"
            elif nm in ("shot_00001.png", "x_000001.PNG"):
                data = b"junk"
            else:
                idx = {"shot_000000.png": 0, "shot_000001.png": 1, "shot_000002.png": 2, "sub/shot_000003.png": 0}[nm]
                buf = io.BytesIO()
                Image.fromarray(keep[idx]).save(buf, format="PNG")
                data = buf.getvalue()
            zf.writestr(zipfile.ZipInfo(nm, DATE), data)
    cases.append({"file": "decoys.zip", "kind": "zip_read_only", "read": lst(ImageZip.read(decoys)), "entries": sorted(names)})

    # NpyImages, GzipArrayImages, HDF5Images
    p = dest / "rgb.npy"
    NpyImages(p).save(rgb)
    cases.append({"file": "rgb.npy", "kind": "npy", "source": lst(rgb), "read": lst(NpyImages.read(p))})
    gp = dest / "gray.npy"
    NpyImages(gp).save(gray)
    cases.append({"file": "gray.npy", "kind": "npy", "source": lst(gray), "read": lst(NpyImages.read(gp))})

    p = dest / "rgb.gz"
    GzipArrayImages(p).save(rgb)
    normalise_gzip(p)
    cases.append({"file": "rgb.gz", "kind": "gzip", "source": lst(rgb), "read": lst(GzipArrayImages.read(p))})

    p = dest / "rgb.h5"
    HDF5Images(p).save(rgb)
    cases.append({"file": "rgb.h5", "kind": "hdf5", "source": lst(rgb), "read": lst(HDF5Images.read(p))})
    p = dest / "rgba.h5"
    HDF5Images(p).save(rgba)
    cases.append({"file": "rgba.h5", "kind": "hdf5", "source": lst(rgba), "read": lst(HDF5Images.read(p))})
    p = dest / "gray.h5"
    HDF5Images(p).save(gray)
    cases.append({"file": "gray.h5", "kind": "hdf5", "source": lst(gray), "read": lst(HDF5Images.read(p))})
    # a larger stack so the data is not a few hundred bytes
    big = smooth_stack("g17_big", 6, 40, 52, 3)
    p = dest / "big.h5"
    HDF5Images(p).save(big)
    cases.append({"file": "big.h5", "kind": "hdf5", "source": lst(big), "read": lst(HDF5Images.read(p))})

    # utils: rgb2gray, img2array
    # quirk: despite its docstring ("or image stack") a stack of images raises TypeError in Pillow
    try:
        rgb2gray(rgb[:2])
        raise AssertionError("rgb2gray accepted a stack")
    except TypeError:
        cases.append({"file": None, "kind": "rgb2gray_stack_error", "source": lst(rgb[:2]), "error": "TypeError"})
    cases.append({"file": None, "kind": "rgb2gray_single", "source": lst(rgb[0]), "read": lst(rgb2gray(rgb[0]))})

    # gif(): paths of PNGs
    with tempfile.TemporaryDirectory() as td:
        tdp = Path(td)
        for gname, frames, fps in (
            ("gif_flat_30.gif", flat_frames(4, 16, 28, False), 30.0),
            ("gif_dup_7p5.gif", flat_frames(4, 16, 28, True), 7.5),
            ("gif_smooth_10.gif", [f for f in smooth_stack("g17_gif", 3, 20, 24, 3)], 10.0),
            ("gif_single.gif", flat_frames(1, 16, 28, False), 24.0),
        ):
            paths = []
            for i, f in enumerate(frames):
                pth = tdp / f"{gname}_{i}.png"
                Image.fromarray(f).save(pth)
                paths.append(pth)
            outp = dest / gname
            assert gif(paths, outp, fps) == outp
            cases.append(
                {
                    "file": gname,
                    "kind": "gif",
                    "fps": fps,
                    "sources": [lst(f) for f in frames],
                    "gif": gif_raw(outp),
                    "exact": gname != "gif_smooth_10.gif",
                }
            )
        # img2array / path2imgarray on the three PNG modes
        for mname, arr in (("rgb", rgb[0]), ("rgba", rgba[0]), ("gray", gray[0])):
            pth = tdp / f"m_{mname}.png"
            Image.fromarray(arr).save(pth)
            cases.append({"file": None, "kind": "path2imgarray", "mode": mname, "source": lst(arr), "read": lst(path2imgarray(pth))})

    c.write_json(dest / "cases.json", {"meta": {"note": "ani.image.io / utils reference files"}, "cases": cases})
    c.say(f"g17: {len(cases)} cases -> {dest}")


# --------------------------------------------------------------------------------------
# verify: files written by Rust, read by pooltool
# --------------------------------------------------------------------------------------


def verify(rust_dir: Path) -> int:
    manifest = c.json.loads((Path(__file__).resolve().parent.parent / "fixtures" / "gui" / "g17" / "cases.json").read_text("utf-8"))
    failures = 0
    for case in manifest["cases"]:
        kind = case["kind"]
        if kind not in ("zip", "dir", "npy", "gzip", "hdf5", "gif"):
            continue
        f = rust_dir / case["file"]
        if not f.exists():
            print(f"MISSING {f}")
            failures += 1
            continue
        try:
            if kind in ("zip", "dir"):
                got = ImageZip.read(f)
            elif kind == "npy":
                got = NpyImages.read(f)
            elif kind == "gzip":
                got = GzipArrayImages.read(f)
            elif kind == "hdf5":
                got = HDF5Images.read(f)
            else:
                with Image.open(f) as im:
                    got = np.stack([np.asarray(fr.convert("RGB")) for fr in ImageSequence.Iterator(im)])
                want = np.stack([np.array(fr["data"], dtype=np.uint8).reshape(fr["shape"]) for fr in case["gif"]["frames"]])
                ok = got.shape == want.shape and (case["exact"] is False or np.array_equal(got, want))
                print(("ok   " if ok else "FAIL ") + case["file"], got.shape)
                failures += 0 if ok else 1
                continue
        except Exception as e:  # noqa: BLE001
            print(f"FAIL {case['file']}: {type(e).__name__}: {e}")
            failures += 1
            continue
        src = np.array(case["source"]["data"], dtype=np.uint8).reshape(case["source"]["shape"])
        if kind == "gzip":
            src = src.reshape(-1)  # the gzip file holds no shape
        if case.get("ext") == "jpg":
            ok = got.shape == src.shape and int(np.abs(got.astype(int) - src.astype(int)).max()) <= 24
        else:
            ok = got.shape == src.shape and np.array_equal(got, src)
        print(("ok   " if ok else "FAIL ") + case["file"], got.shape)
        failures += 0 if ok else 1
    return failures


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--verify", type=Path, default=None)
    ap.add_argument("--out", type=Path, default=Path(__file__).resolve().parent.parent / "fixtures")
    a = ap.parse_args()
    if a.verify is not None:
        sys.exit(1 if verify(a.verify) else 0)
    generate(a.out)
