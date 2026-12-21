# HeroCraft — consignes pour les agents

## Rendu : tout ce qui est dessiné doit rester fixe dans le monde

Le même défaut est revenu trois fois : la Lune, les étoiles, puis les ronds de pluie dans les
flaques tremblaient ou glissaient dès que la caméra bougeait. Deux causes à éviter :

1. **La précision.** `inv_view_proj` et les positions absolues en f32 sont mal conditionnées
   (plan proche à 0,01, caméra à des centaines de milliers d'unités du centre de la planète).
   - Pour une direction de ciel : la tirer des lignes de `view_proj` (la rotation seule), comme
     `sky_ray` dans `sky_shader.wgsl`.
   - Pour un détail fin au sol : partir de la position relative à la caméra, plus une origine
     calculée en f64 côté CPU (`ground_uv` dans `common.wgsl`).
2. **Un repère qui suit la caméra.** Un repère tangent ou des UV tirés de la verticale de la
   caméra (`normalize(camera_pos)`) se déplacent avec le joueur, et le motif glisse avec lui.
   Le repère doit être fixe dans le monde : `ground_axes` (common.wgsl et renderer.rs) prend
   les axes du monde de la face du cube où se trouve le joueur.

Pour tout nouvel effet (ciel, nuages, eau, météo, textures), vérifier que ses coordonnées ne
dépendent ni de la position ni de l'orientation de la caméra. Ajouter un test qui montre qu'un
point fixe du monde garde ses coordonnées quand la caméra bouge (voir
`test_ground_uv_stays_fixed_in_the_world_when_the_camera_moves`).

## Worktrees git : toujours dans `.work/worktrees/`

- Tout worktree git se crée dans `.work/worktrees/<nom>` à la racine du dépôt, par exemple
  `git worktree add .work/worktrees/ma-branche ma-branche`.
- Jamais de worktree ni de copie du dépôt ailleurs : ni à côté du dépôt, ni dans un dossier
  parent, ni dans un dossier temporaire.
- `.work/` est ignoré par git (`.gitignore` du dépôt, et `~/.config/git/ignore` pour tous les dépôts).
- Un worktree qui ne sert plus se supprime avec `git worktree remove`, puis `git worktree prune`.
- La règle vaut pour tous les projets et pour tous les agents (Claude, Codex, Gemini, Copilot…).
