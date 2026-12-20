#!/usr/bin/env bash
# Une itération du suivi de ressemblance : capture de la scène du menu, score DreamSim, et copie
# dans le dossier suivi du PC (comparateur) et dans celui du dépôt.
#   tools/similarite/iteration.sh "Nom" "Note" [--essai]
# --essai : capture et score seulement, sans rien ajouter au suivi
set -euo pipefail
cd "$(dirname "$0")/../.."
NOM="$1"; NOTE="${2:-}"; MODE="${3:-}"
SUIVI_PC="${SUIVI_PC:-C:/Users/mathi/Documents/Project/HeroCraft-similarite/tools/similarite/suivi}"
CAP="$(pwd)/tools/similarite/derniere-capture.png"
rm -f "$CAP"
"$(pwd)/tools/similarite/herocraft_client.exe" --sans-genese --scene-seule --capture-menu "$CAP" --capture-apres "${APRES:-10}" > tools/similarite/derniere-capture.log 2>&1 || true
[ -f "$CAP" ] || { echo "Pas de capture"; tail -20 tools/similarite/derniere-capture.log; exit 1; }
if [ "$MODE" = "--essai" ]; then
  python tools/similarite/similarite.py "$CAP" --nom "$NOM" --dossier "$(pwd)/tools/similarite/essai" | grep -E "ressemblance|couleurs|lumiere\""
  exit 0
fi
python tools/similarite/similarite.py "$CAP" --nom "$NOM" --note "$NOTE" --dossier "$SUIVI_PC" | grep -E "numero|ressemblance|couleurs|lumiere\""
cp "$SUIVI_PC/iterations.json" tools/similarite/suivi/iterations.json
cp -n "$SUIVI_PC"/captures/*.png tools/similarite/suivi/captures/ 2>/dev/null || true
