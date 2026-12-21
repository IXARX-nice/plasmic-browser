# AGENTS.md — Plazm Browser

Ce fichier est le **contrat de travail** du projet. Il doit rester vrai.
Toute modification du code, de la structure ou du périmètre **doit** mettre à jour
ce fichier dans le même lot de changements (voir §2).

---

## 1. Mission et état

Construire un navigateur de tous les jours, rapide et sobre en RAM, pour
**Windows (`setup.exe`)** et **Linux (Flatpak)**, avec une ergonomie inspirée de
Safari. Nom du produit : **Plazm Browser** (ex-Plasma Web / Plasma Web Spike).
Dépôt : `https://github.com/IXARX-nice/plasmic-browser` (slug GitHub existant ; le
renommer en `plazm-browser` depuis les réglages GitHub redirigera automatiquement).

**État actuel : Phase 1 — premier produit fonctionnel (v0.2.2, 2026-12-20).**
Le spike Windows a rendu un **GO conditionnel** (voir `docs/SPIKE-RESULTS.md`) et le
produit existe dans `src-tauri/` : onglets multi-webviews, barre d'adresse avec
suggestions (historique + favoris), historique, favoris, zoom, plein écran,
raccourcis clavier (chrome + contenu via titre médié par Rust), 15 thèmes, assistant
de premier démarrage animé (« Merci d'avoir choisi Plazm Browser »), 11 langues
(en, fr, ru, it, es, de, pt, pl, tr, zh, ja), maximisation corrigée (relayout sur
`Resized`/`ScaleFactorChanged`) et mises à jour OTA (manifeste JSON signé Ed25519
+ SHA-256 de l'installateur ; dépôt public, clé privée hors dépôt).
Le chrome est du HTML/CSS/JS natif sans étape de build (ADR-012) : Node.js n'est
plus requis pour compiler. Le plan v0.5 est livré dans la release **v0.2.0**
(2026-12-19) : favicons réels + réordonnancement des onglets + mode d'affichage,
liens `target="_blank"` en onglet adjacent, acceptation explicite des
téléchargements + règles, page nouvel onglet à widgets (grille libre) ou URL,
suggestions de recherche en direct, permissions par origine, refonte visuelle
Safari CSS (ADR-015). Compléments v0.2.1 : suggestions du nouvel onglet au premier
plan, plein écran réel (chrome masqué, contenu plein écran, F11/Échap), raccourcis
du nouvel onglet limités à Google par défaut avec ajout/édition/suppression et
« Ajouter ce site aux raccourcis » depuis le menu ⋯ (overlay). Compléments v0.2.2 :
traduction complète et vérifiée des 11 langues (chrome, panneaux, toasts, erreurs) ;
la page « Nouvel onglet » suit désormais la langue de l'application (et non celle du
système) et se met à jour à chaud via `settings:changed`. **Refonte visuelle
Material 3 / Google Workspace (ADR-016, 2026-12-20)** : jetons de design tokens
(`--bg #F8FAFD`, `--panel #FFFFFF`, `--field #EDF2FA`, accent `#0B57D0`, états
`#D3E3FD`/`#041E49`, statuts vert/ambre/rouge, rayons 8/12/16/24/28/pilule,
élévations M3) appliqués aux 15 thèmes, chrome 92 px (onglets 40 px en pilule +
barre d'outils 52 px avec marque, omnibox pilule, pastille de sécurité, avatar
profil), snackbar `#303030` en bas à gauche, panneaux en feuilles radius 28,
formulaires outlined, menu ⋯ étroit, onboarding en carte centrée 560 px avec
barre d'étape, champs d'aide traduits et engagement de confidentialité, page
« Nouvel onglet » en cartes blanches radius 24 (recherche pilule, widgets,
modales/panneaux M3, barres de défilement discrètes). Restent à faire : SQLite/FTS5, blocage de publicités,
suspendre/restaurer les onglets, Linux/Flatpak, signature des artefacts,
Mica natif, WebUSB, pause/reprise des téléchargements.

Documents de référence, par ordre d'autorité :
1. `AGENTS.md` (règles de travail, invariants)
2. `docs/PLAN.md` (périmètre, phases, budgets)
3. `docs/DECISIONS.md` (ADR)
4. `docs/RESEARCH.md` (faits sourcés)

En cas de contradiction, on corrige les documents avant d'écrire du code.

---

## 2. Règle de mise à jour (impérative)

À **chaque** changement, dans le même commit :

1. Ajouter une ligne en fin de §11 (Journal) :
   `| AAAA-MM-JJ | résumé court | fichiers touchés | tests exécutés | impact perf |`
2. Si le changement touche l'architecture, le périmètre ou une décision :
   mettre à jour l'ADR concerné dans `docs/DECISIONS.md` (statut + conséquences).
3. Si une mesure de performance change : mettre à jour le tableau des budgets
   (`docs/PLAN.md` §7) **avec la méthode et la machine**.
4. Si une hypothèse de recherche est invalidée : corriger `docs/RESEARCH.md`
   (statut `[V]`/`[S]`/`[I]`/`[?]`), ne pas la laisser traîner.
5. Si un nouveau piège est découvert : l'ajouter en §8 et, si évitable, créer un test.

Ne jamais marquer une tâche terminée sans preuve (test, mesure, capture).

---

## 3. Carte du dépôt

État réel au 2026-12-16 (les dossiers marqués `⏳` n'existent pas encore) :

```
/
├─ AGENTS.md                 ← ce fichier
├─ README.md
├─ .gitignore
├─ docs/
│  ├─ PLAN.md
│  ├─ RESEARCH.md
│  ├─ DECISIONS.md
│  ├─ SPIKE-RESULTS.md       ✅ Phase 0
│  └─ QA.md                  ⏳ Phase 4
├─ src-tauri/                ✅ produit v0.1.1 — Rust seul, sans étape de build
│  ├─ src/main.rs            commandes IPC async, onglets, relayout (maximisation), raccourcis
│  ├─ src/store.rs           réglages, historique, favoris (JSON atomique, futur SQLite)
│  ├─ src/ota.rs             manifeste signé Ed25519, comparaison de versions, téléchargement SHA-256, install
│  ├─ examples/sign_manifest.rs  outil local keygen/sign/verify des manifestes (clé privée hors dépôt)
│  ├─ dist/index.html        chrome + mode popup native, onglets, panneaux, 15 thèmes, 11 langues
│  ├─ dist/newtab.html       page « nouvel onglet » locale (recherche + raccourcis)
│  ├─ dist/plazm-logo.png    logo local du chrome et de la page nouvel onglet
│  ├─ capabilities/default.json  core:default pour les fenêtres main et overlay
│  ├─ icons/icon.ico         icône Windows générée depuis le logo fourni
│  ├─ icons/plazm-logo-square.png  source carrée de l’icône
│  ├─ Cargo.toml / Cargo.lock
│  └─ tauri.conf.json        NSIS, CSP locale, withGlobalTauri
├─ updates/latest.json       manifeste OTA signé (Ed25519) publié sur la branche main
├─ ui/                       ⏳ Svelte différé (ADR-012) — le chrome vit dans src-tauri/dist
├─ crates/                   ⏳ Phase 2 (core, store SQLite, adblock, engine)
├─ spike/multiwebview/       ✅ Phase 0 terminé — mesures et captures de référence
│  ├─ src/main.rs
│  ├─ dist/                  chrome + overlay (HTML/CSS/JS natif)
│  ├─ measure.ps1            mémoire de l'arbre de process (privés + WS)
│  ├─ bench-release.ps1      démarrage / création d'onglet / mémoire par N onglets
│  └─ release-*.png          captures de référence (PrintWindow)
├─ packaging/flatpak/        ⏳ Phase 4
├─ bench/                    ⏳ scripts de mesure
└─ .github/workflows/        ✅ CI release Windows NSIS (`release-windows.yml`, signature OTA manuelle)
```

---

## 4. Invariants d'architecture

Ces règles ne se négocient pas sans un ADR qui les remplace.

1. **Une webview de contenu = un onglet.** Pas de réutilisation d'une vue pour
   plusieurs onglets ; la restauration passe par un snapshot.
2. **La webview chrome ne charge que du local.** Origine `tauri://localhost`,
   CSP stricte, aucun contenu distant, aucun `eval` distant.
3. **Les webviews de contenu n'ont aucune capability Tauri.** Pas d'accès IPC,
   pas de commandes. Toute communication est médiée par Rust. Seule exception
   contrôlée : les raccourcis clavier des pages distantes sont encodés dans
   `document.title` avec le préfixe `\u200bPLAZM:` et lus par Rust via
   `on_document_title_changed` (ADR-014) ; ce canal porte aussi `open:<url>`
   (Ctrl/clic milieu) et `fav:<url>` (favicon signalé, téléchargé et converti en
   data URI par Rust, ADR-015) ; aucun autre canal n'est ouvert.
4. **`tauri::unstable` est isolé.** Objectif : un seul crate (`plasmaweb-engine`)
   en Phase 2. En attendant, `add_child`/`WebviewBuilder` vivent uniquement dans
   `src-tauri/src/main.rs` (fonctions `core_*`), jamais dans le chrome ni ailleurs.
5. **Création des webviews de contenu uniquement depuis une commande `async`.**
   Jamais dans `setup` synchrone, un handler d'événement ou un callback de menu
   (deadlock WebView2). Seule la webview `chrome` initiale est créée dans `setup`,
   avant toute interaction.
6. **Aucune opération moteur bloquante sur le thread UI.** Les appels coûteux
   (compilation de filtres, analyse d'historique, suppression de données) partent
   sur un worker et notifient l'UI par événement.
7. **Toute position/taille de webview vient d'une seule source de vérité** (le
   modèle Rust d'onglets), jamais du DOM. Le chrome envoie des rectangles, Rust
   applique `set_bounds`.
8. **Pas de menu déroulant HTML qui déborde du chrome.** Menus natifs ou popup
   dédiée (ADR-005). Le menu ⋯, les réglages, les téléchargements et leur
   acceptation utilisent la fenêtre native overlay et ne masquent pas le contenu.
9. **Toute écriture SQLite est transactionnelle et versionnée** (migrations
   numérotées, jamais de modification destructive sans sauvegarde).
10. **Aucune télémétrie, aucun appel réseau non déclenché par l'utilisateur.**
11. **Les versions de Tauri/wry sont épinglées** (`=2.x.y`), `Cargo.lock` commité.
12. **Le mode privé n'écrit rien** (hors réglages globaux) et utilise un profil
    moteur détruit à la fermeture.
13. **Une mise à jour OTA n'est acceptée que si son manifeste porte une signature
    Ed25519 valide** (clé publique `UPDATE_PUBLIC_KEY_HEX` embarquée dans
    `ota.rs`, vérifiée avant toute comparaison de version, couvrant version,
    date, notes, URL, SHA-256 et taille). La clé privée n'est **jamais** dans le
    dépôt ; le dépôt peut rester public sans permettre à un tiers de publier une
    mise à jour. Depuis le 2026-12-21, la signature est faite automatiquement en
    CI (workflow `release-windows.yml`) à partir du secret GitHub Actions
    chiffré `OTA_SIGNING_KEY_B64` ; une IA n'a jamais besoin de manipuler la clé
    (procédure dans `docs/OTA.md`).
14. **Traduction obligatoire dans les 11 langues (`en`, `fr`, `ru`, `it`, `es`, `de`, `pt`, `pl`, `tr`, `zh`, `ja`).**
    Toute chaîne visible de l'interface (chrome `index.html`, page `newtab.html`,
    onglets, modales, menus, toasts, infobulles `title`, `aria-label`,
    `document.title`, noms de thèmes, libellés dynamiques de permissions et de
    téléchargements, formats de dates/heures) **doit** passer par `I18N`/`I18N_EXTRA`/`T`
    et exister dans **chacune** des 11 langues dès le commit qui l'introduit.
    Aucun texte codé en dur n'est autorisé ; `newtab.html` doit suivre
    `settings.language` (jamais seulement `navigator.language`) et réagir à
    `settings:changed`.

---

## 5. Conventions

### Rust
- Édition 2024, `rustfmt` par défaut, `clippy` sans warning en CI.
- Erreurs : `thiserror` dans les crates, `anyhow` uniquement aux frontières binaires.
- Pas de `unwrap()`/`expect()` sur un chemin déclenché par l'utilisateur ou le réseau.
- Les commandes Tauri renvoient des types sérialisables explicites (`Result<T, ApiError>`).
- Nommage : `snake_case` ; types `PascalCase` ; événements `domaine:action`
  (`tabs:updated`, `download:progress`).
- Tests unitaires proches du code ; tests d'intégration dans `tests/`.

### Chrome web (HTML/CSS/JS natif, Phase 1 — ADR-012)
- Chrome dans `src-tauri/dist/index.html` : HTML/CSS/JS sans étape de build, aucune dépendance runtime.
- Échapper toute donnée distante injectée dans le DOM (`esc()`) : titres et URL viennent de pages tierces.
- CSS en variables de design tokens (`--bg`, `--panel`, `--accent`, …) ; chaque thème redéfinit le même jeu.
- **Toute chaîne visible** (texte, `title`, `aria-label`, `placeholder`, toast,
  message d'erreur, validation, état vide) doit être ajoutée **dans les 11 langues**
  de `I18N`/`I18N_EXTRA` (chrome) et `T` (nouvel onglet), avec repli `en`. Aucune
  chaîne visible en dur dans le HTML/JS ; les libellés du squelette HTML sont vidés
  puis remplis par `applyLang()`.
- La page `newtab.html` suit `settings.language` (jamais `navigator.language`, qui
  n'est qu'un repli au premier lancement) et réagit à l'événement `settings:changed`
  en réappliquant la langue et en re-rendant les widgets.
- Les erreurs backend (messages Rust en français/anglais) passent par `errorText()`
  avant tout affichage (toast, panneau Mises à jour, liste des téléchargements).
- `cargo test` exécute les tests `i18n_*` : ils échouent si une langue n'a pas
  exactement les mêmes clés que `en` ou si une clé utilisée par `t()`/`tr()` manque.
- Svelte 5 (`ui/`) reste la cible à moyen terme (ADR-012) :

### TypeScript / Svelte (cible différée)
- `strict: true`, pas de `any` implicite, pas de `@ts-ignore` sans commentaire.
- Svelte 5 : runes (`$state`, `$derived`, `$effect`), pas de stores legacy.
- Composants en `PascalCase.svelte`, logique réutilisable dans `ui/src/lib/`.
- Aucune dépendance UI runtime (pas de Tailwind, pas de librairie de composants).
- CSS : variables de design tokens (`--color-*`, `--space-*`, `--radius-*`), pas de
  valeurs magiques dispersées.

### Git / commits
- Convention : `type(scope): résumé` (`feat(engine): ...`, `fix(store): ...`,
  `docs(plan): ...`, `chore(ci): ...`).
- Un commit = un changement cohérent + la mise à jour d'AGENTS.md.
- Jamais de secret, de binaire de build ou de base SQLite dans le dépôt.

### Interface
- Français par défaut, mais **toutes les 11 langues** (`en`, `fr`, `ru`, `it`, `es`, `de`, `pt`, `pl`, `tr`, `zh`, `ja`) sont obligatoires à parité stricte : aucune nouvelle chaîne ne peut être fusionnée tant qu'elle manque dans une langue (repli `en` uniquement en filet de sécurité runtime).
- Les dates/heures (`toLocaleString`, `toLocaleTimeString`, `toLocaleDateString`) doivent utiliser la locale correspondant à `settings.language`.
- Raccourcis : Ctrl+T, Ctrl+W, Ctrl+Shift+T, Ctrl+L, Ctrl+R, Ctrl+Shift+R,
  Ctrl+Tab, Ctrl+1..9, Ctrl+D, Ctrl+Shift+A (recherche d'onglets), Ctrl+F,
  Ctrl+Shift+P (palette), Ctrl+, (réglages), F11 (plein écran), Alt+←/→.
- Toute action clavier doit aussi être accessible par menu ou clic.

---

## 6. Commandes

```powershell
# Développement (Windows)
npm install
npm run tauri dev

# Vérifications
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm run check          # svelte-check + tsc
npm run test           # vitest

# Build Windows
npm run tauri build    # -> src-tauri/target/release/bundle/nsis/*-setup.exe
```

```bash
# Linux (dans le SDK GNOME 51 ou avec les dépendances système)
cargo build --release
flatpak-builder --user --install --force-clean build-dir packaging/flatpak/com.plasmaweb.Browser.yml
```

---

## 7. Tests et budgets

- Aucune fonctionnalité n'est « finie » sans test automatisé du cas nominal et
  d'au moins un cas d'erreur.
- Les budgets de `docs/PLAN.md` §7 sont des **portes** : une régression > 15 %
  bloque la fusion.
- Les mesures se font avec la même machine, le même profil et le même jeu de pages ;
  la méthode est écrite dans `bench/README.md` dès sa création.
- **La métrique mémoire qui fait foi est celle des octets privés** (Windows) et du
  PSS (Linux), sommés sur **l'arbre de process** de l'application. Le working set
  est indicatif : il recompte les pages partagées et gonfle le total de ~40 %.
- Compter les `msedgewebview2` par nom d'image est interdit : d'autres applications
  (SearchHost, widgets, Copilot) ont leur propre runtime. Partir du PID de l'app.
- Une mesure de mémoire s'accompagne toujours du nombre d'onglets **actifs**, pas
  seulement du nombre d'onglets ouverts.
- Les tests `i18n_index_covers_every_language_and_used_key` et
  `i18n_newtab_covers_every_language_and_used_key` sont des **portes** : une clé
  manquante dans une des 11 langues bloque la fusion.
- Les captures d'écran de preuve se font par `PrintWindow(PW_RENDERFULLCONTENT)`,
  jamais par `CopyFromScreen` quand la fenêtre n'est pas au premier plan.

---

## 8. Pièges connus

| Piège | Conséquence | Parade |
|---|---|---|
| `add_child` synchrone | deadlock WebView2 | commandes `async`, thread dédié |
| `unstable` casse en mineure | build cassé | pin exact, ADR-008 |
| Webview enfant = couche native | overlay HTML impossible | menus natifs / popup |
| `auto_resize` non activé | contenu qui ne suit pas la fenêtre | `set_bounds` sur `Resized` |
| Focus entre chrome et contenu | Ctrl+L / Tab perdus | tester les transitions, `set_focus` explicite |
| Linux : positionnement | layout faux (X11/Wayland) | `gtk::Fixed`, test Wayland |
| Suspension d'onglet | perte de formulaire/JS | snapshots + liste d'exceptions |
| WebKitGTK en Flatpak | pas de WebRTC/EME/WebAuthn | documenter, ne pas promettre |
| `AddWebResourceRequestedFilter` | rate les iframes cross-origin | `...WithRequestSourceKinds` |
| Compilation de filtres | freeze au démarrage | worker + cache disque |
| SQLite sur le thread UI | micro-blocages | worker + batchs |
| `with_webview` | API native instable | pin, code isolé, tests par OS |
| Overlay `show()` sans réaffirmer le topmost | popup invisible ou derrière le contenu | `set_always_on_top(true)` après `show()`, pré-créer la fenêtre |
| Pont IPC injecté dans toutes les webviews | surface d'attaque depuis un site distant | capabilities sans `remote`, test de non-régression « invoke → DENIED » |
| Mesure mémoire par nom de process | chiffres faux (SearchHost, widgets) | partir du PID, descendre l'arbre (`measure.ps1`) |
| Working set comme métrique de porte | pages partagées comptées N fois (+40 %) | décider sur les octets privés / PSS |
| `CopyFromScreen` sur fenêtre en arrière-plan | capture d'une autre application | `PrintWindow(PW_RENDERFULLCONTENT)` |
| Overlay créé à la demande | latence et z-order instable | créer dans une commande async, `show` + `set_always_on_top(true)` après `show` |
| Panneau HTML dans le chrome seul | Le contenu est masqué ou la popup est clippée | Utiliser la fenêtre native overlay pour menu, réglages, téléchargements et acceptation |
| `newtab.html` lit `navigator.language` | la page reste dans la langue du système alors que le chrome est traduit | lire `settings.language` (bootstrap + `settings:changed`), repli `navigator.language` au premier lancement |
| Vérifier sa fenêtre avec `SetForegroundWindow` | échoue silencieusement, tests à l'aveugle | topmost temporaire, `ShowWindow(SW_MINIMIZE)` des autres |
| Chrome non redimensionné à la maximisation | contenu décalé / barre figée en haut | `relayout()` sur `Resized` + `ScaleFactorChanged` (chrome + contenu actif) |
| Raccourcis perdus quand le contenu a le focus | Ctrl+L / Ctrl+T inertes | script injecté → titre `\u200bPLAZM:` → Rust → événement `chrome:focus` (ADR-014) |
| `invoke(cmd, undefined)` | erreur de désérialisation côté Tauri | toujours passer `{}` ou un objet (`{ url: null }`) |
| CSP sans `'unsafe-inline'` | chrome ou page nouvel onglet blanche | CSP explicite avec `'unsafe-inline'` pour le chrome local uniquement ; durcir par hash en Phase 2 |
| `withGlobalTauri: true` | `window.__TAURI__` présent dans le HTML local | acceptable pour le chrome et `newtab.html` (code local) ; ne jamais charger de page distante dans le chrome |
| OTA vérifiée par SHA-256 seul | manifeste compromis = exécution arbitraire | signature Ed25519 du manifeste (clé privée hors dépôt, clé publique dans `ota.rs`, invariant §4.13), vérifiée avant comparaison de version ; Authenticode + signature de code en Phase 4 |
| IA distante incapable de signer l'OTA (clé privée jugée confidentielle) | OTA bloquée | signature automatique en CI via secret `OTA_SIGNING_KEY_B64` (`docs/OTA.md`) ; l'IA ne fait que bump + tag + push |
| `newtab.html` figé sur `navigator.language` / chaînes codées en dur | page nouvel onglet, thèmes, boîte de téléchargement, dates ou toasts permissions non traduits quand l'utilisateur change de langue (ex. russe) | toujours lire `settings.language` + écouter `settings:changed`, bannir toute chaîne visible hors `I18N`/`I18N_EXTRA`/`T`, passer la locale à `toLocaleString`, traduire `p.kind` via `t("perm." + p.kind)` (invariant §4.14) |
| `Espace flexible dans #tabbar` / `#tabs` sans `min-width:0` | Le bouton `+` est poussé hors de la fenêtre et les onglets débordent | Retirer le spacer, définir `min-width:0` sur `#tabs`, tester le débordement avec `revealActiveTab` et `wheel` |

---

## 9. Sécurité

- Revue de chaque capability Tauri : portée minimale, une commande à la fois.
- Jamais de `dangerousRemoteDomainIpcAccess` ni d'IPC distant.
- Les URL sont validées avant navigation (schémas autorisés : http, https, file,
  about, data pour les cas prévus, internes).
- Les téléchargements sont écrits hors des dossiers système, avec vérification de
  collision de noms et de type MIME.
- Les mots de passe ne transitent jamais par le chrome webview en clair : le
  backend lit/écrit le keychain OS et ne renvoie que des métadonnées.
- La clé privée de signature OTA (`%USERPROFILE%\.plazm\update-signing-key.pk8`)
  ne doit jamais être committée, copiée dans le dépôt ni exposée dans une
  commande partagée ; seule la clé publique vit dans `ota.rs`.
- Toute dépendance ajoutée est justifiée (taille, licence, maintenance) dans l'ADR
  ou le journal.
- Ne jamais inscrire de token GitHub, mot de passe, clé privée ou autre secret
  dans `AGENTS.md`, le code, les commits ou les commandes partagées. Utiliser
  une variable d'environnement (`GH_TOKEN`) et révoquer tout secret exposé.

---

## 10. Definition of Done

- [ ] Le comportement est implémenté et testé (nominal + erreur).
- [ ] Toute chaîne visible existe dans les 11 langues (`cargo test i18n`).
- [ ] `cargo fmt`, `clippy -D warnings`, `cargo test`, `npm run check` passent.
- [ ] Aucun invariant de §4 violé (relecture explicite).
- [ ] Toutes les chaînes d'interface existent dans les 11 langues (`index.html` et `newtab.html`), sans texte visible codé en dur (parité vérifiée).
- [ ] Les budgets de perf ne régressent pas de plus de 15 %.
- [ ] `AGENTS.md` §11 mis à jour, ADR/plan/recherche corrigés si nécessaire.
- [ ] Testé manuellement sur au moins un OS, avec la manipulation décrite dans le journal.
- [ ] Aucun secret, aucun artefact de build ajouté au dépôt.

---

## 11. Journal des changements

| Date | Changement | Fichiers | Tests | Impact perf |
|---|---|---|---|---|
| 2026-12-12 | Création du dossier projet et de la documentation initiale (recherche, plan, ADR, contrat agent) | `README.md`, `AGENTS.md`, `docs/*.md`, `.gitignore` | aucun (documentation) | — |
| 2026-12-12 | Nom de code retenu : **Plasma Web** (logo boule plasma), Windows d'abord | `README.md`, `AGENTS.md`, `docs/*.md` | — | — |
| 2026-12-12 | Création du spike Phase 0 : fenêtre + chrome + onglets + overlay + IPC de mesure | `spike/multiwebview/*` | build debug OK, 3 et 10 onglets rendus | démarrage 1805 ms, 3 onglets 671 Mo WS / 327 Mo privés (debug) |
| 2026-12-12 | Spike : overlay validé, IPC distant refusé, mesures debug consignées | `docs/SPIKE-RESULTS.md`, `AGENTS.md` | captures debug (remplacées par les captures release) | voir SPIKE-RESULTS |
| 2026-12-12 | Spike release : 0/1/3/10/24 onglets mesurés, churn validé, verdict GO conditionnel, métrique mémoire passée aux octets privés | `spike/multiwebview/{bench-release.ps1,measure.ps1,src/main.rs,dist/index.html}`, `docs/{SPIKE-RESULTS,PLAN,DECISIONS,RESEARCH}.md`, `AGENTS.md`, `README.md` | `cargo build --release`, `bench-release.ps1` (4 configurations), churn 6 onglets, sortie WM_CLOSE, smoke final 3 onglets | démarrage 692–816 ms (cache chaud) / 1 901–2 044 ms (froid) ; création 165 ms à chaud, 288 ms à froid ; privés 158 / 204 / 259 / 421 / 754 Mo pour 0 / 1 / 3 / 10 / 24 onglets |
| 2026-12-12 | Installateur NSIS du spike produit et testé (install → lancement → désinstallation), sans Node | `spike/multiwebview/{tauri.conf.json,Cargo.lock}`, `README.md`, `docs/SPIKE-RESULTS.md` | `cargo tauri build --bundles nsis`, install `/S`, lancement de l'app installée, désinstall `/S` | installateur **1,52 Mio** (binaire 5,99 Mo), démarrage 1 562 ms à froid sur l'app installée |
| 2026-12-17 | Phase 1 — v0.1.0 de **Plazm Browser** : onglets multi-webviews, omnibox + suggestions (historique/favoris), historique, favoris, zoom, plein écran, raccourcis chrome + contenu (titre médié), assistant de premier démarrage animé (français par défaut) avec 15 thèmes et 11 langues, page « nouvel onglet » locale, maximisation/DPI corrigés (`relayout`), OTA (manifeste JSON + SHA-256 + NSIS `/S`), capacity `core:default` pour les événements. Chrome HTML/CSS/JS natif sans Node (ADR-012), OTA (ADR-013), raccourcis contenu (ADR-014). Corrigés en test : pages internes `http://tauri.localhost` non enregistrées dans l'historique, onglet actif (`syncChrome`), Échap qui rouvrait les suggestions | `src-tauri/{Cargo.toml,Cargo.lock,build.rs,tauri.conf.json,capabilities/default.json,icons/icon.ico}`, `src-tauri/src/{main.rs,store.rs,ota.rs}`, `src-tauri/dist/{index.html,newtab.html}`, `updates/latest.json`, `docs/{onboarding,themes,prefs,newtab,maximized}.png`, `docs/{PLAN,DECISIONS}.md`, `README.md`, `AGENTS.md` | `cargo fmt --all --check` ; `cargo clippy --offline --all-targets -- -D warnings` ; `cargo test --offline` (**13 tests** : OTA×2, store×4, URL/recherche/interne×7) ; `cargo build --release --offline` ; manuel via CDP WebView2 : onboarding 3 étapes (FR, 15 thèmes, 11 langues), navigation example.com, suggestion favori, étoile, Ctrl+L/T/W depuis le contenu, Échap, panneaux menu/réglages/historique/favoris/à propos, maximisation (chrome 1488×92, contenu 1488×750 à 125 % DPI), OTA 404 géré avant publication ; captures `docs/*.png` | binaire release **8,18 Mo** ; démarrage et mémoire non re-mesurés (spike de référence inchangé) |
| 2026-12-17 | Installateur NSIS 0.1.0 construit, testé (install silencieuse → lancement de l'app installée vérifié via CDP → désinstallation propre) et publié dans GitHub Releases (`v0.1.0`, asset `PlazmBrowser-0.1.0-setup.exe`, 2 316 482 octets, SHA-256 `50987dcf…61e2b`) ; manifeste `updates/latest.json` renseigné avec l'URL HTTPS, le SHA-256 et la taille (téléchargement de l'asset vérifié, empreinte identique) | `updates/latest.json`, `README.md`, `AGENTS.md` | `cargo tauri build --bundles nsis` (2,21 Mio) ; install `/S` exit 0, exe 8 177 152 o, raccourci menu Démarrer, entrée Désinstaller 0.1.0 ; lancement installé → CDP « Nouvel onglet » FR ; désinstall `/S` exit 0 (dossier, raccourci, registre absents) ; `Get-FileHash` + téléchargement de l'asset Release = SHA-256 identique | — |
| 2026-12-17 | **Sécurité OTA : signatures Ed25519 des manifestes** (clé privée hors dépôt, clé publique embarquée dans `ota.rs`) — build v0.1.1, outil local `sign_manifest.rs` (keygen/sign/verify), `ring=0.17.14` ajouté, manifeste signé, release `v0.1.1` publiée (asset `PlazmBrowser-0.1.1-setup.exe`, 2 318 754 o, SHA-256 `1c5544b2…d9031f`), 18 tests passent (dont 7 nouveaux tests signature) | `src-tauri/{Cargo.toml,Cargo.lock,src/ota.rs,examples/sign_manifest.rs,tauri.conf.json}`, `updates/latest.json`, `AGENTS.md`, `README.md`, `docs/{DECISIONS,PLAN}.md`, `.gitignore` | `cargo fmt`, `clippy -D warnings`, `cargo test --offline` (**18 tests** : +7 tests signature : acceptation, refus non signé/falsifié/autre clé/malformé, clé publique embarquée valide) ; `cargo tauri build --bundles nsis` (2,21 Mio) ; install `/S` + lancement v0.1.1 OK | binaire **8,19 Mo** ; vérification signature au démarrage (pas de régression perf) |
| 2026-12-19 | **Release v0.2.0** : version bump 0.2.0, installateur NSIS `PlazmBrowser-0.2.0-setup.exe` (2 416 135 o, SHA-256 `d930f959…3855a47`) publié dans GitHub Releases (`v0.2.0`, asset vérifié par téléchargement = empreinte identique), `updates/latest.json` renseigné et signé Ed25519 (`sign_manifest verify` → « Signature valide pour la version 0.2.0 »), install silencieuse `/S` testée (exit 0, `plazm-browser.exe` 8 601 088 o, DisplayVersion 0.2.0) et lancement de l'app installée vérifié, README mis à jour | `src-tauri/{Cargo.toml,Cargo.lock,tauri.conf.json}`, `updates/latest.json`, `README.md`, `AGENTS.md`, `docs/PLAN.md` | `cargo tauri build --bundles nsis` (2,30 Mio) ; `sign_manifest sign --write` + `verify` ; install `/S` + lancement ; téléchargement asset + `Get-FileHash` identique | binaire 8,60 Mo ; pas de changement de perf attendu |
| 2026-12-19 | **Implémentation v0.5** (publiée dans v0.2.0) : favicons réels (canal titre `fav:`, cache `favicons.json`, data URI validées), réordonnancement des onglets (`reorder_tab`), mode d'affichage `both`/`icon`/`title`, `on_new_window` → onglet adjacent/`end` (`link_open_position`), téléchargements maîtrisés par Rust (`on_download` → `pending` → Accepter/Refuser, règles domaine/extension, `download_auto_accept`, assainissement noms + collisions, `.plazm-part`, panneau Téléchargements, `AutomaticDownloads`), permissions par origine (`permissions.json`, `on_permission_request`, `permission:asked`, page réglages, indicateur), suggestions live (`live_suggest`, omnibox + nouvel onglet), nouvel onglet widgets grille libre 24 colonnes / URL personnalisée (`newtab_get`/`newtab_set`, météo opt-in `weather_fetch`), refonte visuelle Safari CSS + `prefers-reduced-motion`, i18n 11 langues, réglages rétro-compatibles ; ADR-015 | `src-tauri/src/{main.rs,store.rs}`, `src-tauri/dist/{index.html,newtab.html}`, `docs/{DECISIONS,PLAN}.md`, `AGENTS.md` | `cargo fmt --all --check` ; `cargo clippy --offline --all-targets -- -D warnings` ; `cargo test --offline` (**30 tests** : +12 : compat réglages, permissions, règles/modes téléchargement, cache favicons, origine, assainissement, collisions, base64/percent, data URI, parse suggestions) ; `cargo build --release --offline` ; CDP WebView2 sur l'exe release : widgets 6 rendus, réglages complets, `live_suggest` réel, permissions/règles CRUD, mode onglets, réordonnancement `[1,0]`, navigation + favicon Wikipedia (data URI) | binaire release reconstruit ; mémoire non re-mesurée (favicons en cache disque, téléchargements hors thread UI) |
| 2026-12-19 | Plan v0.5 : ajout au plan de 7 fonctionnalités UI/UX/intégration (favicons réels + réordonnancement onglets avec mode icône seule réglable, liens `target="_blank"` → onglet adjacent style Safari, acceptation des téléchargements par défaut + auto-accept réglable, page nouvel onglet personnalisable + widgets grille libre drag & drop, suggestions de recherche en direct, permissions caméra/micro/USB, refonte visuelle Safari-like) ; architecture §2.3 (extensions `Engine`), modèle SQL (`favicons`, `download_rules`, `newtab_layout`, `newtab_settings`, `permissions`), risques R13–R16, tests, packaging, sécurité | `docs/PLAN.md`, `AGENTS.md` | aucun (documentation, relecture) | — |
| 2026-12-19 | **Release v0.2.1** : suggestions du nouvel onglet au premier plan (`search-widget` z-index 60, `sug-box` 70), plein écran réel (état Rust `Inner.fullscreen`, chrome masqué, `content_bounds_full`, F11/Échap chrome + contenu via titre médié, `Ctrl+L` restaure), raccourcis du nouvel onglet Google seul par défaut avec logo SVG local + ajout/édition/suppression dans le widget + « Ajouter ce site aux raccourcis » via overlay du menu ⋯ (`shortcut_add`, `favicon_get`, événement `newtab:updated`), i18n 11 langues ; version bump 0.2.1, installateur NSIS `PlazmBrowser-0.2.1-setup.exe` (2 437 110 o, SHA-256 `6ee1f130…5d85099b`) publié dans GitHub Releases (`v0.2.1`, asset vérifié par téléchargement), `updates/latest.json` signé Ed25519 (`verify` → « Signature valide pour la version 0.2.1 »), install `/S` + lancement vérifiés (DisplayVersion 0.2.1, exe 8 680 448 o) ; ADR-015 complété | `src-tauri/src/main.rs`, `src-tauri/dist/{index.html,newtab.html}`, `src-tauri/{Cargo.toml,Cargo.lock,tauri.conf.json}`, `updates/latest.json`, `README.md`, `AGENTS.md`, `docs/{PLAN,DECISIONS}.md` | `cargo fmt --all` ; `cargo clippy --offline --all-targets -- -D warnings` ; `cargo test --offline` (**33 tests**, +3 : défaut Google, fusion/validation raccourcis, extraction icône) ; `cargo tauri build --bundles nsis` (2,32 Mio) ; CDP WebView2 : 8 suggestions au premier plan (`elementFromPoint` dans `.sug-box`), plein écran contenu 1536×864 puis retour 1280×728, menu ⋯ → overlay ajout → raccourci Exemple persisté et affiché, édition puis suppression, modale d'ajout | binaire 8,68 Mo ; pas de changement de perf attendu |
| 2026-12-20 | **Release v0.2.2** : traduction complète et vérifiée des 11 langues (chrome, panneaux, toasts, erreurs backend via `errorText()`, infobulles, placeholders) ; correction d'un encodage `?` dans les nouvelles clés non-ASCII ; page « Nouvel onglet » pilotée par `settings.language` avec mise à jour à chaud via `settings:changed` ; tests-portes `i18n_index_covers_every_language_and_used_key` et `i18n_newtab_covers_every_language_and_used_key` ; règles i18n ajoutées dans `AGENTS.md` (§5, §7, §8, §10) ; bump 0.2.2, installateur NSIS `PlazmBrowser-0.2.2-setup.exe` (2 440 325 o, SHA-256 `c0b0c999…e3ee27`), `updates/latest.json` signé Ed25519 (`verify` → « Signature valide pour la version 0.2.2 »), install `/S` + lancement vérifiés (DisplayVersion 0.2.2, exe 8 684 544 o) | `src-tauri/dist/{index.html,newtab.html}`, `src-tauri/src/main.rs`, `src-tauri/{Cargo.toml,Cargo.lock,tauri.conf.json}`, `updates/latest.json`, `README.md`, `AGENTS.md`, `docs/{PLAN,DECISIONS}.md` | `cargo fmt --all --check` ; `cargo clippy --offline --all-targets -- -D warnings` ; `cargo test --offline` (**35 tests**, +2 tests-portes i18n) ; script UTF-8 `check_i18n.py` (0 problème, 0 `U+FFFD`) ; `scan_hardcoded.py` (0 chaîne suspecte en dur) ; CDP WebView2 en `ru` (chrome + nouvel onglet + `errorText` en cyrillique vérifié par points de code) ; `cargo tauri build --bundles nsis` (2,33 Mio) ; `sign_manifest sign/verify` ; install `/S` + lancement OK | binaire 8,68 Mo ; pas de changement de perf attendu |
| 2026-12-20 | **Refonte visuelle Material 3 / Google Workspace** (ADR-016) : système de design tokens complet (clair/sombre + 13 thèmes conservés), chrome façon top app bar (onglets pilule 40 px, barre d'outils 52 px, marque Plazm, omnibox pilule, pastille de sécurité verte/ambre, avatar profil, snackbar `#303030`), feuilles/panneaux radius 28 (menu ⋯ 420 px), listes/suggestions/chips/badges/formulaires outlined, onboarding en carte 560 px avec barre de progression, textes d'aide (`onb.step`, `onb.langHelp`, `onb.searchHelp`, `onb.privacy`) dans les 11 langues, page « Nouvel onglet » en cartes radius 24 (recherche pilule, widgets, panneaux, modale raccourci, scrollbars discrètes) ; portage des correctifs i18n/A11y d'`origin/main` (`uiLocale`, `aria-label`, `downloads.file`, `suggest.empty`) ; `updates/latest.json` repointé sur l'asset CI publié (2 476 777 o, SHA-256 `37a397c6…d5b669`) et re-signé Ed25519 | `src-tauri/dist/{index.html,newtab.html}`, `updates/latest.json`, `README.md`, `AGENTS.md`, `docs/{DECISIONS,PLAN}.md` | `cargo fmt --all --check` ; `cargo clippy --offline --all-targets -- -D warnings` ; `cargo test --offline` (**35 tests**) ; `check_i18n.py` (11 langues, 62/98/29 clés, 0 problème) ; `scan_hardcoded.py` (0 chaîne suspecte) ; CDP WebView2 : onboarding 3 étapes (FR, clair/sombre), chrome + `newtab` clair/sombre, menu ⋯, réglages, historique, favoris, à propos, mises à jour, suggestions live, feuille raccourci, panneau widgets, modale raccourci ; `sign_manifest verify` (signature valide 0.2.2) | CSS uniquement, pas de changement de perf attendu |
| 2026-12-20 | **Captures et README Material 3** : captures refaites (onboarding, thèmes, fenêtre, nouvel onglet, réglages, maximisé), `README.md` mis à jour avec la nouvelle galerie et la description M3 ; correctif d'alignement de l'onboarding en carte (`align-items:safe center`) quand le contenu dépasse la hauteur de la fenêtre | `docs/{onboarding,themes,workspace,newtab,prefs,maximized}.png`, `README.md`, `src-tauri/dist/index.html`, `AGENTS.md` | captures CDP/PrintWindow revues ; `check_i18n.py` (0 problème) ; `cargo test --offline` (35 tests) | CSS uniquement, pas de changement de perf |
| 2026-12-20 | Ajout de la règle interdisant les secrets dans le dépôt et prescrivant `GH_TOKEN` | `AGENTS.md` | aucun (documentation) | — |
| 2026-12-20 | Correction du débordement des onglets : suppression du spacer, `min-width:0`, rétrécissement à 72 px, défilement à la molette et révélation de l’onglet actif | `src-tauri/dist/index.html`, `src-tauri/src/main.rs`, `AGENTS.md` | test statique HTML/JS : syntaxe + 8 invariants OK ; `cargo test` bloqué (dlltool absent, toolchain MSVC incomplète) | — |
| 2026-12-20 | Logo fourni intégré (chrome, nouvel onglet, favicon, icône Windows) et panneaux menu/réglages/téléchargements/acceptation dans une popup native avec anneau rouge de progression | `src-tauri/{dist/index.html,dist/newtab.html,dist/plazm-logo.png,icons/icon.ico,icons/plazm-logo-square.png,capabilities/default.json,src/main.rs}`, `README.md`, `docs/DECISIONS.md`, `AGENTS.md` | validation statique HTML/JS + invariants OK ; `cargo test` bloqué (environnement Rust) | — |
| 2026-12-20 | **Release v0.3.1** : version applicative alignée sur `0.3.1` dans `Cargo.toml`, `Cargo.lock` et `tauri.conf.json` pour le tag `v0.3.1` ; logo, popups natives et téléchargements superposés inclus. Le manifeste OTA reste intact jusqu’à sa mise à jour et sa signature locales avec la clé privée | `src-tauri/{Cargo.toml,Cargo.lock,tauri.conf.json}`, `src-tauri/dist/{index.html,newtab.html,plazm-logo.png}`, `src-tauri/icons/{icon.ico,plazm-logo-square.png}`, `src-tauri/src/main.rs`, `src-tauri/capabilities/default.json`, `README.md`, `docs/DECISIONS.md`, `AGENTS.md` | `cargo fmt --all --check` OK ; `git diff --check` OK ; tests Rust et build Windows à valider par GitHub Actions | pas de changement de perf attendu |
| 2026-12-21 | **Publication OTA v0.3.1** : `updates/latest.json` mis à jour vers `0.3.1` avec l'asset CI publié `PlazmBrowser-0.3.1-setup.exe` (2 502 065 o, SHA-256 `dcb75eff…fb8b`), notes « refonte Material 3, overlays natifs et nouveau logo », re-signé Ed25519 (`sign_manifest verify` → « Signature valide pour la version 0.3.1 ») ; guide de publication OTA/cle de signature déposé sur le Bureau (`PLAZM_OTA_RELEASE_GUIDE.txt`) | `updates/latest.json`, `AGENTS.md` | `sign_manifest sign --write` + `verify` (signature valide 0.3.1) ; asset et SHA-256 contrôlés via l'API GitHub Releases | pas de changement de perf |
| 2026-12-21 | **Signature OTA automatique en CI** : le workflow `release-windows.yml` signe et publie `updates/latest.json` après le build NSIS à partir du secret GitHub Actions chiffré `OTA_SIGNING_KEY_B64` (clé privée jamais dans le dépôt, jamais manipulée par les IA), avec notes via `notes`/`updates/notes-<version>.txt` ; procédure IA sans clé dans `docs/OTA.md` ; ADR-013 amendé ; restauration possible d'une release via `workflow_dispatch` | `.github/workflows/release-windows.yml`, `docs/OTA.md`, `docs/DECISIONS.md`, `AGENTS.md` | YAML validé, `cargo test --offline` (37 tests), `sign_manifest verify` OK sur le manifeste 0.3.1 | pas de changement de perf |
| 2026-12-21 | Thèmes partagés entre le chrome et la page Nouvel onglet, avec résolution du thème système ; barre rouge de progression des téléchargements (determinate ou indeterminate) et progression persistée dans Rust | `src-tauri/dist/{index.html,newtab.html,themes.css}`, `src-tauri/src/main.rs`, `AGENTS.md` | `cargo fmt --all -- --check` OK ; compilation syntaxique JS et simulations des thèmes/téléchargements OK ; `cargo clippy --offline --all-targets -- -D warnings` et `cargo test --offline` bloqués (`dlltool.exe` absent) | CSS/UI uniquement, pas de changement de perf attendu |
| 2026-12-21 | **Release v0.3.2** : version alignée sur `0.3.2` dans `Cargo.toml`, `Cargo.lock` et `tauri.conf.json`, notes OTA ajoutées pour les thèmes synchronisés et la barre de progression des téléchargements | `src-tauri/{Cargo.toml,Cargo.lock,tauri.conf.json}`, `updates/notes-0.3.2.txt`, `AGENTS.md` | `cargo fmt --all -- --check` OK ; `git diff --check` OK ; tests Rust et build Windows à valider par GitHub Actions | pas de changement de perf attendu |
