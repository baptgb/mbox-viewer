# Mbox Viewer — notes projet (lues par tous les agents)

Application desktop (macOS + Windows) : ouvre des fichiers `.mbox`, indexe les emails
(tantivy) et offre une recherche façon Gmail. Stack : **Tauri 2 + Rust** (backend,
`src-tauri/`) et **React 19 + TypeScript + Vite** (frontend, `src/`).

Spécification : `docs/superpowers/specs/2026-12-01-mbox-viewer-design.md`.
Contrats d'interface (types Rust/TS, commandes Tauri, événements) : `docs/contracts.md`.
**Les contrats font foi.** Si un contrat doit changer, modifie le fichier de contrat ET
tous les usages, et signale-le explicitement dans ton rapport final.

## Environnement (obligatoire dans chaque shell)

Rust est installé via Homebrew (`rustup`, keg-only) ; il n'est PAS dans le PATH par défaut.
Commence chaque commande shell qui touche à cargo/rustc/tauri par :

```sh
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:/opt/homebrew/opt/llvm/bin:$PATH"
```

- Rust 1.100 stable, cibles installées : `aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-pc-windows-msvc`.
- Node 22 / npm 11. Dépendances déjà installées (`npm install` fait).
- `cargo-xwin` installé (compilation croisée Windows). NSIS + LLVM via brew.
- Sources des crates : `~/.cargo/registry/src/*/<crate>-<version>/` — **lis la source ou la doc
  de la version exacte résolue dans `Cargo.lock` plutôt que de deviner une API** (tantivy 0.27,
  mail-parser 1.0, tauri 2.x changent souvent).

## Commandes

| Quoi | Commande (depuis la racine) |
|---|---|
| Tests Rust | `cd src-tauri && cargo test` |
| Un seul test | `cd src-tauri && cargo test <nom> -- --nocapture` |
| Check rapide | `cd src-tauri && cargo check` |
| Lint Rust | `cd src-tauri && cargo clippy -- -D warnings` |
| Typecheck TS | `npx tsc --noEmit` |
| Tests front | `npx vitest run` |
| Build front | `npm run build` |
| App en dev | `npm run tauri dev` |
| Build macOS | `npm run tauri build -- --target universal-apple-darwin` |
| Build Windows (depuis macOS) | `npm run tauri build -- --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis` |

Le dossier `target/` de cargo est partagé : plusieurs `cargo` en parallèle se mettent en
file d'attente (verrou), c'est normal — ne lance pas `cargo clean`.

## Conventions

- Rust : `thiserror` pour les erreurs (`crate::error::AppError`), pas de `unwrap()` hors tests,
  pas de `panic!` sur des données issues d'un fichier mbox (un mbox corrompu ne doit jamais
  faire planter l'app : on dégrade, on compte l'erreur, on continue).
- Toute logique métier est testée (`#[cfg(test)]` ou `src-tauri/tests/`), fixtures dans
  `src-tauri/tests/fixtures/`. TDD : écris le test qui échoue avant l'implémentation.
- Frontend : composants fonctionnels, état global via `zustand` (`src/store.ts`), accès au
  backend uniquement via `src/api/` (jamais `invoke` directement dans un composant). Le mode
  mock (`src/api/mock.ts`) doit rester fonctionnel : il sert au dev navigateur et aux tests E2E.
- UI : textes via `src/i18n.ts` (fr + en), jamais de chaîne UI en dur dans les composants.
- Pas de dépendance ajoutée sans l'indiquer dans le rapport final (Cargo.toml / package.json
  sont partagés entre agents : modifie-les de façon minimale et additive).
- Ne touche qu'aux fichiers de ton périmètre. Si tu dois modifier un fichier hors périmètre
  (ex. `lib.rs`, `Cargo.toml`), dis-le dans ton rapport.
- Rapports/communication en français, identifiants de code en anglais.
