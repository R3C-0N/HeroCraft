#!/usr/bin/env python3
"""Empaquete ou extrait les découpes PNG des cinématiques au format binaire `.hcpk` v1.

Format little-endian (`HCPK` v1) :
- en-tête (12 octets) : magic `b"HCPK"`, `version: u32 = 1`, `count: u32`
- table d'index (`count` entrées triées par chemin relatif POSIX) :
  `name_len: u16`, `name: [u8; name_len]`, `offset: u64`, `length: u32`
- données PNG brutes concaténées dans le même ordre.

Par défaut, empaquete `assets/cinematics/cards/chronique-du-roi` et `genese`
vers `chronique-du-roi.hcpk` et `genese.hcpk`.
"""

from __future__ import annotations

import argparse
from pathlib import Path
import struct
import sys

MAGIC = b"HCPK"
VERSION = 1
PNG_SIG = b"\x89PNG\r\n\x1a\n"
CARDS_DIR = Path(__file__).resolve().parent.parent / "assets" / "cinematics" / "cards"
DEFAULT_PACKS = ("chronique-du-roi", "genese")


def pack_dir(src_dir: Path, out_file: Path) -> int:
    """Empaquete tous les PNG de `src_dir` dans `out_file` de façon déterministe."""
    if not src_dir.is_dir():
        raise FileNotFoundError(f"Dossier introuvable : {src_dir}")

    items: list[tuple[bytes, bytes]] = []
    for png in sorted(src_dir.rglob("*.png")):
        if png.is_file():
            rel = png.relative_to(src_dir).as_posix().encode("utf-8")
            if len(rel) > 0xFFFF:
                raise ValueError(f"Chemin trop long : {rel!r}")
            items.append((rel, png.read_bytes()))
    items.sort(key=lambda pair: pair[0])

    header_size = 12
    index_size = sum(2 + len(rel) + 8 + 4 for rel, _ in items)
    cursor = header_size + index_size

    index_buf = bytearray()
    for rel, data in items:
        index_buf += struct.pack("<H", len(rel))
        index_buf += rel
        index_buf += struct.pack("<QI", cursor, len(data))
        cursor += len(data)

    tmp = out_file.with_suffix(".hcpk.tmp")
    with tmp.open("wb") as f:
        f.write(MAGIC)
        f.write(struct.pack("<II", VERSION, len(items)))
        f.write(index_buf)
        for _, data in items:
            f.write(data)
    tmp.replace(out_file)
    return len(items)


def read_index(pack_file: Path) -> list[tuple[str, int, int]]:
    """Lit et valide la table d'index d'un fichier `.hcpk`."""
    size = pack_file.stat().st_size
    if size < 12:
        raise ValueError(f"Archive trop courte : {pack_file}")
    with pack_file.open("rb") as f:
        magic, version, count = struct.unpack("<4sII", f.read(12))
        if magic != MAGIC or version != VERSION:
            raise ValueError(f"En-tête invalide ({magic!r}, v{version}) dans {pack_file}")
        entries: list[tuple[str, int, int]] = []
        for _ in range(count):
            (name_len,) = struct.unpack("<H", f.read(2))
            name = f.read(name_len).decode("utf-8")
            offset, length = struct.unpack("<QI", f.read(12))
            if offset + length > size:
                raise ValueError(f"Entrée hors limites ({name}) dans {pack_file}")
            entries.append((name, offset, length))
        return entries


def unpack_file(pack_file: Path, dst_dir: Path) -> int:
    """Extrait les découpes d'une archive `.hcpk` vers `dst_dir`."""
    entries = read_index(pack_file)
    with pack_file.open("rb") as f:
        for name, offset, length in entries:
            target = (dst_dir / name).resolve()
            if dst_dir.resolve() not in target.parents:
                raise ValueError(f"Chemin invalide dans l'archive : {name}")
            target.parent.mkdir(parents=True, exist_ok=True)
            f.seek(offset)
            target.write_bytes(f.read(length))
    return len(entries)


def verify_pack(pack_file: Path, src_dir: Path | None = None) -> int:
    """Vérifie l'intégrité d'une archive `.hcpk` (et la compare à `src_dir` s'il existe)."""
    entries = read_index(pack_file)
    disk_files: dict[str, Path] = {}
    if src_dir is not None and src_dir.is_dir():
        disk_files = {
            p.relative_to(src_dir).as_posix(): p for p in src_dir.rglob("*.png") if p.is_file()
        }
        missing = sorted(set(disk_files) - {name for name, _, _ in entries})
        extra = sorted({name for name, _, _ in entries} - set(disk_files))
        if missing or extra:
            raise ValueError(f"Désaccord avec {src_dir}: manquants={missing[:5]}, en_trop={extra[:5]}")

    with pack_file.open("rb") as f:
        for name, offset, length in entries:
            f.seek(offset)
            payload = f.read(length)
            if len(payload) != length or not payload.startswith(PNG_SIG):
                raise ValueError(f"Payload PNG invalide pour {name} dans {pack_file}")
            if name in disk_files and payload != disk_files[name].read_bytes():
                raise ValueError(f"Contenu différent du fichier source pour {name}")
    return len(entries)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Empaqueter ou extraire les découpes `.hcpk`.")
    parser.add_argument("packs", nargs="*", default=list(DEFAULT_PACKS), help="Sous-dossiers de cards/ à traiter")
    parser.add_argument("--cards-dir", type=Path, default=CARDS_DIR, help="Dossier cards/ cible")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--unpack", action="store_true", help="Extraire chaque <nom>.hcpk vers <nom>/")
    mode.add_argument("--verify", action="store_true", help="Vérifier chaque <nom>.hcpk")
    args = parser.parse_args(argv)

    for name in args.packs:
        subdir = args.cards_dir / name
        archive = args.cards_dir / f"{name}.hcpk"
        if args.unpack:
            n = unpack_file(archive, subdir)
            print(f"[unpack] {archive.name} -> {subdir} ({n} fichiers)")
        elif args.verify:
            n = verify_pack(archive, subdir if subdir.is_dir() else None)
            print(f"[verify] {archive.name} OK ({n} fichiers)")
        else:
            n = pack_dir(subdir, archive)
            mb = archive.stat().st_size / (1024 * 1024)
            print(f"[pack] {subdir.name} -> {archive.name} ({n} fichiers, {mb:.2f} Mio)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
