#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Plazm Browser — navigateur web rapide et sobre en RAM.
//!
//! Architecture : une fenêtre, une webview « chrome » locale en haut, une
//! webview de contenu par onglet. Toute création de webview passe par une
//! commande `async` (jamais dans `setup` synchrone ni dans un callback).
//!
//! Le chrome est la seule webview autorisée à charger du local ; les webviews
//! de contenu chargent des pages distantes et n'ont aucun accès IPC distant.

mod ota;
mod store;

use serde::Serialize;
use std::sync::Mutex;
use tauri::webview::{PageLoadEvent, WebviewBuilder};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Url, WebviewUrl, Window, WindowEvent,
};

/// Hauteur logique du chrome : barre d'onglets + barre d'outils.
const CHROME_H: f64 = 92.0;
const MIN_W: f64 = 760.0;
const MIN_H: f64 = 500.0;
/// Marqueur de commande transmise par le titre d'une page de contenu.
/// Canal unique disponible sans IPC (invariant 3) : le titre est lu par Rust.
const TITLE_MARK: &str = "\u{200b}PLAZM:";

/// Script injecté dans chaque webview de contenu.
///
/// Il ne peut pas appeler Rust : il encode les raccourcis dans le titre du
/// document, que Rust intercepte via `on_document_title_changed`.
const CONTENT_SCRIPT: &str = r##"
(() => {
  const MARK = '\u200bPLAZM:';
  const send = (cmd) => {
    const prev = document.title;
    document.title = MARK + cmd + ':' + Date.now();
    setTimeout(() => { if (document.title.startsWith(MARK)) document.title = prev; }, 160);
  };
  window.addEventListener('keydown', (e) => {
    if (e.altKey && e.key === 'ArrowLeft') { e.preventDefault(); history.back(); return; }
    if (e.altKey && e.key === 'ArrowRight') { e.preventDefault(); history.forward(); return; }
    const ctrl = e.ctrlKey || e.metaKey;
    if (!ctrl) return;
    const k = e.key.toLowerCase();
    if (k === 't') { e.preventDefault(); send(e.shiftKey ? 'reopentab' : 'newtab'); }
    else if (k === 'w') { e.preventDefault(); send('closetab'); }
    else if (k === 'l') { e.preventDefault(); send('focus'); }
    else if (e.key === 'Tab') { e.preventDefault(); send(e.shiftKey ? 'prevtab' : 'nexttab'); }
    else if (e.key >= '1' && e.key <= '9') { e.preventDefault(); send('tab' + e.key); }
    else if (k === '=' || k === '+') { e.preventDefault(); send('zoomin'); }
    else if (k === '-') { e.preventDefault(); send('zoomout'); }
    else if (k === '0') { e.preventDefault(); send('zoomreset'); }
    else if (k === 'r') { e.preventDefault(); location.reload(); }
  }, true);
  // Clic milieu / Ctrl+clic : ouvre le lien dans un nouvel onglet.
  const openLink = (a) => {
    if (!a || !a.href) return false;
    send('open:' + a.href);
    return true;
  };
  window.addEventListener('auxclick', (e) => {
    if (e.button !== 1) return;
    const a = e.target && e.target.closest ? e.target.closest('a[href]') : null;
    if (openLink(a)) e.preventDefault();
  }, true);
  window.addEventListener('click', (e) => {
    if (!e.ctrlKey && !e.metaKey) return;
    const a = e.target && e.target.closest ? e.target.closest('a[href]') : null;
    if (openLink(a)) e.preventDefault();
  }, true);
})();
"##;

struct AppState {
    inner: Mutex<Inner>,
    store: Mutex<store::Store>,
    pending: Mutex<Option<Pending>>,
}

struct Inner {
    next_id: u32,
    tabs: Vec<Tab>,
    active: Option<u32>,
    closed: Vec<String>,
    panel: bool,
    zoom: f64,
}

struct Tab {
    id: u32,
    label: String,
    url: String,
    title: String,
    loading: bool,
}

#[derive(Clone)]
struct Pending {
    version: String,
    asset: ota::UpdateAsset,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TabInfo {
    id: u32,
    label: String,
    url: String,
    title: String,
    active: bool,
    loading: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Bootstrap {
    version: String,
    settings: store::Settings,
    tabs: Vec<TabInfo>,
    chrome_height: f64,
    platform: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct WindowSize {
    width: f64,
    height: f64,
}

impl Inner {
    fn new() -> Self {
        Self {
            next_id: 0,
            tabs: Vec::new(),
            active: None,
            closed: Vec::new(),
            panel: false,
            zoom: 1.0,
        }
    }
}

// ---------------------------------------------------------------------------
// Géométrie
// ---------------------------------------------------------------------------

fn logical_size(window: &Window) -> Result<(f64, f64), String> {
    let size = window.inner_size().map_err(|e| e.to_string())?;
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let logical = size.to_logical::<f64>(scale);
    Ok((logical.width.max(1.0), logical.height.max(1.0)))
}

fn chrome_bounds(w: f64, h: f64) -> tauri::Rect {
    tauri::Rect {
        position: LogicalPosition::new(0.0, 0.0).into(),
        size: LogicalSize::new(w.max(MIN_W), h.max(CHROME_H)).into(),
    }
}

fn content_bounds(w: f64, h: f64) -> tauri::Rect {
    tauri::Rect {
        position: LogicalPosition::new(0.0, CHROME_H).into(),
        size: LogicalSize::new(w.max(320.0), (h - CHROME_H).max(120.0)).into(),
    }
}

/// Recalcule toutes les bounds depuis la taille réelle de la fenêtre.
///
/// Appelé à chaque `Resized` / `ScaleFactorChanged` : c'est ce qui corrige le
/// bug de maximisation (le chrome et le contenu suivent la fenêtre, y compris
/// lors d'un changement de DPI).
fn relayout(app: &AppHandle) {
    let Some(window) = app.get_window("main") else {
        return;
    };
    let (w, h) = match logical_size(&window) {
        Ok(v) => v,
        Err(_) => return,
    };

    let st = app.state::<AppState>();
    let (panel, active) = match st.inner.lock() {
        Ok(inner) => (
            inner.panel,
            inner
                .active
                .and_then(|id| inner.tabs.iter().find(|t| t.id == id))
                .map(|t| t.label.clone()),
        ),
        Err(_) => return,
    };

    if let Some(chrome) = app.get_webview("chrome") {
        let rect = if panel {
            chrome_bounds(w, h)
        } else {
            tauri::Rect {
                position: LogicalPosition::new(0.0, 0.0).into(),
                size: LogicalSize::new(w.max(MIN_W), CHROME_H).into(),
            }
        };
        let _ = chrome.set_bounds(rect);
    }

    if let Some(label) = active
        && let Some(webview) = app.get_webview(&label)
    {
        if panel {
            let _ = webview.hide();
        } else {
            let _ = webview.set_bounds(content_bounds(w, h));
            let _ = webview.show();
        }
    }

    let _ = app.emit(
        "window:resized",
        WindowSize {
            width: w,
            height: h,
        },
    );
}

// ---------------------------------------------------------------------------
// État / événements
// ---------------------------------------------------------------------------

fn tab_info(inner: &Inner, tab: &Tab) -> TabInfo {
    TabInfo {
        id: tab.id,
        label: tab.label.clone(),
        url: tab.url.clone(),
        title: tab.title.clone(),
        active: inner.active == Some(tab.id),
        loading: tab.loading,
    }
}

fn emit_tabs(app: &AppHandle) {
    let st = app.state::<AppState>();
    let (list, active_title) = match st.inner.lock() {
        Ok(inner) => {
            let list: Vec<TabInfo> = inner.tabs.iter().map(|t| tab_info(&inner, t)).collect();
            let title = inner
                .active
                .and_then(|id| inner.tabs.iter().find(|t| t.id == id))
                .map(|t| t.title.clone())
                .unwrap_or_default();
            (list, title)
        }
        Err(_) => return,
    };
    let _ = app.emit("tabs:updated", list);
    if let Some(window) = app.get_window("main") {
        let title = if active_title.trim().is_empty() {
            "Plazm Browser".to_string()
        } else {
            format!("{} — Plazm Browser", active_title)
        };
        let _ = window.set_title(&title);
    }
}

fn active_tab(app: &AppHandle) -> Option<(u32, String, String, String)> {
    let st = app.state::<AppState>();
    let inner = st.inner.lock().ok()?;
    let id = inner.active?;
    let tab = inner.tabs.iter().find(|t| t.id == id)?;
    Some((
        tab.id,
        tab.label.clone(),
        tab.url.clone(),
        tab.title.clone(),
    ))
}

// ---------------------------------------------------------------------------
// Recherche / validation d'URL
// ---------------------------------------------------------------------------

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn search_url(engine: &str, query: &str) -> String {
    let q = percent_encode(query);
    match engine {
        "google" => format!("https://www.google.com/search?q={q}"),
        "bing" => format!("https://www.bing.com/search?q={q}"),
        "startpage" => format!("https://www.startpage.com/sp/search?query={q}"),
        "brave" => format!("https://search.brave.com/search?q={q}"),
        "qwant" => format!("https://www.qwant.com/?q={q}"),
        "ecosia" => format!("https://www.ecosia.org/search?q={q}"),
        "yandex" => format!("https://yandex.com/search/?text={q}"),
        _ => format!("https://duckduckgo.com/?q={q}"),
    }
}

/// Vrai pour une page servie par Tauri (chrome, page « nouvel onglet »).
/// Windows utilise `http://tauri.localhost`, Linux/macOS `tauri://localhost`.
fn is_internal_url(url: &str) -> bool {
    let rest = url
        .strip_prefix("tauri://localhost")
        .or_else(|| url.strip_prefix("http://tauri.localhost"))
        .or_else(|| url.strip_prefix("https://tauri.localhost"));
    match rest {
        Some(rest) => rest.is_empty() || rest.starts_with(['/', '?', '#']),
        None => false,
    }
}

fn validate_url(raw: &str) -> Result<Url, String> {
    let url = raw
        .parse::<Url>()
        .map_err(|e| format!("URL invalide : {e}"))?;
    match url.scheme() {
        "http" | "https" | "file" | "about" | "tauri" => Ok(url),
        scheme => Err(format!("schéma refusé : {scheme}")),
    }
}

/// Transforme une saisie de barre d'adresse en URL ou en recherche.
fn normalize_input(input: &str, engine: &str) -> Result<String, String> {
    let text = input.trim();
    if text.is_empty() {
        return Err("saisie vide".to_string());
    }
    if text.starts_with("http://")
        || text.starts_with("https://")
        || text.starts_with("file://")
        || text.starts_with("about:")
    {
        validate_url(text)?;
        return Ok(text.to_string());
    }
    let host = text.split('/').next().unwrap_or(text);
    let looks_like_host = !text.contains(' ')
        && (host.contains('.') || host == "localhost" || host.starts_with("localhost:"));
    if looks_like_host {
        let candidate = format!("https://{text}");
        validate_url(&candidate)?;
        return Ok(candidate);
    }
    Ok(search_url(engine, text))
}

fn engine_of(app: &AppHandle) -> String {
    app.state::<AppState>()
        .store
        .lock()
        .map(|s| s.settings.search_engine.clone())
        .unwrap_or_else(|_| "duckduckgo".to_string())
}

// ---------------------------------------------------------------------------
// Cœur des opérations (appelables depuis les commandes et les callbacks)
// ---------------------------------------------------------------------------

async fn core_activate(app: &AppHandle, id: u32) -> Result<(), String> {
    let st = app.state::<AppState>();
    let (labels, panel, zoom) = {
        let inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        let labels: Vec<(u32, String)> =
            inner.tabs.iter().map(|t| (t.id, t.label.clone())).collect();
        (labels, inner.panel, inner.zoom)
    };

    let window = app.get_window("main").ok_or("fenêtre principale absente")?;
    let (w, h) = logical_size(&window)?;

    for (tab_id, label) in labels {
        if let Some(webview) = app.get_webview(&label) {
            if tab_id == id && !panel {
                webview
                    .set_bounds(content_bounds(w, h))
                    .map_err(|e| e.to_string())?;
                webview.show().map_err(|e| e.to_string())?;
                let _ = webview.set_zoom(zoom);
                let _ = webview.set_focus();
            } else {
                let _ = webview.hide();
            }
        }
    }

    {
        let mut inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        inner.active = Some(id);
    }
    emit_tabs(app);
    Ok(())
}

async fn core_new_tab(app: &AppHandle, input: Option<String>) -> Result<(), String> {
    let engine = engine_of(app);
    let target = match input {
        Some(raw) => {
            let normalized = normalize_input(&raw, &engine)?;
            validate_url(&normalized)?;
            Some(normalized)
        }
        None => None,
    };

    let st = app.state::<AppState>();
    let (id, label) = {
        let mut inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        let id = inner.next_id;
        inner.next_id += 1;
        let label = format!("content-{id}");
        inner.tabs.push(Tab {
            id,
            label: label.clone(),
            url: target.clone().unwrap_or_default(),
            title: String::new(),
            loading: true,
        });
        (id, label)
    };

    let webview_url = match &target {
        Some(url) => WebviewUrl::External(url.parse::<Url>().map_err(|e| e.to_string())?),
        None => WebviewUrl::App("newtab.html".into()),
    };

    let app_title = app.clone();
    let app_load = app.clone();
    let app_nav = app.clone();
    let builder = WebviewBuilder::new(label.clone(), webview_url)
        .initialization_script(CONTENT_SCRIPT)
        .on_document_title_changed(move |_webview, title| {
            handle_title(&app_title, id, title);
        })
        .on_page_load(move |_webview, payload| {
            handle_page_load(&app_load, id, payload.event(), payload.url());
        })
        .on_navigation(move |url| handle_navigation(&app_nav, id, url));

    let window = app.get_window("main").ok_or("fenêtre principale absente")?;
    let (w, h) = logical_size(&window)?;
    let created = window.add_child(
        builder,
        LogicalPosition::new(0.0, CHROME_H),
        LogicalSize::new(w.max(320.0), (h - CHROME_H).max(120.0)),
    );

    match created {
        Ok(webview) => {
            let _ = webview.hide();
            core_activate(app, id).await?;
            Ok(())
        }
        Err(err) => {
            let mut inner = st.inner.lock().map_err(|_| "état verrouillé")?;
            if let Some(pos) = inner.tabs.iter().position(|t| t.id == id) {
                inner.tabs.remove(pos);
            }
            Err(format!("création de l'onglet : {err}"))
        }
    }
}

async fn core_close_tab(app: &AppHandle, id: u32) -> Result<(), String> {
    let st = app.state::<AppState>();
    let (label, was_active, next_id) = {
        let mut inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        let pos = inner
            .tabs
            .iter()
            .position(|t| t.id == id)
            .ok_or("onglet inconnu")?;
        let tab = inner.tabs.remove(pos);
        inner.closed.push(tab.url);
        if inner.closed.len() > 25 {
            inner.closed.remove(0);
        }
        let was_active = inner.active == Some(id);
        if was_active {
            inner.active = None;
        }
        let next_id = if was_active && !inner.tabs.is_empty() {
            let idx = pos.min(inner.tabs.len() - 1);
            Some(inner.tabs[idx].id)
        } else {
            None
        };
        (tab.label, was_active, next_id)
    };

    if let Some(webview) = app.get_webview(&label) {
        let _ = webview.close();
    }

    if was_active {
        match next_id {
            Some(next) => core_activate(app, next).await?,
            None => {
                // Dernier onglet fermé : on garde une fenêtre utilisable.
                emit_tabs(app);
                core_new_tab(app, None).await?;
            }
        }
    } else {
        emit_tabs(app);
    }
    Ok(())
}

async fn core_reopen(app: &AppHandle) -> Result<(), String> {
    let url = {
        let st = app.state::<AppState>();
        let mut inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        inner.closed.pop()
    };
    match url {
        Some(u) if !u.is_empty() => core_new_tab(app, Some(u)).await,
        _ => core_new_tab(app, None).await,
    }
}

async fn core_cycle(app: &AppHandle, delta: i32) -> Result<(), String> {
    let target = {
        let st = app.state::<AppState>();
        let inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        if inner.tabs.len() < 2 {
            return Ok(());
        }
        let current = inner
            .active
            .and_then(|id| inner.tabs.iter().position(|t| t.id == id))
            .unwrap_or(0) as i32;
        let len = inner.tabs.len() as i32;
        let next = (current + delta).rem_euclid(len) as usize;
        inner.tabs[next].id
    };
    core_activate(app, target).await
}

async fn core_activate_index(app: &AppHandle, n: usize) -> Result<(), String> {
    let target = {
        let st = app.state::<AppState>();
        let inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        if n == 0 || n > inner.tabs.len() {
            return Ok(());
        }
        inner.tabs[n - 1].id
    };
    core_activate(app, target).await
}

async fn core_panel(app: &AppHandle, open: bool) -> Result<(), String> {
    {
        let st = app.state::<AppState>();
        let mut inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        inner.panel = open;
    }
    relayout(app);
    let _ = app.emit("panel:changed", open);
    if !open
        && let Some((_, label, _, _)) = active_tab(app)
        && let Some(webview) = app.get_webview(&label)
    {
        let _ = webview.set_focus();
    }
    Ok(())
}

async fn core_focus_chrome(app: &AppHandle) -> Result<(), String> {
    let chrome = app.get_webview("chrome").ok_or("chrome absent")?;
    chrome.show().map_err(|e| e.to_string())?;
    chrome.set_focus().map_err(|e| e.to_string())?;
    let _ = app.emit("chrome:focus", ());
    Ok(())
}

async fn core_zoom(app: &AppHandle, delta: f64) -> Result<f64, String> {
    let target = {
        let st = app.state::<AppState>();
        let inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        (inner.zoom + delta).clamp(0.5, 3.0)
    };
    core_set_zoom(app, target).await
}

async fn core_set_zoom(app: &AppHandle, value: f64) -> Result<f64, String> {
    let (zoom, label) = {
        let st = app.state::<AppState>();
        let mut inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        inner.zoom = value.clamp(0.5, 3.0);
        let zoom = inner.zoom;
        let label = inner
            .active
            .and_then(|id| inner.tabs.iter().find(|t| t.id == id))
            .map(|t| t.label.clone());
        (zoom, label)
    };
    if let Some(label) = label
        && let Some(webview) = app.get_webview(&label)
    {
        let _ = webview.set_zoom(zoom);
    }
    let _ = app.emit("zoom:changed", zoom);
    Ok(zoom)
}

async fn dispatch(app: &AppHandle, id: u32, cmd: &str) -> Result<(), String> {
    match cmd {
        "newtab" => core_new_tab(app, None).await,
        "closetab" => core_close_tab(app, id).await,
        "focus" => core_focus_chrome(app).await,
        "reopentab" => core_reopen(app).await,
        "nexttab" => core_cycle(app, 1).await,
        "prevtab" => core_cycle(app, -1).await,
        "zoomin" => core_zoom(app, 0.1).await.map(|_| ()),
        "zoomout" => core_zoom(app, -0.1).await.map(|_| ()),
        "zoomreset" => core_set_zoom(app, 1.0).await.map(|_| ()),
        other if other.starts_with("tab") => match other[3..].parse::<usize>() {
            Ok(n) => core_activate_index(app, n).await,
            Err(_) => Ok(()),
        },
        other if other.starts_with("open:") => {
            core_new_tab(app, Some(other[5..].to_string())).await
        }
        _ => Ok(()),
    }
}

// ---------------------------------------------------------------------------
// Callbacks de navigation
// ---------------------------------------------------------------------------

fn handle_title(app: &AppHandle, id: u32, title: String) {
    if let Some(rest) = title.strip_prefix(TITLE_MARK) {
        if let Some((cmd, _stamp)) = rest.rsplit_once(':') {
            let cmd = cmd.to_string();
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = dispatch(&app, id, &cmd).await;
            });
        }
        return;
    }
    if title.trim().is_empty() {
        return;
    }
    {
        let st = app.state::<AppState>();
        let Ok(mut inner) = st.inner.lock() else {
            return;
        };
        if let Some(tab) = inner.tabs.iter_mut().find(|t| t.id == id) {
            tab.title = title;
        } else {
            return;
        }
    }
    emit_tabs(app);
}

fn handle_page_load(app: &AppHandle, id: u32, event: PageLoadEvent, url: &Url) {
    let finished = matches!(event, PageLoadEvent::Finished);
    let title = {
        let st = app.state::<AppState>();
        let Ok(mut inner) = st.inner.lock() else {
            return;
        };
        let Some(tab) = inner.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        tab.loading = !finished;
        if !is_internal_url(url.as_str()) {
            tab.url = url.to_string();
        }
        tab.title.clone()
    };

    if finished && !is_internal_url(url.as_str()) {
        let st = app.state::<AppState>();
        if let Ok(mut store) = st.store.lock() {
            let display = if title.trim().is_empty() {
                url.as_str()
            } else {
                &title
            };
            store.record(url.as_str(), display);
        }
    }
    emit_tabs(app);
}

fn handle_navigation(app: &AppHandle, id: u32, url: &Url) -> bool {
    let allowed = matches!(url.scheme(), "http" | "https" | "file" | "about" | "tauri");
    if !allowed {
        return false;
    }
    if is_internal_url(url.as_str()) {
        return true;
    }
    {
        let st = app.state::<AppState>();
        let Ok(mut inner) = st.inner.lock() else {
            return true;
        };
        if let Some(tab) = inner.tabs.iter_mut().find(|t| t.id == id) {
            tab.url = url.to_string();
            tab.loading = true;
        }
    }
    emit_tabs(app);
    true
}

// ---------------------------------------------------------------------------
// Commandes IPC (toutes `async`)
// ---------------------------------------------------------------------------

#[tauri::command]
async fn bootstrap(app: AppHandle) -> Result<Bootstrap, String> {
    let st = app.state::<AppState>();
    let (settings, tabs) = {
        let store = st.store.lock().map_err(|_| "profil verrouillé")?;
        let inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        (
            store.settings.clone(),
            inner.tabs.iter().map(|t| tab_info(&inner, t)).collect(),
        )
    };
    Ok(Bootstrap {
        version: app.package_info().version.to_string(),
        settings,
        tabs,
        chrome_height: CHROME_H,
        platform: std::env::consts::OS.to_string(),
    })
}

#[tauri::command]
async fn start_session(app: AppHandle) -> Result<(), String> {
    let onboarding_done = {
        let st = app.state::<AppState>();
        let store = st.store.lock().map_err(|_| "profil verrouillé")?;
        store.settings.onboarding_done
    };
    if onboarding_done {
        core_panel(&app, false).await?;
        let empty = {
            let st = app.state::<AppState>();
            let inner = st.inner.lock().map_err(|_| "état verrouillé")?;
            inner.tabs.is_empty()
        };
        if empty {
            core_new_tab(&app, None).await?;
        }
    } else {
        core_panel(&app, true).await?;
    }
    Ok(())
}

#[tauri::command]
async fn finish_onboarding(app: AppHandle, settings: store::Settings) -> Result<(), String> {
    let mut settings = settings;
    settings.onboarding_done = true;
    {
        let st = app.state::<AppState>();
        let mut store = st.store.lock().map_err(|_| "profil verrouillé")?;
        store.settings = settings.clone();
        store.save_settings();
    }
    let _ = app.emit("settings:changed", settings);
    core_panel(&app, false).await?;
    core_new_tab(&app, None).await
}

#[tauri::command]
async fn save_settings(app: AppHandle, settings: store::Settings) -> Result<(), String> {
    let settings = store::Settings {
        onboarding_done: true,
        ..settings
    };
    {
        let st = app.state::<AppState>();
        let mut store = st.store.lock().map_err(|_| "profil verrouillé")?;
        store.settings = settings.clone();
        store.save_settings();
    }
    let _ = app.emit("settings:changed", settings);
    Ok(())
}

#[tauri::command]
async fn new_tab(app: AppHandle, url: Option<String>) -> Result<(), String> {
    core_new_tab(&app, url).await
}

#[tauri::command]
async fn close_tab(app: AppHandle, id: u32) -> Result<(), String> {
    core_close_tab(&app, id).await
}

#[tauri::command]
async fn activate_tab(app: AppHandle, id: u32) -> Result<(), String> {
    core_activate(&app, id).await
}

#[tauri::command]
async fn navigate(app: AppHandle, id: u32, input: String) -> Result<(), String> {
    let engine = engine_of(&app);
    let raw = normalize_input(&input, &engine)?;
    let url = validate_url(&raw)?;

    let label = {
        let st = app.state::<AppState>();
        let mut inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        let tab = inner
            .tabs
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or("onglet inconnu")?;
        tab.url = url.to_string();
        tab.loading = true;
        tab.label.clone()
    };

    core_panel(&app, false).await?;
    let webview = app.get_webview(&label).ok_or("webview absente")?;
    webview.navigate(url).map_err(|e| e.to_string())?;
    let _ = webview.set_focus();
    emit_tabs(&app);
    Ok(())
}

#[tauri::command]
async fn go_back(app: AppHandle) -> Result<(), String> {
    if let Some((_, label, _, _)) = active_tab(&app)
        && let Some(webview) = app.get_webview(&label)
    {
        webview.eval("history.back()").map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn go_forward(app: AppHandle) -> Result<(), String> {
    if let Some((_, label, _, _)) = active_tab(&app)
        && let Some(webview) = app.get_webview(&label)
    {
        webview
            .eval("history.forward()")
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn reload(app: AppHandle) -> Result<(), String> {
    if let Some((_, label, _, _)) = active_tab(&app)
        && let Some(webview) = app.get_webview(&label)
    {
        webview.reload().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn set_panel(app: AppHandle, open: bool) -> Result<(), String> {
    core_panel(&app, open).await
}

#[tauri::command]
async fn focus_chrome(app: AppHandle) -> Result<(), String> {
    core_focus_chrome(&app).await
}

#[tauri::command]
async fn zoom_in(app: AppHandle) -> Result<f64, String> {
    core_zoom(&app, 0.1).await
}

#[tauri::command]
async fn zoom_out(app: AppHandle) -> Result<f64, String> {
    core_zoom(&app, -0.1).await
}

#[tauri::command]
async fn zoom_reset(app: AppHandle) -> Result<f64, String> {
    core_set_zoom(&app, 1.0).await
}

#[tauri::command]
async fn toggle_fullscreen(app: AppHandle) -> Result<bool, String> {
    let window = app.get_window("main").ok_or("fenêtre principale absente")?;
    let current = window.is_fullscreen().map_err(|e| e.to_string())?;
    window.set_fullscreen(!current).map_err(|e| e.to_string())?;
    Ok(!current)
}

#[tauri::command]
async fn suggest(app: AppHandle, query: String) -> Result<Vec<store::Suggestion>, String> {
    let st = app.state::<AppState>();
    let store = st.store.lock().map_err(|_| "profil verrouillé")?;
    Ok(store.suggest(&query, 8))
}

#[tauri::command]
async fn history_list(app: AppHandle) -> Result<Vec<store::HistoryEntry>, String> {
    let st = app.state::<AppState>();
    let store = st.store.lock().map_err(|_| "profil verrouillé")?;
    let mut list: Vec<store::HistoryEntry> = store.history.clone();
    list.reverse();
    list.truncate(500);
    Ok(list)
}

#[tauri::command]
async fn history_clear(app: AppHandle) -> Result<(), String> {
    let st = app.state::<AppState>();
    let mut store = st.store.lock().map_err(|_| "profil verrouillé")?;
    store.history.clear();
    store.save_history();
    Ok(())
}

#[tauri::command]
async fn bookmarks_list(app: AppHandle) -> Result<Vec<store::Bookmark>, String> {
    let st = app.state::<AppState>();
    let store = st.store.lock().map_err(|_| "profil verrouillé")?;
    Ok(store.bookmarks.clone())
}

#[tauri::command]
async fn bookmark_toggle(app: AppHandle) -> Result<bool, String> {
    let Some((_, _, url, title)) = active_tab(&app) else {
        return Err("aucun onglet actif".to_string());
    };
    if url.is_empty() || is_internal_url(&url) {
        return Err("page non enregistrable".to_string());
    }
    let st = app.state::<AppState>();
    let mut store = st.store.lock().map_err(|_| "profil verrouillé")?;
    Ok(store.toggle_bookmark(&url, &title))
}

#[tauri::command]
async fn reopen_tab(app: AppHandle) -> Result<(), String> {
    core_reopen(&app).await
}

#[tauri::command]
async fn bookmark_remove(app: AppHandle, url: String) -> Result<(), String> {
    let st = app.state::<AppState>();
    let mut store = st.store.lock().map_err(|_| "profil verrouillé")?;
    let before = store.bookmarks.len();
    store.bookmarks.retain(|b| b.url != url);
    if store.bookmarks.len() != before {
        store.save_bookmarks();
    }
    Ok(())
}

#[tauri::command]
async fn quit_app(app: AppHandle) -> Result<(), String> {
    app.exit(0);
    Ok(())
}

// ---------------------------------------------------------------------------
// OTA
// ---------------------------------------------------------------------------

#[tauri::command]
async fn update_check(app: AppHandle) -> Result<ota::UpdateInfo, String> {
    let current = app.package_info().version.to_string();
    let manifest = tauri::async_runtime::spawn_blocking(ota::fetch_manifest)
        .await
        .map_err(|e| format!("tâche de mise à jour : {e}"))??;

    let asset = manifest.windows.clone();
    let available = asset.is_some() && ota::is_newer(&manifest.version, &current);
    {
        let st = app.state::<AppState>();
        let mut pending = st.pending.lock().map_err(|_| "mise à jour verrouillée")?;
        *pending = if available {
            asset.clone().map(|asset| Pending {
                version: manifest.version.clone(),
                asset,
            })
        } else {
            None
        };
    }
    Ok(ota::UpdateInfo {
        available,
        current,
        latest: manifest.version,
        notes: manifest.notes,
        asset,
    })
}

#[tauri::command]
async fn update_download(app: AppHandle) -> Result<String, String> {
    let pending = {
        let st = app.state::<AppState>();
        let pending = st.pending.lock().map_err(|_| "mise à jour verrouillée")?;
        pending.clone().ok_or("aucune mise à jour en attente")?
    };

    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("updates");

    let _ = app.emit(
        "update:status",
        serde_json::json!({ "stage": "downloading", "version": pending.version }),
    );

    let version = pending.version.clone();
    let asset = pending.asset.clone();
    let path = tauri::async_runtime::spawn_blocking(move || ota::download(&asset, &dir, &version))
        .await
        .map_err(|e| format!("téléchargement : {e}"))??;

    let path_string = path.to_string_lossy().to_string();
    let _ = app.emit(
        "update:status",
        serde_json::json!({ "stage": "ready", "path": path_string }),
    );
    Ok(path_string)
}

#[tauri::command]
async fn update_install(app: AppHandle, path: String) -> Result<(), String> {
    let cache = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("updates");
    let candidate = std::path::PathBuf::from(&path);
    let canonical = candidate
        .canonicalize()
        .map_err(|e| format!("installeur introuvable : {e}"))?;
    let allowed = cache
        .canonicalize()
        .map_err(|e| format!("cache introuvable : {e}"))?;
    if !canonical.starts_with(&allowed) {
        return Err("chemin d'installeur refusé".to_string());
    }
    ota::install(&canonical)?;
    app.exit(0);
    Ok(())
}

// ---------------------------------------------------------------------------

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            start_session,
            finish_onboarding,
            save_settings,
            new_tab,
            close_tab,
            activate_tab,
            navigate,
            go_back,
            go_forward,
            reload,
            set_panel,
            focus_chrome,
            zoom_in,
            zoom_out,
            zoom_reset,
            toggle_fullscreen,
            suggest,
            history_list,
            history_clear,
            bookmarks_list,
            bookmark_toggle,
            bookmark_remove,
            reopen_tab,
            quit_app,
            update_check,
            update_download,
            update_install,
        ])
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("dossier de données : {e}"))?;
            let _ = std::fs::create_dir_all(&data_dir);
            app.manage(AppState {
                inner: Mutex::new(Inner::new()),
                store: Mutex::new(store::Store::load(data_dir.join("profile"))),
                pending: Mutex::new(None),
            });

            let window = tauri::window::WindowBuilder::new(app, "main")
                .title("Plazm Browser")
                .inner_size(1280.0, 820.0)
                .min_inner_size(MIN_W, MIN_H)
                .center()
                .build()?;

            let (w, h) = logical_size(&window).unwrap_or((1280.0, 820.0));
            window.add_child(
                WebviewBuilder::new("chrome", WebviewUrl::App("index.html".into())),
                LogicalPosition::new(0.0, 0.0),
                LogicalSize::new(w, h),
            )?;

            // Corrige la maximisation et les changements d'échelle : on
            // recalcule les bounds de toutes les webviews à chaque resize.
            let handle = app.handle().clone();
            window.on_window_event(move |event| match event {
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    relayout(&handle);
                }
                _ => {}
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("échec du lancement de Plazm Browser");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_keeps_explicit_urls() {
        let url = normalize_input("https://example.org/a?b=1", "duckduckgo").unwrap();
        assert_eq!(url, "https://example.org/a?b=1");
    }

    #[test]
    fn normalize_adds_https_to_bare_hosts() {
        let url = normalize_input("example.org/docs", "duckduckgo").unwrap();
        assert_eq!(url, "https://example.org/docs");
        let local = normalize_input("localhost:1420", "duckduckgo").unwrap();
        assert_eq!(local, "https://localhost:1420");
    }

    #[test]
    fn normalize_turns_words_into_a_search() {
        let url = normalize_input("plazm browser", "google").unwrap();
        assert_eq!(url, "https://www.google.com/search?q=plazm%20browser");
        let qwant = normalize_input("météo", "qwant").unwrap();
        assert!(qwant.starts_with("https://www.qwant.com/?q="));
    }

    #[test]
    fn normalize_rejects_empty_input() {
        assert!(normalize_input("   ", "duckduckgo").is_err());
    }

    #[test]
    fn validate_url_rejects_dangerous_schemes() {
        assert!(validate_url("javascript:alert(1)").is_err());
        assert!(validate_url("data:text/html,<h1>x</h1>").is_err());
        assert!(validate_url("https://example.org/").is_ok());
        assert!(validate_url("about:blank").is_ok());
    }

    #[test]
    fn internal_pages_are_detected_on_every_platform() {
        assert!(is_internal_url("http://tauri.localhost/newtab.html"));
        assert!(is_internal_url("http://tauri.localhost/"));
        assert!(is_internal_url("tauri://localhost/index.html"));
        assert!(is_internal_url("https://tauri.localhost/index.html"));
        assert!(!is_internal_url("https://example.org/tauri://localhost"));
        assert!(!is_internal_url("http://tauri.localhost.evil.example/"));
    }

    #[test]
    fn search_engines_are_percent_encoded() {
        let url = search_url("bing", "a&b c");
        assert_eq!(url, "https://www.bing.com/search?q=a%26b%20c");
        let fallback = search_url("inconnu", "x");
        assert!(fallback.starts_with("https://duckduckgo.com/?q="));
    }
}
