"""Régénère les modèles : python3 construire.py <dossier_sortie> [dossier_du_heros_original]
Le héros a besoin de heros.obj / heros.mtl / heros.png d'origine (avant retouche) dans le second dossier."""
import sys, os, importlib
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
out = sys.argv[1]; os.makedirs(out, exist_ok=True)
for name in ["tente", "feu_de_camp", "buche", "reserve_de_bois", "coffre", "couchage", "epee", "bouclier",
             "lanterne", "marmite", "sac", "champignons_luisants",
             "renard_esprit", "arbre_geant", "cercle_pierres"]:
    importlib.import_module(name).build().build().save(out)
if len(sys.argv) > 2:
    importlib.import_module("heros").build_hero(sys.argv[2], out)
