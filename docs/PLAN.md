# Plan produit et technique — Plasma Web

Version du plan : **0.4** (2026-12-17) — *Phase 0 terminée (GO conditionnel), Phase 1 en cours (v0.1.1 livrée), +4 items UI/UX ajoutés*.
Prochaine revue obligatoire : fin de Phase 1 ou toute mesure qui contredit §7.

---

## 1. Vision

> Un navigateur qu'on ouvre cent fois par jour sans y penser : il démarre vite,
> il ne mange pas la RAM, il bloque la publicité, et il a les fonctions qu'on
> utilise vraiment. L'ergonomie de Safari, la légèreté d'un utilitaire système.

### Principes directeurs

1. **La latence perçue avant le débit.** On n'accélère pas le moteur : on accélère
   le démarrage, l'ouverture d'onglet, la frappe dans la barre d'adresse, les menus.
2. **La RAM est un budget, pas une observation.** Chaque onglet a un état mémoire
   explicite ; les onglets inactifs sont suspendus par politique.
3. **Le système d'abord.** Moteur, thème, polices, presse-papiers, notifications,
   stockage de mots de passe : on utilise l'OS au lieu de réimplémenter.
4. **Zéro télémétrie, zéro compte.** Aucune requête réseau qui ne soit pas
   déclenchée par l'utilisateur (hors mises à jour de listes de filtres, opt-out).
5. **Le périmètre est le produit.** Une fonctionnalité non finie ne sort pas ;
   une fonctionnalité absente est documentée.

### Positionnement honnête

| Promesse | Réalité |
|---|---|
| « Plus rapide que Chrome » | Faux pour le rendu de page (même famille de moteur). Vrai possible pour le démarrage, la RAM, l'absence de télémétrie/publicité. |
| « 3× moins de RAM » | Atteignable avec 10+ onglets grâce à la suspension ; pas garanti à 1 onglet. On publiera des mesures, pas des slogans. |
| « Compatible avec toutes les extensions Chrome » | Non. Support partiel via WebView2 sur Windows uniquement. |
| « Netflix fonctionne » | Windows : probablement, sous conditions. Linux/Flatpak : non. |

---

## 2. Architecture cible

```
┌──────────────────────────────────────────────────────────────┐
│ Fenêtre native unique (Tauri Window)                          │
│                                                               │
│  ┌────────────────────────────────────────────────────────┐  │
│  │ Webview "chrome"  (UI Svelte, 100 % local, CSP stricte)│  │
│  │  barre d'onglets · barre d'adresse · barre d'état      │  │
│  └────────────────────────────────────────────────────────┘  │
│  ┌────────────────────────────────────────────────────────┐  │
│  │ Webview "content:<tab-id>"  (site web, sandbox moteur) │  │
│  │  une par onglet actif ; détruite si onglet suspendu    │  │
│  └────────────────────────────────────────────────────────┘  │
│                                                               │
│  Popups natifs : menus (muda), autocomplétion, profils        │
│  **System Tray** : icône zone notification, menu (ouvrir,       │
│  nouvelle fenêtre, mode privé, quitter), process persistant     │
│  si fenêtres fermées (option « Arrière-plan ») ; notifications  │
│  natives (fin DL, MAJ, permission site)                        │
│  **Plein écran 100 %** : webview chrome `display: none`,       │
│  webview contenu `set_bounds(0,0,largeur,hauteur)` fenêtre ;    │
│  raccourcis globaux via ADR-014 (titre médié `\u200bPLAZM:`)    │
└──────────────────────────────────────────────────────────────┘

Rust (cœur)                          JS (chrome UI)
├─ app        cycle de vie, IPC      ├─ Svelte 5 + TS
├─ engine     abstraction moteur     ├─ stores (signaux)
│  ├─ win     WebView2               ├─ rendu onglets/barre
│  └─ linux   WebKitGTK              └─ i18n (fr/en)
├─ store      SQLite + FTS5
├─ adblock    adblock-rust
├─ session    reprise, corbeille
└─ platform   chemins, thème, Secret Service/Credential Manager
```

### 2.1 Découpage en crates

| Crate | Rôle | Dépend de |
|---|---|---|
| `plasmaweb-core` | modèle Onglet/Fenêtre/Profil, politique de suspension, événements | — |
| `plasmaweb-store` | SQLite (rusqlite bundled), migrations, FTS5, migrations de session | core |
| `plasmaweb-adblock` | listes, compilation, matching, statistiques | core |
| `plasmaweb-engine` | trait `Engine`, implémentations `win`/`linux`, **seul endroit qui touche `tauri::unstable`** | core |
| `src-tauri` (binaire) | assemblage Tauri, commandes IPC, menus, tray, mises à jour | tous |
| `ui/` | chrome Svelte | — (IPC uniquement) |

Règle : **aucun `use tauri::webview::*` en dehors de `plasmaweb-engine`** → si l'API
instable casse, on ne réécrit qu'un crate.

### 2.2 Le trait `Engine`

```rust
pub trait Engine: Send + Sync {
    fn create_tab(&self, id: TabId, url: &Url, bounds: Rect) -> Result<()>;
    fn destroy_tab(&self, id: TabId) -> Result<()>;
    fn set_bounds(&self, id: TabId, bounds: Rect) -> Result<()>;
    fn show(&self, id: TabId) -> Result<()>;
    fn hide(&self, id: TabId) -> Result<()>;
    fn navigate(&self, id: TabId, url: &Url) -> Result<()>;
    fn suspend(&self, id: TabId) -> Result<Snapshot>;   // mémoire rendue
    fn resume(&self, id: TabId, snapshot: Snapshot) -> Result<()>;
    fn find(&self, id: TabId, query: &str, opts: FindOpts) -> Result<FindResult>;
    fn set_zoom(&self, id: TabId, factor: f64) -> Result<()>;
    fn snapshot(&self, id: TabId) -> Result<TabSnapshot>; // reprise après crash
}
```

Chaque implémentation reste mince : la logique (politique, historique, UI) vit
au-dessus et est testable sans moteur.

---

## 3. Modèle de données (SQLite, WAL, FTS5)

```sql
profiles(id, name, color, created_at, is_private)
windows(id, profile_id, bounds, created_at)          -- reprise de session
tabs(id, window_id, profile_id, group_id, index, url, title, favicon,
     pinned, muted, discarded, last_active_at, created_at)
tab_groups(id, profile_id, name, color, collapsed)
history(id, profile_id, url, title, visit_count, last_visit, typed_count)
history_fts(url, title)                              -- FTS5, tokenizer unicode61
bookmarks(id, profile_id, parent_id, url, title, position, created_at)
bookmarks_fts(url, title)
downloads(id, url, path, mime, bytes_total, bytes_done, state, started_at,
      referrer, user_agent, etag, last_modified, auto_accepted, domain, ext)
settings(key, value_json)  -- ex: default_browser_checked_at, background_app_enabled, download_auto_accept, theme_custom_*
adblock_stats(day, profile_id, blocked, domains_json)
permissions(origin, profile_id, kind, decision)
webapps(id, profile_id, origin, name, icon_path, window_bounds)
themes(id, profile_id, name, css_variables_json, is_custom, created_at, updated_at)
theme_presets(id, name, css_variables_json, builtin)  -- 15 thèmes par défaut
```

- Une base par profil dans `app_data_dir` ; mode privé = base en mémoire + profil
  de moteur jetable. **[I]**
- Écritures groupées (1 transaction / 2 s max) pour ne pas bloquer l'UI.
- `history` alimenté par les événements du moteur, pas par polling.

---

## 4. Cycle de vie d'un onglet

| État | Webview | Mémoire typique | Déclencheur d'entrée |
|---|---|---|---|
| `loading` | oui, visible | moteur + page | ouverture / navigation |
| `active` | oui, visible | 100 % | onglet sélectionné |
| `background` | oui, cachée | 70–100 % | autre onglet sélectionné |
| `suspended` | non (snapshot) | ~0 (page) + entrée DB | > N min inactif **et** RAM > seuil |
| `discarded` | non (URL + scroll) | ~0 | > 2 h inactif ou pression mémoire |
| `closed` | non | corbeille 30 j | fermeture |

- **Windows** : `background` → `MemoryUsageTargetLevel::Low` ; `suspended` →
  `TrySuspendAsync` puis destruction de la vue.
- **Linux** : `background` → rien (WebKitGTK ne sait pas suspendre) ;
  `suspended` → `session_state` + position de scroll → destruction → recréation.
- Politique par défaut : suspension après **15 min** d'inactivité si > **8** onglets ;
  jamais pour les onglets épinglés, en lecture audio, ou avec un formulaire modifié.
- **Ne jamais suspendre** un onglet visible ou en cours de téléchargement. **[I]**

---

## 5. Phases

Estimations en **jours-homme effectifs** (pas calendaires), pour un développeur
assisté par agent. Elles supposent la Phase 0 réussie.

### Phase 0 — Spike de validation *(terminée le 2026-12-12) — GO conditionnel*

Objectif : prouver ou réfuter l'architecture avant d'écrire le produit.

Livrables :
- `spike/multiwebview` : fenêtre + chrome webview + N onglets, création/destruction,
  bounds, focus, overlay natif, scripts de mesure `measure.ps1` et `bench-release.ps1`.
- Mesures : temps de démarrage et de création, octets privés à 0/1/3/10/24 onglets,
  cycle de vie (churn), test d'overlay, injection IPC distante.
- Note de décision : `docs/SPIKE-RESULTS.md`.

Critères de sortie :
- [x] 10 onglets ouverts, aucun deadlock, aucune fuite après fermeture (churn 6 onglets
      → retour à la mémoire de repos).
- [x] Overlay natif affichable au-dessus du contenu.
- [x] IPC distant refusé (testé sur 3 domaines).
- [x] Mémoire à 10 onglets actifs sous la limite acceptable, sans suspension.
- [ ] Focus clavier global (Ctrl+L depuis le contenu) — reporté en Phase 1 : nécessite
      le hook moteur, hors périmètre du spike.
- [ ] Flatpak Wayland : rendu et positionnement corrects — **non testé**, aucune machine
      Linux disponible. Risque R2 ouvert, à lever avant toute promesse de parité.

### Phase 1 — MVP navigable *(en cours depuis le 2026-12-16)*

Livré (v0.1.0) :
- [x] Fenêtre, chrome webview, onglets (créer/fermer/activer, réouverture, Ctrl+1..9).
- [x] Navigation : URL, retour/avant/recharger, page « nouvel onglet » locale.
- [x] Barre unifiée : URL ↔ recherche (8 moteurs), autocomplétion historique + favoris.
- [x] Historique, favoris, réglages minimaux (thème, langue, moteur, OTA).
- [x] Raccourcis clavier depuis le chrome **et** depuis le contenu (ADR-014).
- [x] Assistant de premier démarrage, 15 thèmes, 11 langues.
- [x] Maximisation/DPI corrigés (`relayout()` sur `Resized`/`ScaleFactorChanged`).
- [x] Mises à jour OTA (manifeste JSON **signé Ed25519** + SHA-256 + NSIS silencieux, ADR-013 ; v0.1.1).
- [x] Chrome HTML/CSS/JS natif sans Node (ADR-012), persistance JSON atomique.

Reste à faire pour clore la Phase 1 :
- [ ] Réordonner les onglets par glisser, arrêt du chargement (stop).
- [ ] **Téléchargements complets** : panneau/historique (progression, pause/reprise, annulation, ouvrir dossier/fichier), collisions de noms, **option « Accepter automatiquement »** (par domaine/extension/globale avec liste blanche/noire), notification fin de téléchargement.
- [ ] **Suggestions omnibox gérables** : suppression/édition inline (clic droit dans l'omnibox), page « Gérer les suggestions » dans les réglages (historique, favoris, recherche), persistance + sync temps réel.
- [ ] **Plein écran 100 % (vrai kiosque)** : F11 cache **tout** le chrome (onglets, barre d'adresse, panneaux), seule la webview de contenu reste visible ; `Esc` ou geste souris (bord haut) restaure ; raccourcis globaux (Ctrl+T/W/L/Tab) restent actifs via ADR-014 ; état mémorisé par fenêtre.
- [ ] **Navigateur par défaut** : bouton « Définir par défaut » dans les réglages (enregistre `http`/`https`/`ftp` dans le registre Windows / `xdg-settings` Linux), détection de l'état actuel, ré-application au démarrage si perdu, toast de confirmation.
- [ ] **Notifications + app en arrière-plan (system tray)** : icône zone de notification, menu contextuel (ouvrir, nouvelle fenêtre, mode privé, quitter), persistance du process quand toutes les fenêtres sont fermées (`tauri::RunEvent::ExitRequested` → `prevent()`), notifications natives Windows (`ToastNotificationManager`) / Linux (`libnotify` / Freedesktop) pour fin de téléchargement, mise à jour dispo, alerte site (permission demandée) ; réglage « Laisser tourner en arrière-plan » (désactivable).
- [ ] Reprise de session (restaurer les onglets au démarrage) et mode privé.
- [ ] Persistance SQLite + migrations (remplace les fichiers JSON).
- [ ] Menu natif (le menu actuel est un panneau du chrome).

**Critère de sortie** : naviguer une heure sans crash, fermer/rouvrir et retrouver
ses onglets, aucune perte de données.

### Phase 2 — Quotidien *(8–12 j)*

- Bloqueur : listes EasyList/EasyPrivacy/uBO, cosmétique, compteur par page.
- Rapport de confidentialité (page locale, graphiques simples).
- Mode lecture, zoom persistant par site, find-in-page avec surlignage.
- Onglets épinglés, groupes d'onglets, profils (couleur, conteneurs de cookies).
- Page de démarrage personnalisable, recherche dans les onglets (Ctrl+Shift+A).
- Menu contextuel complet (lien, image, sélection, page).
- Téléchargements robustes (pause/reprise, ouverture du dossier, conflits de nom).
- Gestion des permissions (caméra, micro, notifications, géoloc) par origine.

### Phase 3 — Performance et mémoire *(5–7 j)*

- Suspension/destruction d'onglets (Windows + Linux), restauration exacte.
- Hibernation au démarrage (restaurer sans charger les onglets).
- Budgets de perf instrumentés (`--trace-startup`, compteurs RSS).
- Optimisations : création de webview paresseuse, préchargement du chrome,
  `backgroundThrottling`, pas de polling IPC.
- Benchmarks reproductibles + rapport publié.

### Phase 4 — Packaging et mise à jour *(4–5 j)*

- Windows : NSIS `setup.exe`, WebView2 bootstrapper, installation par utilisateur,
  désinstalleur propre, raccourcis, association de protocole (http/https optionnel).
- Linux : manifest Flatpak, AppStream/metainfo, icône, permissions minimales,
  build reproductible, `.flatpak` bundle.
- CI GitHub Actions : build Windows + Flatpak, artefacts signés (plus tard).
- Mises à jour : Tauri updater (Windows), Flathub (Linux).

### Phase 5 — Confort « Safari » *(6–9 j)*

- Vue d'ensemble des onglets (grille), barre latérale, onglets verticaux (option).
- Glisser un onglet hors de la fenêtre → nouvelle fenêtre.
- Web apps (ouvrir un site dans sa propre fenêtre, icône, démarrage auto).
- Picture-in-Picture, lecteur média flottant, plein écran vidéo.
- Partager, imprimer, exporter en PDF.
- **Thèmes 100 % custom** : éditeur visuel (color pickers, sliders rayons/omissions/espacement, polices), aperçu live, export/import `.plazm-theme` (JSON), galerie intégrée, thème par défaut modifiable, reset usine ; variables CSS complètes (`--bg`, `--panel`, `--accent`, `--radius`, `--shadow`, `--font-*`, etc.).
- Remplissage automatique (Credential Manager Windows / Secret Service Linux),
  générateur de mots de passe. *(Vault chiffré local, pas de cloud.)*

### Phase 6 — Durcissement 1.0 *(continu)*

- Fuzzing de l'IPC, revue des capabilities Tauri, CSP stricte.
- Tests d'accessibilité (lecteur d'écran, navigation clavier complète).
- Localisation fr/en, documentation utilisateur, page de première exécution.
- Télémétrie : aucune. Crash reports : locaux, opt-in, jamais envoyés automatiquement.
- Signature de code Windows, publication Flathub.

**Total indicatif jusqu'à une 1.0 crédible : 30–45 j effectifs.**

---

## 6. Matrice de fonctionnalités

| Fonction | P1 | P2 | P3 | P5 | Notes |
|---|---|---|---|---|---|
| Onglets + glisser-déposer | ✅ | | | | |
| Barre unifiée + autocomplétion | ✅ | | | | popup dédié |
| Historique / favoris | ✅ | | | | FTS5 |
| **Téléchargements (panneau, pause/reprise, auto-accept)** | ✅ | ✅ | | | reprise + liste blanche/noire |
| **Suggestions omnibox gérables (add/del/edit inline + page réglages)** | ✅ | | | | persistance + sync live |
| **Plein écran 100 % (kiosque, chrome masqué, raccourcis actifs)** | ✅ | | | | ADR-014 pour raccourcis |
| **Navigateur par défaut (bouton réglages, registre/xdg, toast)** | ✅ | | | | détection + ré-application auto |
| **Notifications + arrière-plan (system tray, process persistant)** | ✅ | | | | fin DL, MAJ, permissions ; réglage on/off |
| Session / mode privé | ✅ | | | | |
| Bloqueur + cosmétique | | ✅ | | | 2 backends |
| Rapport de confidentialité | | ✅ | | | local |
| Mode lecture | | ✅ | | | |
| Groupes / profils | | ✅ | | | |
| Suspension d'onglets | | | ✅ | | cœur du gain RAM |
| Vue d'ensemble / sidebar | | | | ✅ | |
| Web apps | | | | ✅ | |
| PiP / plein écran vidéo | | | | ✅ | |
| **Thèmes 100 % custom (éditeur visuel, export/import JSON, galerie)** | | | | ✅ | variables CSS complètes |
| Mots de passe | | | | ✅ | OS keychain |
| Extensions | | | | | hors v1 (Windows, expérimental) |
| Sync cloud | | | | | hors v1 |

---

## 7. Budgets de performance (portes de sortie)

Mesurés sur une machine de référence (à figer) : Windows 11, 16 Go, SSD ;
Linux Fedora, Flatpak, Wayland.

**Métrique mémoire de référence : les octets privés** (Windows,
`PrivateMemorySize64` sommés sur l'arbre de process app + `msedgewebview2`) et le
**PSS** sous Linux. Le *working set* n'est qu'indicatif : il recompte les pages
partagées dans chaque process et gonfle artificiellement le total (+40 % mesuré
sur le spike). Une porte de sortie ne peut pas être évaluée sur le working set.

| Métrique | Cible | Limite acceptable | Méthode |
|---|---|---|---|
| Démarrage à froid → première peinture du chrome | ≤ 700 ms | 1 200 ms | timestamp `spike_ready` + capture, 5 lancements |
| Démarrage chaud | ≤ 400 ms | 800 ms | idem, WebView2 déjà initialisé |
| Ouverture d'un onglet (vide) | ≤ 120 ms | 250 ms | instrumentation Rust (`creationMs`) |
| Frappe → suggestion affichée | ≤ 50 ms (p95) | 100 ms | trace UI |
| Bascule d'onglet | ≤ 60 ms | 120 ms | trace |
| Octets privés, 1 onglet (site léger) | ≤ 350 Mo | 500 Mo | `spike/measure.ps1` (arbre de process) |
| Octets privés, 10 onglets dont 8 suspendus | ≤ 700 Mo | 1 000 Mo | idem / `smem` |
| PSS 10 onglets Linux | ≤ 800 Mo | 1 100 Mo | `smem -P plasma-web` |
| Octets privés au repos, 0 onglet chargé | ≤ 180 Mo | 260 Mo | idem |
| Working set (indicatif, non bloquant) | ≤ 1 000 Mo à 10 onglets | — | idem, pour comparaison avec les navigateurs |
| Taille installateur Windows | ≤ 8 Mo | 15 Mo | fichier |
| Taille Flatpak (hors runtime) | ≤ 20 Mo | 40 Mo | bundle |

### 7.1 Étalon Phase 0 (référence provisoire, non représentative)

Machine : Windows 11 build 26100, **Intel N150 virtualisé, 7,7 Go, pas de GPU
dédié**, écran 1920×1080 à 125 %, WebView2 158.0.4370.61, build `release`,
**aucune suspension d'onglet**. Mesures du 2026-12-12 (`spike/bench-release.ps1`,
`spike/measure.ps1`) : c'est le plancher « mauvais cas », pas la cible.

| Onglets | Démarrage (ms) | Création moyenne (ms) | Privés (Mo) | Working set (Mo) | Process |
|---|---|---|---|---|---|
| 0 | 770 | — | 158 | 352 | 7 |
| 1 | 692 | 150 | 204 | 441 | 8 |
| 3 | 816 | 169 | 259 | 567 | 10 |
| 10 | 774 | 165 | 421 | 968 | 17 |
| 24 (test de charge) | 843 | 180 | 754 | 1 717 | 31 |

Démarrage **à froid** (jamais lancé depuis le boot) : **2 044 ms** sur cette
machine. Les cibles ci-dessus supposent le matériel de référence : elles restent
à re-mesurer avant toute communication publique.

> Les chiffres « cible » sont des objectifs, pas des engagements publics.
> Aucun chiffre ne sera communiqué sans mesure reproductible jointe.

---

## 8. Risques

| # | Risque | P | I | Mitigation | Plan B |
|---|---|---|---|---|---|
| R1 | API multiwebview instable → build cassé | Haute | Haut | pin exact, crate isolé, CI quotidienne | `WebviewWindow` par onglet |
| R2 | Wayland/Flatpak : positionnement ou focus cassé | Moyenne | Haut | spike Phase 0 | X11 via XWayland documenté, ou plan B |
| R3 | Overlays impossibles au-dessus du contenu | Haute | Moyen | menus natifs + popups | chrome plein écran si z-order OK |
| R4 | Mémoire WebView2 décevante | Moyenne | Haut | suspension, profil partagé, mesures | communication honnête + suspension agressive |
| R5 | DRM/visio absents sous Linux | Certaine | Moyen | documenter | recommandation du navigateur système |
| R6 | Bloqueur moins efficace que uBO (Safari JSON) | Moyenne | Moyen | adblock-rust côté Windows, règles custom | mode « filtrage réseau local » (hors v1) |
| R7 | Perte de données (session/SQLite) | Faible | Très haut | WAL, écritures transactionnelles, backups | export/import JSON |
| R8 | SmartScreen / signature absente | Certaine | Moyen | documentation | certificat avant diffusion large |
| R9 | Complexité de l'auto-update | Moyenne | Moyen | Tauri updater + Flathub | mise à jour manuelle assumée |
| R10 | Dérive du périmètre | Haute | Haut | ce document + AGENTS.md | revue mensuelle |
| R11 | System tray / arrière-plan instable (Wayland, GNOME, KDE) | Moyenne | Moyen | abstraction `platform::tray`, tests X11/Wayland, fallback sans tray | désactiver par défaut sur Linux, documenter |
| R12 | « Navigateur par défaut » non persistant ( màj Windows, politiques IT ) | Moyenne | Faible | ré-application au démarrage, toast si échec, lien « Paramètres Windows » | ne pas promettre, bouton manuel seulement |

---

## 9. Sécurité et vie privée

- La webview chrome ne charge **que** des assets locaux (`tauri://localhost`), CSP
  `default-src 'self'`, pas de `unsafe-eval`, pas de contenu distant.
- Les webviews de contenu n'ont **aucune** capability Tauri : pas d'IPC, pas d'accès
  aux commandes. L'IPC passe par des messages explicites médiés par Rust.
- Capabilities Tauri minimales, une par commande, scopées.
- Mode privé : profil moteur séparé, détruit à la fermeture, aucune écriture disque
  (sauf réglages globaux), pas de reprise de session.
- Listes de filtres et mises à jour : HTTPS, signatures/hashs vérifiés, opt-out.
- Aucune télémétrie. Les crash reports restent locaux.
- Effacement des données par origine (cookies, stockage, cache) exposé dans l'UI.

---

## 10. Tests

| Niveau | Périmètre | Outils |
|---|---|---|
| Unitaires Rust | store, politique de suspension, parseur d'URL, adblock, **téléchargements (états, auto-accept), suggestions (CRUD), thèmes (validation JSON), navigateur par défaut (registre/xdg), system tray (menu, persistance)** | `cargo test` |
| Intégration Rust | migrations, reprise de session, IPC, **suspension onglet en téléchargement, process persistant (ExitRequested → prevent), notifications natives** | `cargo test`, base temporaire |
| UI | composants chrome, clavier, focus, **panneau téléchargements, éditeur thème, omnibox suggestions inline, réglages (navigateur par défaut, arrière-plan, notifications)** | Vitest + Testing Library |
| E2E | scénarios réels (naviguer, onglets, télécharger, **plein écran 100 % + raccourcis, thème custom appliqué, navigateur par défaut, system tray + notifications**) | Playwright + WebDriver moteur (si dispo) |
| Manuels | matrice OS × Wayland/X11 × DPI × thème, **tray GNOME/KDE, registre default browser** | checklist `docs/QA.md` (Phase 4) |
| Perf | budgets §7 | script `bench/` + CI nightly |

Matrice minimale : Windows 10 22H2, Windows 11 ; Ubuntu 24.04 (X11 + Wayland),
Fedora 42+ ; échelles 100/125/150/200 %, thème clair/sombre, FR/EN.

---

## 11. Packaging : esquisse

### Windows (NSIS)

```jsonc
// tauri.conf.json (extrait)
"bundle": {
  "targets": ["nsis"],
  "windows": {
    "webviewInstallMode": { "type": "downloadBootstrapper" },
    "nsis": { "installMode": "currentUser", "displayLanguageSelector": false }
  }
}
// NSIS custom : écriture registre HKCU\Software\Clients\StartMenuInternet\PlazmBrowser
// + association http/https/ftp ; bouton « Définir par défaut » appelle
// `tauri::plugin::shell::open("ms-settings:defaultapps")` ou clé registre directe
```

### Linux (Flatpak)

```yaml
app-id: com.plasmaweb.Browser
runtime: org.gnome.Platform
runtime-version: '51'
sdk: org.gnome.Sdk
command: plasma-web
finish-args:
  - --share=network
  - --socket=wayland
  - --socket=fallback-x11
  - --share=ipc
  - --device=dri
  - --socket=pulseaudio
  - --filesystem=xdg-download
  - --talk-name=org.freedesktop.Notifications
  - --talk-name=org.freedesktop.portal.Secret
  - --talk-name=org.freedesktop.portal.Background
  - --talk-name=org.kde.StatusNotifierWatcher  -- system tray (KDE)
  - --talk-name=org.ayatana.StatusNotifierWatcher  -- system tray (GNOME/Unity)
modules:
  - name: plasma-web
    buildsystem: simple
    build-commands:
      - install -Dm755 plasma-web /app/bin/plasma-web
      - install -Dm644 com.plasmaweb.Browser.desktop /app/share/applications/...
      - install -Dm644 com.plasmaweb.Browser.metainfo.xml /app/share/metainfo/...
    sources:
      - type: file
        path: ../../target/release/plasma-web
```

> Le binaire Linux sera compilé dans le SDK GNOME 51 (pas en cross-compilation
> depuis Windows) pour garantir la compatibilité des symboles.

---

## 12. Hors périmètre v1 (assumé)

- Moteur de rendu maison, fork de Chromium/WebKit.
- Chrome Web Store complet, sync de compte, paiements, extensions mobiles.
- Streaming DRM garanti (surtout Linux), visioconférence sous Flatpak.
- Version macOS/iOS/Android.
- IA intégrée, assistant, résumé de pages (au mieux plugin local plus tard).

---

## 13. Prochaines étapes

1. ~~Valider ce plan~~ — **fait le 2026-12-12** : nom **Plasma Web**, logo boule plasma, Windows d'abord.
2. ~~Spike multi-webviews~~ — **fait le 2026-12-12** : GO conditionnel, voir
   `docs/SPIKE-RESULTS.md`. Restent ouverts : Wayland/Flatpak, hook clavier global,
   fermeture de l'overlay au clic extérieur.
3. Installer les prérequis manquants : **Node 22 LTS et Git** (Phase 1).
4. Démarrer la Phase 1 : squelette `src-tauri` + `crates/plasmaweb-core` + `ui/`,
   avec en priorité le hook clavier (`Ctrl+L` depuis le contenu) et le test de
   non-régression « invoke depuis une page distante → refusé ».

### Décisions acquises (2026-12-12)

- Nom : **Plasma Web** ; logo : boule plasma (production en Phase 4, avant diffusion).
- Plateforme : **Windows d'abord**, Linux/Flatpak ensuite.
- Démarche : Phase 0 (spike) avant toute fonctionnalité produit.

### Questions ouvertes pour le commanditaire
- Le bloqueur de publicité doit-il être actif par défaut (comme Helium) ou opt-in ?
- Faut-il un mode « Safari-like » strict (barre unifiée, onglets compacts) ou une UI
  configurable dès la v1 ?
- Contrainte de distribution : Flathub public, ou bundle `.flatpak` privé ?
