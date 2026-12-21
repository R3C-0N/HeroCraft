# HeroCraft — consignes pour les agents

Les consignes complètes sont dans CLAUDE.md : elles valent pour tous les agents.
## Worktrees git : toujours dans `.work/worktrees/`

- Tout worktree git se crée dans `.work/worktrees/<nom>` à la racine du dépôt, par exemple
  `git worktree add .work/worktrees/ma-branche ma-branche`.
- Jamais de worktree ni de copie du dépôt ailleurs : ni à côté du dépôt, ni dans un dossier
  parent, ni dans un dossier temporaire.
- `.work/` est ignoré par git (`.gitignore` du dépôt, et `~/.config/git/ignore` pour tous les dépôts).
- Un worktree qui ne sert plus se supprime avec `git worktree remove`, puis `git worktree prune`.
- La règle vaut pour tous les projets et pour tous les agents (Claude, Codex, Gemini, Copilot…).
