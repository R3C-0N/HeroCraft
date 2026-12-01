#!/usr/bin/env python3
"""Compare deux dossiers de captures PNG pour détecter les régressions visuelles.

Utilise Pillow (`PIL`) s'il est installé, sinon décode/encode le format PNG en
pur Python (bibliothèque standard uniquement : `struct` + `zlib`).

Exemples :
  python tools/comparer_captures.py captures_ref captures_actuelles
  python tools/comparer_captures.py captures_ref captures_actuelles --diff-dir target/diffs --max-diff-pct 0.5
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
from pathlib import Path
import struct
import sys
import zlib

PNG_SIG = b"\x89PNG\r\n\x1a\n"

try:
    from PIL import Image as _PilImage  # type: ignore
except ImportError:
    _PilImage = None


@dataclass
class ImageRgba:
    width: int
    height: int
    pixels: bytes  # w * h * 4 octets RGBA8


@dataclass
class ImageDiff:
    name: str
    width: int
    height: int
    mae: float
    max_delta: int
    diff_pixels: int
    total_pixels: int
    diff_rgba: bytes | None = None

    @property
    def diff_pct(self) -> float:
        return (100.0 * self.diff_pixels / self.total_pixels) if self.total_pixels else 0.0


def _paeth(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    return b if pb <= pc else c


def _unfilter_scanlines(raw: bytes, w: int, h: int, bpp: int, stride: int) -> bytes:
    out = bytearray(h * stride)
    pos = 0
    for y in range(h):
        ftype = raw[pos]
        pos += 1
        row_out = y * stride
        prev_out = (y - 1) * stride
        for x in range(stride):
            v = raw[pos + x]
            a = out[row_out + x - bpp] if x >= bpp else 0
            b = out[prev_out + x] if y > 0 else 0
            c = out[prev_out + x - bpp] if (y > 0 and x >= bpp) else 0
            if ftype == 0:
                recon = v
            elif ftype == 1:
                recon = (v + a) & 0xFF
            elif ftype == 2:
                recon = (v + b) & 0xFF
            elif ftype == 3:
                recon = (v + ((a + b) >> 1)) & 0xFF
            elif ftype == 4:
                recon = (v + _paeth(a, b, c)) & 0xFF
            else:
                raise ValueError(f"Filtre PNG inconnu : {ftype}")
            out[row_out + x] = recon
        pos += stride
    return bytes(out)


def load_png_rgba(path: Path) -> ImageRgba:
    """Charge un PNG en RGBA 8 bits/canal."""
    if _PilImage is not None:
        with _PilImage.open(path) as img:
            rgba = img.convert("RGBA")
            return ImageRgba(rgba.width, rgba.height, rgba.tobytes())

    data = path.read_bytes()
    if not data.startswith(PNG_SIG):
        raise ValueError(f"Signature PNG invalide : {path}")
    pos = 8
    width = height = bit_depth = color_type = interlace = 0
    idat = bytearray()
    palette: list[tuple[int, int, int]] = []
    trns = b""

    while pos + 8 <= len(data):
        length, ctype = struct.unpack(">I4s", data[pos : pos + 8])
        pos += 8
        chunk = data[pos : pos + length]
        pos += length + 4  # payload + CRC32
        if ctype == b"IHDR":
            width, height, bit_depth, color_type, _comp, _filt, interlace = struct.unpack(">IIBBBBB", chunk)
        elif ctype == b"PLTE":
            palette = [(chunk[i], chunk[i + 1], chunk[i + 2]) for i in range(0, len(chunk), 3)]
        elif ctype == b"tRNS":
            trns = chunk
        elif ctype == b"IDAT":
            idat.extend(chunk)
        elif ctype == b"IEND":
            break

    if interlace != 0:
        raise ValueError(f"PNG entrelacé non géré sans Pillow : {path}")
    if bit_depth not in (8, 16):
        raise ValueError(f"Profondeur PNG {bit_depth} non gérée sans Pillow : {path}")

    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}.get(color_type)
    if channels is None:
        raise ValueError(f"Type couleur PNG inconnu ({color_type}) : {path}")

    bpp = channels * (bit_depth // 8)
    stride = width * bpp
    raw = zlib.decompress(bytes(idat))
    scan = _unfilter_scanlines(raw, width, height, bpp, stride)

    out = bytearray(width * height * 4)
    step = bit_depth // 8
    dst = 0
    for y in range(height):
        row = y * stride
        for x in range(width):
            i = row + x * bpp
            if color_type == 6:
                out[dst : dst + 4] = (scan[i], scan[i + step], scan[i + 2 * step], scan[i + 3 * step])
            elif color_type == 2:
                out[dst : dst + 4] = (scan[i], scan[i + step], scan[i + 2 * step], 255)
            elif color_type == 0:
                g = scan[i]
                out[dst : dst + 4] = (g, g, g, 255)
            elif color_type == 4:
                g, a = scan[i], scan[i + step]
                out[dst : dst + 4] = (g, g, g, a)
            elif color_type == 3:
                idx = scan[i]
                r, g, b = palette[idx]
                a = trns[idx] if idx < len(trns) else 255
                out[dst : dst + 4] = (r, g, b, a)
            dst += 4
    return ImageRgba(width, height, bytes(out))


def save_png_rgba(path: Path, width: int, height: int, rgba: bytes) -> None:
    """Écrit un PNG RGBA 8 bits sans dépendance externe."""
    path.parent.mkdir(parents=True, exist_ok=True)
    if _PilImage is not None:
        _PilImage.frombytes("RGBA", (width, height), rgba).save(path)
        return

    def chunk(ctype: bytes, payload: bytes) -> bytes:
        crc = zlib.crc32(ctype + payload) & 0xFFFFFFFF
        return struct.pack(">I", len(payload)) + ctype + payload + struct.pack(">I", crc)

    stride = width * 4
    raw = bytearray()
    for y in range(height):
        raw.append(0)  # filtre None
        raw.extend(rgba[y * stride : (y + 1) * stride])
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(raw), level=6)
    path.write_bytes(PNG_SIG + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b""))


def compare_images(name: str, ref: ImageRgba, cur: ImageRgba, channel_tol: int, keep_diff: bool) -> ImageDiff:
    if (ref.width, ref.height) != (cur.width, cur.height):
        raise ValueError(f"{name} : dimensions différentes ({ref.width}x{ref.height} vs {cur.width}x{cur.height})")
    a, b = ref.pixels, cur.pixels
    n_pix = ref.width * ref.height
    if a == b:
        return ImageDiff(
            name=name,
            width=ref.width,
            height=ref.height,
            mae=0.0,
            max_delta=0,
            diff_pixels=0,
            total_pixels=n_pix,
        )
    total_err = 0
    max_delta = 0
    diff_pixels = 0
    diff_out = bytearray(len(a)) if keep_diff else None

    for idx in range(0, len(a), 4):
        dr = abs(a[idx] - b[idx])
        dg = abs(a[idx + 1] - b[idx + 1])
        db = abs(a[idx + 2] - b[idx + 2])
        da = abs(a[idx + 3] - b[idx + 3])
        m = max(dr, dg, db, da)
        total_err += dr + dg + db + da
        if m > max_delta:
            max_delta = m
        if m > channel_tol:
            diff_pixels += 1
            if diff_out is not None:
                amp = min(255, m * 4)
                diff_out[idx : idx + 4] = (255, 255 - amp, 0, 255)
        elif diff_out is not None:
            # Fond assourdi pour localiser le défaut dans l'image
            diff_out[idx : idx + 4] = (b[idx] // 4, b[idx + 1] // 4, b[idx + 2] // 4, 255)

    mae = total_err / (n_pix * 4) if n_pix else 0.0
    return ImageDiff(
        name=name,
        width=ref.width,
        height=ref.height,
        mae=mae,
        max_delta=max_delta,
        diff_pixels=diff_pixels,
        total_pixels=n_pix,
        diff_rgba=bytes(diff_out) if diff_out is not None else None,
    )


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Compare deux dossiers de captures PNG.")
    parser.add_argument("reference", type=Path, help="Dossier des captures de référence")
    parser.add_argument("candidate", type=Path, help="Dossier des captures à vérifier")
    parser.add_argument("--diff-dir", type=Path, default=None, help="Écrit une image diff pour chaque écart")
    parser.add_argument("--channel-tol", type=int, default=2, help="Tolérance par canal RGB/A (0..255)")
    parser.add_argument("--max-diff-pct", type=float, default=0.5, help="Pourcentage maximal de pixels différents")
    parser.add_argument("--max-mae", type=float, default=2.0, help="Erreur absolue moyenne maximale (0..255)")
    args = parser.parse_args(argv)

    if not args.reference.is_dir() or not args.candidate.is_dir():
        print("Les deux chemins doivent être des dossiers existants.", file=sys.stderr)
        return 2

    ref_files = {p.relative_to(args.reference).as_posix(): p for p in sorted(args.reference.rglob("*.png"))}
    cur_files = {p.relative_to(args.candidate).as_posix(): p for p in sorted(args.candidate.rglob("*.png"))}
    if not ref_files:
        print(f"Aucune capture PNG trouvée dans {args.reference}", file=sys.stderr)
        return 2

    failures = 0
    for missing in sorted(set(ref_files) - set(cur_files)):
        print(f"[MANQUANT] {missing}")
        failures += 1
    for extra in sorted(set(cur_files) - set(ref_files)):
        print(f"[NOUVEAU]  {extra}")

    for name in sorted(set(ref_files) & set(cur_files)):
        try:
            ref_p, cur_p = ref_files[name], cur_files[name]
            if ref_p.read_bytes() == cur_p.read_bytes():
                # Lecture de l'en-tête IHDR uniquement pour afficher les dimensions sans décompresser IDAT
                hdr = ref_p.read_bytes()[:24]
                w, h = struct.unpack(">II", hdr[16:24]) if len(hdr) >= 24 else (0, 0)
                diff = ImageDiff(name=name, width=w, height=h, mae=0.0, max_delta=0, diff_pixels=0, total_pixels=w * h)
            else:
                diff = compare_images(
                    name,
                    load_png_rgba(ref_p),
                    load_png_rgba(cur_p),
                    args.channel_tol,
                    args.diff_dir is not None,
                )
        except ValueError as err:
            print(f"[ERREUR]   {err}")
            failures += 1
            continue

        bad = diff.diff_pct > args.max_diff_pct or diff.mae > args.max_mae
        tag = "[ÉCART]" if bad else "[OK]"
        print(
            f"{tag:10s} {name:45s} {diff.width}x{diff.height}  "
            f"MAE={diff.mae:.3f}  max={diff.max_delta:3d}  diff={diff.diff_pct:.3f}%"
        )
        if bad:
            failures += 1
            if args.diff_dir is not None and diff.diff_rgba is not None:
                save_png_rgba(args.diff_dir / name, diff.width, diff.height, diff.diff_rgba)

    print(f"Résumé : {len(ref_files)} référence(s), {failures} anomalie(s).")
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
