# Recherche technique — Plasma Web

**Date de la recherche : 2026-12-12.**
Toutes les affirmations sont marquées :

- **[V]** vérifié sur une source primaire (doc officielle, code source, PR, release) ;
- **[S]** source secondaire crédible (blog, retour d'expérience) ;
- **[I]** inférence ou recommandation de notre part ;
- **[?]** à vérifier pendant le spike / à re-vérifier avant décision finale.

---

## 1. Choix de la pile : Tauri v2 + webviews natives

### 1.1 Multi-webviews

Tauri v2 expose une API de *child webviews* dans une même fenêtre :

```rust
// tauri = { version = "2", features = ["unstable"] }
let window = tauri::Window::builder(app, "main").build()?;
let content = window.add_child(
    tauri::webview::WebviewBuilder::new("tab-1", WebviewUrl::External(url)),
    LogicalPosition::new(0., 74.),
    LogicalSize::new(w, h - 74.),
)?;
```

- `Window::add_child` est disponible **uniquement avec la feature `unstable`** et sur desktop. La webview est « une couche native, pas un enfant DOM » : sa position et sa taille sont gérées manuellement via `set_bounds`, `set_position`, `set_size`, `show`, `hide`, `set_focus`, `reparent`. **[V]** (`docs.rs/tauri/2.13.0/tauri/webview/struct.Webview.html`, `struct.Window.html`)
- `set_auto_resize(true)` fait suivre les proportions lors du redimensionnement de la fenêtre ; sinon rien ne bouge. **[V]**
- **Piège Windows documenté** : `add_child` (et la lecture des cookies) **bloque** s'il est appelé depuis une commande synchrone ou un handler d'événement (deadlock WebView2, wry#583). Il faut des commandes `async` / des threads séparés. **[V]**
- L'API est instable : épingler la version mineure exacte de Tauri et isoler les appels dans un seul crate (`engine`). **[I]**
- `with_webview` donne accès au handle natif (WebView2 / WebKitGTK) mais la doc avertit que `webview2-com`, `webkit2gtk`, etc. peuvent changer en release mineure → **pin obligatoire**. **[V]**

### 1.2 Historique Linux : GTK3/WebKitGTK 4.1 → GTK4/WebKitGTK 6.0

- wry a migré vers **webkitgtk-6.0** (GTK4) : PR wry#1530, fusionnée. **[V]**
- Tauri a fusionné la migration Linux GTK4 + WebKitGTK 6.0 (PR tauri#14684, ouverte 2025-12-14, **mergée 2026-01-15**, label *breaking change*). **[V]**
- **Constaté le 2026-12-12** : Tauri **2.13.0** + wry **0.58.2** + tao **0.38.0** résolvent
  `gtk 0.19` + `webkit2gtk 3.1.0`, c'est-à-dire **GTK3 + WebKitGTK 4.1**, pas GTK4/6.0.
  La migration GTK4 est dans `dev` mais n'est pas encore dans cette release. **[V]** (`Cargo.lock` du spike)
- Conséquence : le backend Linux de la v1 sera GTK3/WebKitGTK 4.1 ; les APIs GTK4
  (`gtk::Fixed` moderne, libadwaita) ne seront pas disponibles tant que la migration
  n'est pas publiée. Le runtime GNOME 51 fournit bien 4.1, donc le Flatpak reste faisable. **[I]**
- Le runtime Flatpak GNOME 51 contient **les deux** : `libwebkit2gtk-4.1.so.0.24.4` et
  `libwebkitgtk-6.0.so.4.19.4` (WebKitGTK 2.54.1). Les deux chemins sont packageables. **[V]**
  (inspection du runtime, 2026-10-15, doc Dailies)

### 1.5 Constats du spike Windows (2026-12-12)

Mesures sur Windows 11 24H2, Intel N150 virtualisé, 7,7 Go, 125 %, build **debug** :

- La fenêtre + le chrome + 3 webviews de contenu fonctionnent ; les bounds sont corrects
  (96 px logiques → 120 px physiques à 125 %). **[V]** (capture `release-3tabs.png`)
- 10 onglets ouverts tiennent dans la barre (compression CSS), sans débordement à 10. **[V]**
  (`release-10tabs.png`)
- Démarrage → chrome prêt : **692–816 ms à chaud, 2 044 ms à froid** (release, machine
  N150 virtualisée) ; création d'onglet : **165 ms en moyenne** (133–219 ms), identique
  en debug. **[V]** (`bench-release.ps1`)
- Mémoire en octets privés, sans aucune suspension : **158 Mo** (0 onglet), **204 Mo** (1),
  **259 Mo** (3), **421 Mo** (10), **754 Mo** (24). Working set correspondant : 352 / 441 /
  567 / 968 / 1 717 Mo — l'écart de ~40 % entre les deux métriques est le fait des pages
  partagées comptées par process. **[V]** (`measure.ps1`)
- Debug et release ne se comparent pas directement : c'est le contenu des pages qui
  domine la mémoire (10 onglets debug avec Wikipédia + MDN = 614 Mo privés ; 10 ×
  example.com en release = 421 Mo). Comparer toujours à jeu de pages identique. **[V]**
- Fermer 6 onglets ramène la mémoire au niveau de repos (216 vs 204 Mo privés) et le
  nombre de process à 8 : **aucune webview orpheline**. **[V]** (mode `PW_SPIKE_CHURN`)
- L'overlay (fenêtre séparée, `always_on_top`) s'affiche au-dessus du contenu, mais **seulement
  après avoir réaffirmé le topmost** ; `always_on_top(true)` à la création ne suffit pas,
  `set_always_on_top(true)` après `show()` suffit. **[V]** (`release-overlay.png`)
- Le pont IPC Tauri est présent dans les pages distantes (`__TAURI_INTERNALS__` = object),
  mais `invoke("spike_stats")` est **refusé** sur example.com, wikipedia.org et MDN. **[V]**
- Toujours pas de hook clavier global : Ctrl+L ne fonctionne que quand le chrome a le focus. **[V]**
- Sortie propre (WM_CLOSE) : aucun process de l'app ni du runtime ne reste. Compter par nom
  d'image est un piège : des `msedgewebview2` de `SearchHost.exe` faussent le résultat. **[V]**

### 1.3 Limites connues du multi-webview

| Limite | Détail | Impact | Statut |
|---|---|---|---|
| Feature `unstable` | API non garantie entre mineures | build cassé à la mise à jour | **[V]** → pin |
| Child webviews = couches natives | pas de DOM partagé, pas de z-index DOM | overlays à gérer autrement | **[V]** |
| Linux X11 vs Wayland | `build_as_child` historique « X11 only » ; le chemin `build_gtk` + `gtk::Fixed` est requis pour Wayland | risque Flatpak/Wayland | **[?]** spike |
| Positionnement Linux | bugs historiques de positionnement (`tauri#10420`), corrigés via `gtk::Fixed` dans tao | layouts faux | **[S]** |
| Focus / z-order | le focus clavier et l'ordre des couches sont gérés par l'OS | bugs de focus entre chrome et contenu | **[S]** |
| Popups / menus | un `<select>` ou un dropdown HTML ne peut pas déborder de la webview chrome | UX cassée (voir §6) | **[I]** |

**Décision de repli** si le spike échoue : une `WebviewWindow` par onglet (API stable, sans `unstable`), empilées et synchronisées pour imiter une fenêtre unique. Coût : plus de code de gestion de fenêtres, transitions visibles, mais chemin stable et éprouvé. **[I]**

### 1.4 Mémoire : ce qu'il faut attendre

- Tauri n'est pas magique : WebView2 crée des process renderer comme Chromium. Le gain vient du **runtime partagé** (pas d'Electron embarqué) et du binaire applicatif léger. Benchmark Tauri : ~172 Mo pour 6 fenêtres vs ~409 Mo pour Electron ; bundle ~8,6 Mio vs ~244 Mio. **[S]** (blog Tauri, à re-mesurer nous-mêmes)
- WebView2 : partager **un seul `CoreWebView2Environment`** entre les onglets, profil dans `%LOCALAPPDATA%`, ne pas désactiver le GPU en production. **[V]** (doc Microsoft)
- Suspension d'onglet Windows : `ICoreWebView2_19::SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW)` et `TrySuspendAsync` (runtime ≥ 1.0.1901). **[V]**
- Suspension Linux : WebKitGTK sait sérialiser l'état d'une vue (`webkit_web_view_get_session_state` / `restore_session_state`, depuis 2.12), ce qui permet de **détruire** la webview et de la recréer à l'identique. **[V]**
- Modèle de process WebKitGTK : un process web par vue (pas d'isolation de site par défaut), réseau et GPU séparés. Conséquence : détruire la vue libère réellement la mémoire. **[S]**

---

## 2. Blocage de publicités et de traqueurs

- **adblock-rust** (Brave) : moteur réseau + cosmétique + syntaxe uBO + conversion au format *Safari content blocking* (feature `content-blocking`). **[V]** (README + `src/content_blocking.rs`)
- Limites de la conversion Safari : `$ping`, `$websocket`, `$other` sont abandonnés (≈62 règles sur EasyList/EasyPrivacy de 2026-09-27) ; les scriptlets et le filtrage HTML ne sont pas exprimables nativement. **[V]** (issue adblock-rust#731)
- **WebView2** : `AddWebResourceRequestedFilterWithRequestSourceKinds` est nécessaire pour intercepter aussi les iframes cross-origin ; l'ancien `AddWebResourceRequestedFilter` les rate. **[V]** (doc Microsoft)
- **WebKitGTK** : `WebKitUserContentFilterStore` + JSON au format Safari (`webkit.org/blog/3476`). Les filtres sont compilés par le moteur → coût quasi nul au chargement. **[V]**
- Conséquence d'architecture : **une seule liste source**, deux backends de compilation (adblock-rust pour Windows, JSON content-blocking pour Linux). Les statistiques (requêtes bloquées, domaines) sont agrégées côté Rust pour le « rapport de confidentialité ». **[I]**

---

## 3. Packaging Linux (Flatpak)

- Runtime cible : **`org.gnome.Platform//51`** (SDK `org.gnome.Sdk//51`). Contient GTK 4.24, libadwaita 1.10, WebKitGTK 2.54.1 (API 6.0 **et** 4.1 conservée), GStreamer. **[V]**
- GNOME 48 est EOL sur Flathub depuis 2026-03-24 ; 49 arrive en fin de vie → **51** est le bon choix, 50 en repli. **[V]**
- Codecs : le runtime de base ne fournit pas H.264/AAC ; il faut l'extension `org.freedesktop.Platform.codecs-extra//26.08-extra`. **[V]**
- Permissions minimales : `--socket=wayland`, `--socket=fallback-x11`, `--share=ipc`, `--device=dri`, `--socket=pulseaudio`, `--share=network`, `--filesystem=xdg-download` (téléchargements), notifications. **[I]** d'après les manifestes GNOME.
- **Mesures dans le runtime GNOME 51** (sonde WebKitGTK, 2026-10-13) : H.264/AAC/HEVC/AV1 OK avec l'extension codecs ; **`RTCPeerConnection` absent**, **EME (`requestMediaKeySystemAccess`) absent**, **WebAuthn (`PublicKeyCredential`) absent**. **[V]** (doc Copper Linux)
- Donc : visio (Meet/Teams) et Netflix **ne fonctionneront pas** dans le Flatpak tel quel. À documenter comme limite, pas comme bug. **[I]**
- `WebKitGTK` peut utiliser le Secret Service via portail (`org.freedesktop.portal.Secret`) : stockage des mots de passe possible, mais l'accès direct à `libsecret` est préférable hors sandbox. **[?]** à tester.

---

## 4. Packaging Windows

- **NSIS** produit un `*-setup.exe` ; WiX produit un `.msi` (Windows uniquement). Cible demandée : NSIS. **[V]** (`tauri.app/distribute/windows-installer`)
- WebView2 **Evergreen** est préinstallé sur Windows 10/11 récents ; le bootstrapper Tauri télécharge le runtime s'il manque (petit installateur, première installation plus lente). **[V]**
- Extension navigateur : `CoreWebView2Profile.AddBrowserExtensionAsync(path)` existe (runtime récent), mais la compatibilité réelle avec le Chrome Web Store n'est pas garantie. **[V]** pour l'API, **[?]** pour la compatibilité.
- DRM : WebView2 gère Widevine/PlayReady, mais Netflix exige VMP → échec probable. **[S]**
- Signature de code : non disponible pour l'instant → SmartScreen affichera un avertissement. À prévoir avant diffusion large. **[I]**

---

## 5. Fonctionnalités « Safari » à reproduire

Source : documentation Apple + comparatifs. **[S]**

Priorité quotidienne : barre unifiée (URL + recherche), onglets compacts, aperçu des onglets (grille), groupes d'onglets, profils, mode lecture, page de démarrage personnalisable, rapport de confidentialité, navigation privée, lecteur vidéo flottant (Picture-in-Picture), web apps, partage, remplissage automatique, favoris/historique en plein texte, glisser-déposer d'onglets, raccourcis clavier.

Non retenu pour la v1 : extensions façon App Store, Handoff/Continuité, iCloud sync.

### Concurrence étudiée

| Projet | Enseignement |
|---|---|
| **Helium** (Chromium, uBO intégré, hibernation, split view) | la barre de fonctionnalités « quotidiennes » à égaler |
| **Min** (Electron) | UI minimale + recherche plein texte dans l'historique = très apprécié |
| **Aero Browser** (Tauri v2 + WebView2, abandonné) | le doc de périmètre est le vrai livrable ; les popups WebView2 sont le point dur |
| **Copper Linux** (WebKitGTK 6.0, Flatpak) | mesures fiables des capacités du moteur en sandbox |

---

## 6. Overlays : le problème à ne pas sous-estimer

Une webview enfant est une **couche native** : elle ne peut pas être recouverte par du HTML
d'une autre webview. Trois familles de solutions :

1. **Menus natifs** (muda, via `tauri::menu`) pour le menu principal, les menus contextuels,
   le débordement d'onglets. Zéro problème de clipping, rendu OS. **[I]**
2. **Fenêtre popup dédiée** (sans décoration, transparente, `always_on_top`, fermée sur perte de focus)
   pour l'autocomplétion de la barre d'adresse, les suggestions, le sélecteur de profils.
   C'est ce que font plusieurs navigateurs basés webview. **[S]**
3. **Redimensionner temporairement la webview chrome** au-dessus de la zone de contenu
   (chrome plein écran, contenu en dessous). Nécessite un contrôle de z-order fiable → **non garanti**,
   à tester au spike. **[?]**

Décision par défaut : **1 + 2**, et 3 seulement si le spike prouve que le z-order est contrôlable.

Le retour d'expérience Aero confirme que le sujet des popups est « la décision d'architecture
qu'il faudrait défaire » : à traiter en Phase 0, pas en Phase 3. **[S]**

---

## 7. Sources principales

Consultées le 2026-12-12 :

- Tauri — `Window::add_child`, feature `unstable`, deadlock WebView2 : <https://docs.rs/tauri/latest/tauri/window/struct.Window.html>
- Tauri — `Webview` (`set_bounds`, `reparent`, `with_webview`, pinning) : <https://docs.rs/tauri/latest/tauri/webview/struct.Webview.html>
- Tauri — API JS webview, feature `unstable` : <https://tauri.app/reference/javascript/api/namespacewebview/>
- wry — README, child webviews (X11 only) : <https://github.com/tauri-apps/wry>
- wry — PR webkitgtk6 : <https://github.com/tauri-apps/wry/pull/1530>
- Tauri — PR GTK4/WebKitGTK 6.0 : <https://github.com/tauri-apps/tauri/pull/14684>
- Tauri — installeurs Windows : <https://tauri.app/distribute/windows-installer>
- Flatpak — runtimes : <https://docs.flatpak.org/en/latest/available-runtimes.html>
- Copper Linux — capacités mesurées de WebKitGTK en Flatpak : <https://github.com/copper-browser/copper-linux/blob/main/docs/engine.md>
- Dailies — inspection du runtime GNOME 51 : <https://github.com/Tim-van-Oudheusden/Dailies/blob/main/docs/research/stack-crossplatform.md>
- adblock-rust : <https://github.com/brave/adblock-rust> et issue #731
- WebKit — content blockers : <https://webkit.org/blog/3476/content-blockers-first-look/>
- WebKitGTK — migration GTK4 : <https://webkitgtk.org/reference/webkitgtk/stable/migrating-to-webkitgtk-6.0.html>
- Retour d'expérience Aero Browser : <https://joshbaker.gg/writeups/aero-browser-retro>

## 8. Questions ouvertes (à trancher par le spike)

1. `add_child` fonctionne-t-il correctement sous **Wayland** dans un Flatpak GNOME 51 ?
2. Le focus clavier circule-t-il proprement entre chrome et contenu (Tab, Ctrl+L, Échap) ?
3. Le z-order permet-il un overlay chrome au-dessus du contenu ?
4. Combien de RAM pour 1, 5, 10 onglets, avec et sans suspension ?
5. Quelle est la latence de création d'une webview (perçue à l'ouverture d'onglet) ?
6. `set_zoom` et le find-in-page sont-ils homogènes entre WebView2 et WebKitGTK ?
7. Quelle version exacte de Tauri embarque GTK4/WebKitGTK 6.0 côté Linux ?
