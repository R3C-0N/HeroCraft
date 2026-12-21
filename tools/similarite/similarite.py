#!/usr/bin/env python3
"""Ressemblance d'une capture du menu principal avec l'image de référence.

Calcule le score DreamSim (distance perçue, 0 = identique) et trois mesures simples, puis ajoute
l'itération à `iterations.json` et copie la capture à côté, pour le comparateur
(`comparateur.html`).

    pip install dreamsim pillow numpy
    python similarite.py capture.png --nom "aurores" [--note "..."] [--dossier suivi]

La référence est `suivi/reference.png` (copiée au premier lancement avec `--reference`).
Capture sans interface : lancer le jeu avec `--sans-genese --scene-seule`.
"""

import argparse
import datetime
import json
import os
import shutil
import sys

import numpy as np
from PIL import Image

TAILLE = (640, 360)


def charger(chemin):
    return Image.open(chemin).convert("RGB")


def mesures_simples(a, b):
    """Couleurs (intersection d'histogrammes TSV), répartition de la lumière (corrélation sur une
    grille 8 × 4), luminosités moyennes"""
    x = np.asarray(a.resize(TAILLE), dtype=np.float32) / 255
    y = np.asarray(b.resize(TAILLE), dtype=np.float32) / 255

    def hist(img):
        h = np.asarray(img.resize(TAILLE).convert("HSV")).reshape(-1, 3)
        hh, _ = np.histogramdd(h, bins=(12, 4, 6), range=((0, 256),) * 3)
        return (hh / hh.sum()).ravel()

    couleurs = float(np.minimum(hist(a), hist(b)).sum())
    gx = x.mean(2).reshape(4, 90, 8, 80).mean((1, 3)).ravel()
    gy = y.mean(2).reshape(4, 90, 8, 80).mean((1, 3)).ravel()
    lumiere = float(np.corrcoef(gx, gy)[0, 1])
    return {"couleurs": couleurs, "lumiere": lumiere, "luminosite_ref": float(x.mean()), "luminosite": float(y.mean())}


def modele_dreamsim(cache):
    """Charge DreamSim (ensemble DINO + CLIP + OpenCLIP). Le dépôt de DINO est lu sur GitHub par
    torch.hub ; s'il est inaccessible, le ViT est reconstruit à partir des poids déjà téléchargés."""
    import torch
    import torch.hub as hub
    from dreamsim import dreamsim

    charger_hub = hub.load

    def load(depot, nom, *args, **kwargs):
        try:
            return charger_hub(depot, nom, *args, **kwargs)
        except Exception:
            if not depot.startswith("facebookresearch/dino:") or nom != "dino_vitb16":
                raise
            from dreamsim.feature_extraction.vision_transformer import vit_base

            vit = vit_base(patch_size=16, num_classes=0)
            sd = torch.load(os.path.join(cache, "dino_vitb16_pretrain.pth"), map_location="cpu", weights_only=True)
            poids = {k[len("backbone."):]: v for k, v in sd["teacher"].items() if k.startswith("backbone.")}
            vit.load_state_dict(poids, strict=False)
            return vit

    hub.load = load
    device = "cuda" if torch.cuda.is_available() else "cpu"
    modele, pretraitement = dreamsim(pretrained=True, device=device, cache_dir=cache)
    return modele, pretraitement, device


def score_dreamsim(a, b, cache):
    import torch

    modele, pretraitement, device = modele_dreamsim(cache)
    with torch.no_grad():
        d = modele(pretraitement(a).to(device), pretraitement(b).to(device))
    return float(d.item())


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("capture", help="capture du menu (PNG)")
    p.add_argument("--nom", required=True, help="nom court de l'itération")
    p.add_argument("--note", default="", help="ce qui a changé")
    p.add_argument("--dossier", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "suivi"))
    p.add_argument("--reference", help="image de référence (copiée dans le dossier au premier lancement)")
    p.add_argument("--cache", default=os.path.expanduser("~/.cache/dreamsim"), help="dossier des modèles DreamSim (~1,5 Go)")
    p.add_argument("--sans-dreamsim", action="store_true", help="mesures simples seulement")
    args = p.parse_args()

    os.makedirs(os.path.join(args.dossier, "captures"), exist_ok=True)
    ref_chemin = os.path.join(args.dossier, "reference.png")
    if args.reference:
        charger(args.reference).save(ref_chemin)
    if not os.path.exists(ref_chemin):
        sys.exit("Pas de référence : relancer avec --reference image.png")

    ref, cap = charger(ref_chemin), charger(args.capture)
    resultat = mesures_simples(ref, cap)
    if not args.sans_dreamsim:
        os.makedirs(args.cache, exist_ok=True)
        dist = score_dreamsim(ref, cap, args.cache)
        resultat["dreamsim"] = dist
        # Ressemblance en % : 1 − distance (la distance DreamSim reste en pratique entre 0 et 1)
        resultat["ressemblance"] = max(0.0, 1.0 - dist)

    json_chemin = os.path.join(args.dossier, "iterations.json")
    data = {"reference": "reference.png", "iterations": []}
    if os.path.exists(json_chemin):
        with open(json_chemin, encoding="utf-8") as f:
            data = json.load(f)
    numero = len(data["iterations"]) + 1
    image = f"captures/{numero:03d}-{''.join(c if c.isalnum() else '-' for c in args.nom.lower())}.png"
    shutil.copyfile(args.capture, os.path.join(args.dossier, image))
    data["iterations"].append({
        "numero": numero,
        "nom": args.nom,
        "note": args.note,
        "date": datetime.datetime.now().isoformat(timespec="seconds"),
        "image": image,
        "mesures": resultat,
    })
    with open(json_chemin, "w", encoding="utf-8") as f:
        json.dump(data, f, ensure_ascii=False, indent=2)
    print(json.dumps(data["iterations"][-1], ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
