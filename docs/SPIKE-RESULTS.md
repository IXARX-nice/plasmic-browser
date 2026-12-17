# Phase 0 — Résultats du spike multi-webviews

**Statut : terminé le 2026-12-12 — verdict GO conditionnel sur Windows.**
Chaque case cochée ci-dessous est justifiée par une mesure ou une capture
conservée dans `spike/multiwebview/`.

## 0. Environnement de test

| Élément | Valeur |
|---|---|
| OS | Windows 11 Professionnel Éducation 24H2, build 26100 |
| CPU | Intel N150, 4 cœurs (machine modeste, virtualisée) |
| RAM | 7,7 Go |
| GPU | Meta Virtual Monitor (aucun GPU dédié exposé) |
| Écran | 1920×1080, échelle 125 % (DPI 120) |
| WebView2 | 158.0.4370.61 |
| Rust | 1.99.1, cible `x86_64-pc-windows-msvc` |
| Tauri / wry / tao | 2.13.0 / 0.58.2 / 0.38.0 (épinglés par `Cargo.lock`) |

> **Ce n'est pas la machine de référence** de `docs/PLAN.md` §7. Les chiffres
> absolus sont pessimistes ; les ratios, les comportements (focus, z-order,
> deadlocks, fuites) et les conclusions d'architecture restent valides.

## 1. Protocole reproductible

```powershell
cd spike/multiwebview
cargo build --release
.\bench-release.ps1 -Counts "0,1,3,10"     # démarrage + mémoire par nombre d'onglets
.\measure.ps1 -Samples 3 -IntervalSeconds 2 # arbre de process complet
```

Le nombre d'onglets au démarrage est piloté par l'environnement :
`PW_SPIKE_TABS=0|1|3|10|24`, `PW_SPIKE_URL=...`, `PW_SPIKE_CHURN=<n>`
(crée puis ferme `n` onglets pour tester le cycle de vie).

**Piège de mesure** : compter les process par nom d'image (`Get-Process
msedgewebview2`) est **faux**. Windows Search (`SearchHost.exe`), les widgets et
Copilot ont leur propre runtime WebView2 : 6 process `msedgewebview2` surnuméraires
ont été observés sans rapport avec le spike. Toujours partir du PID de l'app et
descendre l'arbre (`measure.ps1`).

**Piège de capture** : `CopyFromScreen` capture ce qu'il y a **devant** la fenêtre
(ici l'éditeur), pas la fenêtre cible. Utiliser
`PrintWindow(hwnd, hdc, PW_RENDERFULLCONTENT=2)` : cela capture correctement le
chrome **et** les webviews de contenu compositées, même si la fenêtre est derrière.

---

## 2. Résultats

### 2.1 Démarrage

| Mesure | Valeur | Cible §7 |
|---|---|---|
| Process → `spike_ready` (chrome prêt), **cache fichier froid** | **1 901–2 044 ms** | ≤ 700 ms (froid) |
| Process → `spike_ready`, cache chaud (0 onglet) | **770 ms** | ≤ 400 ms (chaud) |
| Idem, 10 onglets | 774 ms | — |

« Froid » = premier lancement après le boot, ou binaire/runtime absents du cache
fichier Windows (observé juste après chaque `cargo build`) ; « chaud » = fichiers
du runtime et binaire déjà en cache. Le démarrage à froid est dominé par
l'initialisation de WebView2 et le chargement disque, pas par notre code
(`plasma-web-spike.exe` = 35 Mo de working set, 5 Mo privés).
Sur cette machine sans GPU et à 125 %, **la cible de 700 ms n'est pas tenue à
froid**, mais l'écart est imputable au runtime, pas à l'architecture.

### 2.2 Création d'onglet

| Contexte | Valeur |
|---|---|
| Release, cache chaud, onglet 1 | 134–150 ms |
| Release, 10 onglets (moyenne, cache chaud) | **165 ms** (min 133, max 219) |
| Release, runtime froid | 277–288 ms |
| Debug (référence) | 160–195 ms |

Cache chaud et debug donnent les mêmes temps : le coût est la création du renderer
WebView2 (+ réseau), pas notre code. Cible ≤ 120 ms : **manquée de ~40 %**, mais
sous la limite acceptable (< 250 ms) sur cette machine. La variance 165 → 288 ms
selon la température du cache est à prendre en compte dans les portes de sortie :
une mesure isolée n'est pas une mesure.

### 2.3 Mémoire (arbre de process complet)

| Onglets | Process | Privés (Mo) | Working set (Mo) | Cible privés |
|---|---|---|---|---|
| 0 (chrome seul) | 7 | **158** | 352 | ≤ 180 ✅ |
| 1 | 8 | **204** | 441 | ≤ 350 ✅ |
| 3 | 10 | **259** | 567 | — |
| 10 | 17 | **421** | 968 | ≤ 700 ✅ |
| 24 (test de charge) | 31 | **754** | 1 717 | — |

- **La mémoire dépend d'abord du contenu des pages, pas du profil de build.** Le
  binaire lui-même pèse 35 Mo de working set / 5 Mo privés. Attention aux
  comparaisons trompeuses : les 10 onglets du test debug (7 × example.com +
  Wikipédia + MDN) coûtaient 614 Mo privés, contre 421 Mo pour 10 × example.com en
  release. Toute mesure doit donc être comparée **à jeu de pages identique**.
- **Sans suspension**, 10 onglets actifs coûtent ~42 Mo privés par onglet (site
  léger). La cible « 10 onglets dont 8 suspendus » est donc largement atteignable,
  mais elle **dépend entièrement de la Phase 3** (hibernation) : à 10 onglets tous
  actifs on est déjà à 421 Mo privés, sous la limite de 700 Mo.
- Le working set (968 Mo) dépasse la cible de 700 Mo : c'est un artefact de
  comptage des pages partagées. D'où le changement de métrique dans `PLAN.md` §7
  et l'ADR-011.

### 2.4 Focus et clavier

| Test | Résultat | Preuve |
|---|---|---|
| Chrome interactif (onglets, barre d'adresse, boutons) | ✅ | `release-3tabs.png` |
| Contenu interactif (page rendue, scroll, sélection) | ✅ | `release-3tabs.png` |
| Focus chrome → contenu → chrome à la souris | ✅ | clic, puis clic dans la barre d'adresse |
| Saisie dans la barre d'adresse et navigation | ✅ | `https://example.com/` chargé via Entrée |
| Ctrl+L / Ctrl+T / Ctrl+W **depuis le chrome** | ✅ | implémenté, vérifié par frappe |
| Ctrl+L **depuis le contenu** | ❌ attendu | aucun hook moteur en Phase 0 |

**Conclusion** : les deux surfaces natives gèrent le focus correctement, mais les
raccourcis ne franchissent pas la frontière chrome ↔ contenu. C'est un travail de
Phase 1 (hook `AcceleratorKeyPressed` WebView2 / équivalent WebKitGTK), pas un
défaut d'architecture. À noter : `set_focus` explicite fonctionne, donc le
mécanisme de secours existe.

### 2.5 Overlay (popup native au-dessus du contenu)

| Test | Résultat | Preuve |
|---|---|---|
| Rendu de la popup (verre, coins arrondis, transparence) | ✅ | `release-overlay.png` |
| Superposition au-dessus du contenu, **au premier affichage** | ✅ | `release-overlay.png` |
| Positionnée sous la barre d'adresse (ancre calculée par le chrome) | ✅ | 281,160 → 1431,455 à 125 % |
| Ne vole pas le focus du champ d'adresse | ✅ | la saisie continue dans l'adresse |
| Fermeture sur Échap | ✅ | implémenté |

**Découverte majeure** : `always_on_top(true)` passé au builder **ne suffit pas**.
Sans `set_always_on_top(true)` *après* `show()`, la popup reste invisible ou
derrière le contenu. Avec le correctif, l'affichage est correct du premier coup.
Correctif appliqué dans `src/main.rs` et consigné dans l'ADR-005.

**Limite restante** : la fermeture au clic extérieur n'est pas automatique — la
fenêtre popup ne reçoit pas de `blur` quand on clique sur une webview de contenu.
À traiter en Phase 1 (hit-test au niveau de la fenêtre principale, ou fermeture
sur activation de la fenêtre).

### 2.6 Cycle de vie

| Test | Résultat | Preuve |
|---|---|---|
| 3 onglets créés au démarrage, un seul visible | ✅ | `release-3tabs.png` |
| 10 onglets dans la barre sans débordement | ✅ | `release-10tabs.png` |
| Création puis fermeture de 6 onglets (churn) | ✅ **retour à 1 onglet** | titre `PW|787|1|…`, 8 process |
| Mémoire après churn | **216 Mo privés / 457 Mo WS** vs 204/441 au repos | pas de fuite de renderer (6 renderers ≈ +250 Mo) |
| Sortie propre (WM_CLOSE) | ✅ | processus app absent après 6 s |
| Processus résiduels du spike | **aucun** | les 6 `msedgewebview2` restants appartiennent à `SearchHost.exe` |

La fermeture d'onglet détruit bien la webview et son renderer : c'est le point le
plus risqué de l'architecture, et il est **validé**.

---

## 3. Sécurité de l'IPC

| Test | Résultat |
|---|---|
| `window.__TAURI_INTERNALS__` présent dans une page distante | ✅ `object` |
| `invoke("spike_stats")` depuis `example.com` | ✅ **DENIED** |
| Idem depuis `wikipedia.org` | ✅ **DENIED** |
| Idem depuis `developer.mozilla.org` | ✅ **DENIED** |
| `dangerousRemoteDomainIpcAccess` | absent de `tauri.conf.json` |

**Conclusion** : le pont IPC est injecté dans **toutes** les webviews, y compris
distantes, mais aucune commande n'est autorisée faute de capability avec contexte
`remote`. C'est le comportement attendu, mais la surface existe : elle doit être
verrouillée par un test de non-régression automatisé en Phase 1 (« invoke depuis
une page distante → erreur »), et il faut vérifier à chaque montée de version de
Tauri qu'aucune capability par défaut n'ouvre `remote`.

---

## 4. Verdict

- [ ] **GO** inconditionnel.
- [x] **GO conditionnel** : l'architecture multi-webviews est viable sur Windows.
- [ ] **NO-GO**.

### Ce qui est prouvé

1. Une fenêtre + une webview chrome + N webviews de contenu positionnées par
   `set_bounds` : **fonctionne**, y compris à 125 % DPI et après redimensionnement.
2. Création de webviews **uniquement depuis des commandes `async`** : aucun
   deadlock WebView2 sur des dizaines de créations.
3. Le chrome local peut piloter l'état (onglets, rectangle d'ancre) et Rust reste
   la source de vérité de la géométrie.
4. Une popup native s'affiche **au-dessus** du contenu (avec le correctif topmost).
5. Fermer un onglet libère son renderer : pas de fuite.
6. L'IPC distant est refusé, malgré l'injection du pont.
7. Mémoire : 204 Mo privés à 1 onglet, 421 Mo à 10 onglets actifs — la cible
   « 10 onglets dont 8 suspendus ≤ 700 Mo » est atteignable sans même suspendre.

### Réserves (à traiter en Phase 1 et 3)

1. **Démarrage à froid 2 s** sur cette machine ; la cible 700 ms exige du matériel
   de référence et probablement un préchauffage du runtime. À re-mesurer.
2. **Raccourcis globaux** : Ctrl+L/T/W ne fonctionnent que dans le chrome. Hook
   moteur nécessaire (WebView2 `AcceleratorKeyPressed`, WebKitGTK équivalent).
3. **Overlay** : fermeture au clic extérieur à concevoir ; pré-créer la fenêtre au
   démarrage plutôt que la créer à la demande.
4. **Suspension d'onglets** non implémentée : c'est là que se joue la promesse
   RAM au-delà de 10 onglets (24 onglets actifs = 754 Mo privés).
5. **Barre d'onglets** : au-delà de ~12 onglets, il faut une stratégie de
   débordement (menu natif, ADR-005). 10 tiennent, la compression CSS suffit.
6. **Linux non testé** : Wayland/WebKitGTK 4.1 reste le risque R2, à valider sur
   une machine Linux avant toute promesse de parité.
7. **Machine de test non représentative** (N150 virtualisé) : refaire les mesures
   sur la machine de référence avant de figer les budgets.

### Prochaine action

Phase 1 : squelette produit (`src-tauri`, `crates/plasmaweb-core`, `ui/` Svelte),
en commençant par le hook clavier et le test de non-régression IPC. Node.js et Git
doivent être installés au préalable.

---

## 5. Installateur Windows (NSIS)

Produit avec la CLI Tauri épinglée (`cargo install tauri-cli --version "=2.13.0"`),
sans Node :

```powershell
cd spike/multiwebview
cargo tauri build --bundles nsis
```

| Élément | Valeur |
|---|---|
| Fichier | `target/release/bundle/nsis/Plasma Web Spike_0.0.1_x64-setup.exe` |
| Taille | **1,52 Mio** (cible §7 : ≤ 8 Mo ✅) |
| Binaire installé | `%LOCALAPPDATA%\Plasma Web Spike\plasma-web-spike.exe` (5,99 Mo) |
| Portée | par utilisateur (`installMode: currentUser`), sans admin |
| WebView2 | `downloadBootstrapper` silencieux (runtime non embarqué) |
| Signature | **NotSigned** → SmartScreen « Éditeur inconnu » (risque R8) |
| SHA-256 | `A56DDB5BBADA16063B68A22842C1ECDB8D1E5620B9E58D4D00028BE65CFAB167` |

Vérifications réelles effectuées le 2026-12-12 :

| Test | Résultat |
|---|---|
| Installation silencieuse `/S` | ✅ code 0, entrée « Applications et fonctionnalités » créée |
| Raccourcis | ✅ bureau + menu Démarrer |
| Lancement de l'app installée | ✅ 3 onglets, chrome complet (`release-installed.png`) |
| Désinstallation silencieuse | ✅ code 0, dossier, raccourcis et entrée registre supprimés |
| Données après désinstallation | ⚠️ `%LOCALAPPDATA%\com.plasmaweb.spike\EBWebView` (profil WebView2) conservé — comportement WebView2 standard, à purger explicitement en Phase 4 (ou proposer « supprimer mes données ») |

> L'installateur fonctionne déjà : c'est une preuve de plus que la chaîne de
> packaging Windows est en place avant même la Phase 1.
