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
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use tauri::webview::{
    NewWindowResponse, PageLoadEvent, PermissionKind, PermissionResponse, WebviewBuilder,
};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Url, WebviewUrl, WebviewWindow,
    Window, WindowEvent,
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
  if (e.key === 'F11') { e.preventDefault(); send('fullscreen'); return; }
  if (window.__PLAZM_FS && e.key === 'Escape') { send('exfull'); return; }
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
  // Favicon réel : signalé à Rust via le canal de titre (aucun IPC distant).
  const reportFavicon = () => {
    try {
      let icon = null;
      const links = [...document.querySelectorAll('link[rel]')];
      const pick = (match) => links.find((link) => (link.getAttribute('rel') || '').toLowerCase().split(' ').some(match));
      const found = pick((r) => r === 'icon' || r === 'shortcut' || r === 'apple-touch-icon')
        || pick((r) => r === 'fluid-icon');
      if (found) icon = found.href;
      if (!icon) {
        for (const link of links) {
          const rel = (link.getAttribute('rel') || '').toLowerCase();
          if (rel === 'icon' || rel === 'shortcut' || rel === 'apple-touch-icon') { icon = link.href; break; }
        }
      }
      if (!icon) {
        try { icon = new URL('/favicon.ico', location.href).href; } catch (err) { icon = ''; }
      }
      if (icon && /^https?:/i.test(icon)) send('fav:' + icon);
    } catch (err) {}
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', reportFavicon);
  else reportFavicon();
  window.addEventListener('load', () => setTimeout(reportFavicon, 400));
  setTimeout(reportFavicon, 1200);
  setTimeout(reportFavicon, 3500);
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
    fullscreen: bool,
    zoom: f64,
    next_download_id: u32,
    pending_downloads: HashMap<u32, PendingDownload>,
    downloads: Vec<DownloadItem>,
}

struct Tab {
    id: u32,
    label: String,
    url: String,
    title: String,
    loading: bool,
    favicon: Option<String>,
}

#[derive(Clone)]
struct PendingDownload {
    url: String,
    filename: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DownloadItem {
    id: u32,
    url: String,
    filename: String,
    domain: String,
    state: String,
    path: Option<String>,
    bytes: u64,
    total: Option<u64>,
    error: Option<String>,
    started_at: u64,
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
    favicon: Option<String>,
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
            fullscreen: false,
            zoom: 1.0,
            next_download_id: 1,
            pending_downloads: HashMap::new(),
            downloads: Vec::new(),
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

/// Plein écran réel : le contenu occupe toute la fenêtre, sans chrome.
fn content_bounds_full(w: f64, h: f64) -> tauri::Rect {
    tauri::Rect {
        position: LogicalPosition::new(0.0, 0.0).into(),
        size: LogicalSize::new(w.max(320.0), h.max(120.0)).into(),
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
    let (panel, fullscreen, active) = match st.inner.lock() {
        Ok(inner) => (
            inner.panel,
            inner.fullscreen,
            inner
                .active
                .and_then(|id| inner.tabs.iter().find(|t| t.id == id))
                .map(|t| t.label.clone()),
        ),
        Err(_) => return,
    };

    if let Some(chrome) = app.get_webview("chrome") {
        if fullscreen {
            let _ = chrome.hide();
        } else {
            let _ = chrome.show();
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
    }

    if let Some(label) = active
        && let Some(webview) = app.get_webview(&label)
    {
        if fullscreen {
            let _ = webview.set_bounds(content_bounds_full(w, h));
            let _ = webview.show();
        } else if panel {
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
        favicon: tab.favicon.clone(),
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
// Utilitaires : origine, base64, noms de fichiers, suggestions
// ---------------------------------------------------------------------------

fn origin_of(url: &Url) -> String {
    match (url.host_str(), url.port()) {
        (Some(host), Some(port)) => format!("{}://{}:{port}", url.scheme(), host),
        (Some(host), None) => format!("{}://{host}", url.scheme()),
        _ => format!("{}://", url.scheme()),
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Nom de fichier sûr : pas de chemin, pas de caractères réservés Windows.
fn sanitize_filename(raw: &str) -> String {
    let decoded = percent_decode(raw);
    let base = decoded.rsplit(['/', '\\']).next().unwrap_or("");
    let mut cleaned = String::with_capacity(base.len());
    for ch in base.chars() {
        if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
            cleaned.push('_');
        } else {
            cleaned.push(ch);
        }
    }
    let trimmed = cleaned.trim().trim_matches('.').trim();
    let mut name = if trimmed.is_empty() {
        "download.bin".to_string()
    } else {
        trimmed.to_string()
    };
    if name.chars().count() > 120 {
        name = name.chars().take(120).collect();
    }
    name
}

fn filename_from_url(url: &str) -> String {
    let parsed = Url::parse(url).ok();
    let last = parsed
        .as_ref()
        .and_then(|u| u.path_segments())
        .and_then(|mut s| s.next_back())
        .unwrap_or("");
    let decoded = percent_decode(last);
    let candidate = decoded.split(['?', '#']).next().unwrap_or(&decoded);
    sanitize_filename(candidate)
}

fn unique_destination(dir: &std::path::Path, filename: &str) -> PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let path = std::path::Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    let ext = path.extension().and_then(|e| e.to_str());
    for i in 1..=999 {
        let name = match ext {
            Some(ext) => format!("{stem} ({i}).{ext}"),
            None => format!("{stem} ({i})"),
        };
        let candidate = dir.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem} ({})", store::now_ms()))
}

/// Extrait les suggestions d'une réponse JSON de moteur de recherche.
fn parse_suggestions(engine: &str, body: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    let mut push = |s: &str| {
        let s = s.trim();
        if !s.is_empty() && !out.iter().any(|x| x == s) && out.len() < 8 {
            out.push(s.to_string());
        }
    };
    if engine == "duckduckgo" {
        if let Some(arr) = value.as_array() {
            for item in arr {
                if let Some(phrase) = item.get("phrase").and_then(|p| p.as_str()) {
                    push(phrase);
                } else if let Some(s) = item.as_str() {
                    push(s);
                }
            }
        }
        return out;
    }
    if let Some(arr) = value
        .as_array()
        .and_then(|a| a.get(1))
        .and_then(|v| v.as_array())
    {
        for item in arr {
            if let Some(s) = item.as_str() {
                push(s);
            }
        }
    }
    out
}

fn live_suggest_sync(engine: &str, query: &str) -> Result<Vec<String>, String> {
    let q = percent_encode(query);
    let url = match engine {
        "google" => {
            format!("https://suggestqueries.google.com/complete/search?client=firefox&q={q}")
        }
        "bing" => format!("https://api.bing.com/osjson.aspx?query={q}"),
        "brave" => format!("https://search.brave.com/api/suggest?q={q}"),
        "yandex" => format!("https://suggest.yandex.com/suggest-ff.cgi?part={q}"),
        _ => format!("https://duckduckgo.com/ac/?q={q}&type=list"),
    };
    let response = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(2))
        .build()
        .get(&url)
        .set("Accept", "application/json")
        .call()
        .map_err(|e| e.to_string())?;
    let body = response.into_string().map_err(|e| e.to_string())?;
    Ok(parse_suggestions(
        if engine == "duckduckgo" {
            "duckduckgo"
        } else {
            engine
        },
        &body,
    ))
}

// ---------------------------------------------------------------------------
// Permissions, téléchargements, favicons
// ---------------------------------------------------------------------------

fn permission_kind_str(kind: PermissionKind) -> &'static str {
    match kind {
        PermissionKind::Microphone => "mic",
        PermissionKind::Camera => "camera",
        PermissionKind::Geolocation => "geolocation",
        PermissionKind::Notifications => "notifications",
        PermissionKind::ClipboardRead => "clipboard",
        PermissionKind::DisplayCapture => "display",
        PermissionKind::Midi => "midi",
        PermissionKind::Sensors => "sensors",
        PermissionKind::MediaKeySystemAccess => "media-key",
        PermissionKind::LocalFonts => "fonts",
        PermissionKind::WindowManagement => "window-management",
        PermissionKind::PointerLock => "pointer-lock",
        PermissionKind::AutomaticDownloads => "automatic-downloads",
        PermissionKind::FileSystemAccess => "filesystem",
        PermissionKind::Autoplay => "autoplay",
        _ => "other",
    }
}

fn handle_permission_request(
    app: &AppHandle,
    webview: &tauri::Webview,
    kind: PermissionKind,
) -> PermissionResponse {
    let kind_str = permission_kind_str(kind);
    let origin = webview
        .url()
        .ok()
        .map(|u| origin_of(&u))
        .unwrap_or_default();
    if origin.is_empty() || origin.starts_with("tauri://") {
        return PermissionResponse::Default;
    }
    let st = app.state::<AppState>();
    let Ok(store) = st.store.lock() else {
        return PermissionResponse::Deny;
    };
    if matches!(kind, PermissionKind::AutomaticDownloads) {
        // Téléchargements multiples automatiques : jamais silencieux.
        let allowed = store.settings.download_auto_accept
            || store.settings.download_default_action == "accept";
        return if allowed {
            PermissionResponse::Allow
        } else {
            PermissionResponse::Deny
        };
    }
    let decision = store
        .permission_decision(&origin, kind_str)
        .map(|d| d.to_string());
    drop(store);
    match decision.as_deref() {
        Some("allow") => PermissionResponse::Allow,
        Some("deny") => PermissionResponse::Deny,
        _ => {
            let _ = app.emit(
                "permission:asked",
                serde_json::json!({ "origin": origin, "kind": kind_str }),
            );
            // Laisse WebView2 afficher sa boîte native : jamais d'accord muet.
            PermissionResponse::Default
        }
    }
}

fn emit_downloads(app: &AppHandle) {
    let st = app.state::<AppState>();
    let list = st
        .inner
        .lock()
        .map(|inner| inner.downloads.clone())
        .unwrap_or_default();
    let _ = app.emit("downloads:updated", list);
}

fn emit_download_status(
    app: &AppHandle,
    id: u32,
    state: &str,
    bytes: u64,
    total: Option<u64>,
    path: Option<String>,
    error: Option<String>,
) {
    let st = app.state::<AppState>();
    if let Ok(mut inner) = st.inner.lock()
        && let Some(item) = inner.downloads.iter_mut().find(|d| d.id == id)
    {
        item.state = state.to_string();
        item.bytes = bytes;
        item.total = total;
        item.path = path;
        item.error = error;
    }
    emit_downloads(app);
}

fn emit_download_progress(app: &AppHandle, id: u32, bytes: u64, total: Option<u64>) {
    {
        let st = app.state::<AppState>();
        if let Ok(mut inner) = st.inner.lock()
            && let Some(item) = inner.downloads.iter_mut().find(|d| d.id == id)
        {
            item.bytes = bytes;
            item.total = total;
        }
    }
    let _ = app.emit(
        "download:progress",
        serde_json::json!({ "id": id, "bytes": bytes, "total": total }),
    );
}

fn start_download(app: &AppHandle, id: u32, pending: PendingDownload) {
    let app = app.clone();
    {
        let st = app.state::<AppState>();
        if let Ok(mut inner) = st.inner.lock()
            && let Some(item) = inner.downloads.iter_mut().find(|d| d.id == id)
        {
            item.state = "downloading".to_string();
        }
    }
    emit_downloads(&app);
    tauri::async_runtime::spawn(async move {
        let dir = match app.path().download_dir() {
            Ok(dir) => dir,
            Err(_) => match app.path().app_data_dir() {
                Ok(dir) => dir.join("Downloads"),
                Err(e) => {
                    emit_download_status(&app, id, "failed", 0, None, None, Some(e.to_string()));
                    return;
                }
            },
        };
        let app_progress = app.clone();
        let result =
            tauri::async_runtime::spawn_blocking(move || -> Result<(String, u64), String> {
                std::fs::create_dir_all(&dir)
                    .map_err(|e| format!("dossier de téléchargement : {e}"))?;
                let dest = unique_destination(&dir, &pending.filename);
                let response = ureq::AgentBuilder::new()
                    .timeout_connect(Duration::from_secs(15))
                    .timeout_read(Duration::from_secs(60))
                    .build()
                    .get(&pending.url)
                    .call()
                    .map_err(|e| format!("requête : {e}"))?;
                let total = response
                    .header("Content-Length")
                    .and_then(|v| v.parse::<u64>().ok());
                emit_download_progress(&app_progress, id, 0, total);
                let tmp = dest.with_extension("plazm-part");
                let mut file = std::fs::File::create(&tmp)
                    .map_err(|e| format!("création du fichier : {e}"))?;
                let mut reader = response.into_reader();
                let mut buf = [0u8; 32 * 1024];
                let mut bytes: u64 = 0;
                let mut last_emit: u64 = 0;
                loop {
                    let n = reader
                        .read(&mut buf)
                        .map_err(|e| format!("lecture : {e}"))?;
                    if n == 0 {
                        break;
                    }
                    use std::io::Write;
                    file.write_all(&buf[..n])
                        .map_err(|e| format!("écriture : {e}"))?;
                    bytes += n as u64;
                    if bytes.saturating_sub(last_emit) >= 256 * 1024 {
                        last_emit = bytes;
                        emit_download_progress(&app_progress, id, bytes, total);
                    }
                }
                drop(file);
                std::fs::rename(&tmp, &dest).map_err(|e| format!("finalisation : {e}"))?;
                Ok((dest.to_string_lossy().to_string(), bytes))
            })
            .await;
        match result {
            Ok(Ok((path, bytes))) => {
                emit_download_status(&app, id, "done", bytes, Some(bytes), Some(path), None);
            }
            Ok(Err(err)) => {
                emit_download_status(&app, id, "failed", 0, None, None, Some(err));
            }
            Err(err) => {
                emit_download_status(&app, id, "failed", 0, None, None, Some(err.to_string()));
            }
        }
    });
}

/// Toute demande de téléchargement est interceptée avant écriture disque.
/// `true` ne serait renvoyé que si l'écriture était déjà maîtrisée par le moteur ;
/// ici on bloque toujours et Rust télécharge lui-même après acceptation (ou auto).
fn handle_download_event(
    app: &AppHandle,
    tab_id: u32,
    event: tauri::webview::DownloadEvent<'_>,
) -> bool {
    if let tauri::webview::DownloadEvent::Requested { url, .. } = event {
        let url_string = url.to_string();
        if !matches!(url.scheme(), "http" | "https") {
            return false;
        }
        let filename = filename_from_url(&url_string);
        let domain = url.host_str().unwrap_or("").to_lowercase();
        let auto = {
            let st = app.state::<AppState>();
            st.store
                .lock()
                .map(|s| s.download_auto_decision(&domain, &filename))
                .unwrap_or(false)
        };
        let (id, pending) = {
            let st = app.state::<AppState>();
            let Ok(mut inner) = st.inner.lock() else {
                return false;
            };
            let id = inner.next_download_id;
            inner.next_download_id += 1;
            inner.downloads.push(DownloadItem {
                id,
                url: url_string.clone(),
                filename: filename.clone(),
                domain: domain.clone(),
                state: if auto {
                    "downloading".to_string()
                } else {
                    "pending".to_string()
                },
                path: None,
                bytes: 0,
                total: None,
                error: None,
                started_at: store::now_ms(),
            });
            let _ = tab_id;
            let pending = PendingDownload {
                url: url_string,
                filename,
            };
            if !auto {
                inner.pending_downloads.insert(id, pending.clone());
            }
            (id, pending)
        };
        emit_downloads(app);
        if auto {
            start_download(app, id, pending);
        } else {
            let _ = app.emit("download:requested", id);
        }
    }
    // Le moteur ne doit jamais écrire directement : Rust gère le fichier.
    false
}

fn valid_favicon_url(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    Some(url)
}

fn data_url_for_icon(content_type: &str, bytes: &[u8]) -> Option<String> {
    let mime = match content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_lowercase()
        .as_str()
    {
        "image/png" => "image/png",
        "image/x-icon" | "image/vnd.microsoft.icon" | "image/ico" => "image/x-icon",
        "image/jpeg" | "image/jpg" => "image/jpeg",
        "image/svg+xml" => "image/svg+xml",
        "image/webp" => "image/webp",
        "image/gif" => "image/gif",
        _ => return None,
    };
    if bytes.is_empty() || bytes.len() > 64 * 1024 {
        return None;
    }
    Some(format!("data:{mime};base64,{}", base64_encode(bytes)))
}

fn fetch_favicon_bytes(url: &Url) -> Result<(String, Vec<u8>), String> {
    let response = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(4))
        .build()
        .get(url.as_str())
        .set("Accept", "image/*,*/*;q=0.5")
        .call()
        .map_err(|e| e.to_string())?;
    let content_type = response.header("Content-Type").unwrap_or("").to_string();
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(64 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok((content_type, bytes))
}

async fn fetch_favicon(app: &AppHandle, tab_id: u32, raw_url: String) {
    let Some(url) = valid_favicon_url(&raw_url) else {
        return;
    };
    let host = url.host_str().unwrap_or("").to_lowercase();
    if host.is_empty() {
        return;
    }
    let cached = {
        let st = app.state::<AppState>();
        st.store.lock().ok().and_then(|s| s.cached_favicon(&host))
    };
    if let Some(data_url) = cached {
        apply_favicon(app, tab_id, host, data_url);
        return;
    }
    let fetched = tauri::async_runtime::spawn_blocking(move || fetch_favicon_bytes(&url)).await;
    let Ok(Ok((content_type, bytes))) = fetched else {
        return;
    };
    let Some(data_url) = data_url_for_icon(&content_type, &bytes) else {
        return;
    };
    {
        let st = app.state::<AppState>();
        if let Ok(mut store) = st.store.lock() {
            store.cache_favicon(&host, &data_url);
        }
    }
    apply_favicon(app, tab_id, host, data_url);
}

// ---------------------------------------------------------------------------
// Raccourcis du nouvel onglet
// ---------------------------------------------------------------------------

fn default_shortcuts() -> serde_json::Value {
    serde_json::json!([
        { "name": "Google", "url": "https://www.google.com/", "icon": "google" }
    ])
}

fn html_attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let needle = format!("{name}=");
    let mut from = 0;
    while let Some(pos) = lower[from..].find(&needle) {
        let abs = from + pos;
        let boundary = abs == 0
            || lower[..abs]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_whitespace() || c == '<');
        if boundary {
            let rest = tag[abs + needle.len()..].trim_start();
            let mut chars = rest.chars();
            let first = chars.next()?;
            if first == '"' || first == '\'' {
                let inner = &rest[1..];
                let end = inner.find(first)?;
                return Some(inner[..end].to_string());
            }
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '>')
                .unwrap_or(rest.len());
            return Some(rest[..end].to_string());
        }
        from = abs + needle.len();
    }
    None
}

/// Extrait l'URL absolue de l'icône déclarée par une page HTML.
fn extract_icon_href(html: &str, base: &Url) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(pos) = lower[from..].find("<link") {
        let start = from + pos;
        let end = lower[start..].find('>').map(|e| start + e)?;
        let tag = &html[start..end];
        if let Some(rel) = html_attr(tag, "rel") {
            let rel = rel.to_ascii_lowercase();
            let is_icon = rel
                .split_whitespace()
                .any(|r| matches!(r, "icon" | "shortcut" | "apple-touch-icon"));
            if is_icon && let Some(href) = html_attr(tag, "href") {
                let href = href.trim();
                if !href.is_empty()
                    && !href.to_ascii_lowercase().starts_with("data:")
                    && let Ok(url) = base.join(href)
                    && matches!(url.scheme(), "http" | "https")
                {
                    return Some(url.to_string());
                }
            }
        }
        from = start + 5;
    }
    None
}

fn origin_favicon_url(parsed: &Url) -> Option<String> {
    let host = parsed.host_str()?;
    let mut origin = format!("{}://{}", parsed.scheme(), host);
    if let Some(port) = parsed.port() {
        origin.push_str(&format!(":{port}"));
    }
    Some(format!("{origin}/favicon.ico"))
}

/// Tente de récupérer une icône de site : d'abord celle déclarée par la page,
/// sinon `/favicon.ico` à la racine de l'origine.
fn fetch_site_icon(page_url: &str) -> Option<String> {
    let parsed = Url::parse(page_url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(4))
        .build();
    if let Ok(response) = agent
        .get(parsed.as_str())
        .set("Accept", "text/html,application/xhtml+xml")
        .call()
    {
        let content_type = response
            .header("Content-Type")
            .unwrap_or("")
            .to_ascii_lowercase();
        if content_type.contains("html") {
            let mut html = String::new();
            let _ = response
                .into_reader()
                .take(256 * 1024)
                .read_to_string(&mut html);
            if let Some(href) = extract_icon_href(&html, &parsed)
                && let Ok(icon_url) = Url::parse(&href)
                && let Ok((ct, bytes)) = fetch_favicon_bytes(&icon_url)
                && let Some(data) = data_url_for_icon(&ct, &bytes)
            {
                return Some(data);
            }
        }
    }
    let fallback = Url::parse(&origin_favicon_url(&parsed)?).ok()?;
    let (ct, bytes) = fetch_favicon_bytes(&fallback).ok()?;
    data_url_for_icon(&ct, &bytes)
}

/// Ajoute (ou met à jour) un raccourci dans l'état du nouvel onglet.
fn merge_shortcut(
    state: &mut serde_json::Value,
    name: &str,
    url: &str,
    icon: Option<String>,
) -> Result<(), String> {
    let parsed = Url::parse(url.trim()).map_err(|_| "URL invalide".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("URL invalide".to_string());
    }
    let clean_url = parsed.to_string();
    let host = parsed.host_str().unwrap_or("").to_string();
    let name = name.trim();
    let name: String = if name.is_empty() {
        host.clone()
    } else {
        name.chars().take(60).collect()
    };
    if !state.is_object() {
        *state = serde_json::json!({});
    }
    let obj = state.as_object_mut().ok_or("état invalide")?;
    let arr = obj
        .entry("shortcuts")
        .or_insert_with(default_shortcuts)
        .as_array_mut()
        .ok_or("raccourcis invalides")?;
    let icon_value = match icon {
        Some(ref data) if data.starts_with("data:image/") => serde_json::json!(data),
        _ => serde_json::Value::Null,
    };
    if let Some(existing) = arr
        .iter_mut()
        .find(|item| item.get("url").and_then(|u| u.as_str()) == Some(clean_url.as_str()))
    {
        existing["name"] = serde_json::json!(name);
        if !icon_value.is_null() {
            existing["icon"] = icon_value;
        }
        return Ok(());
    }
    if arr.len() >= 24 {
        return Err("limite de raccourcis atteinte (24)".to_string());
    }
    arr.push(serde_json::json!({
        "name": name,
        "url": clean_url,
        "icon": icon_value,
    }));
    Ok(())
}

fn apply_favicon(app: &AppHandle, tab_id: u32, host: String, data_url: String) {
    let st = app.state::<AppState>();
    let changed = {
        let Ok(mut inner) = st.inner.lock() else {
            return;
        };
        let Some(tab) = inner.tabs.iter_mut().find(|t| t.id == tab_id) else {
            return;
        };
        let tab_host = Url::parse(&tab.url)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_lowercase()))
            .unwrap_or_default();
        if tab_host != host || tab.favicon.as_deref() == Some(data_url.as_str()) {
            false
        } else {
            tab.favicon = Some(data_url);
            true
        }
    };
    if changed {
        emit_tabs(app);
    }
}

// ---------------------------------------------------------------------------
// Cœur des opérations (appelables depuis les commandes et les callbacks)
// ---------------------------------------------------------------------------

async fn core_activate(app: &AppHandle, id: u32) -> Result<(), String> {
    let st = app.state::<AppState>();
    let (labels, panel, fullscreen, zoom) = {
        let inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        let labels: Vec<(u32, String)> =
            inner.tabs.iter().map(|t| (t.id, t.label.clone())).collect();
        (labels, inner.panel, inner.fullscreen, inner.zoom)
    };

    let window = app.get_window("main").ok_or("fenêtre principale absente")?;
    let (w, h) = logical_size(&window)?;

    for (tab_id, label) in labels {
        if let Some(webview) = app.get_webview(&label) {
            if tab_id == id && (fullscreen || !panel) {
                let bounds = if fullscreen {
                    content_bounds_full(w, h)
                } else {
                    content_bounds(w, h)
                };
                webview.set_bounds(bounds).map_err(|e| e.to_string())?;
                webview.show().map_err(|e| e.to_string())?;
                let _ = webview.set_zoom(zoom);
                let _ = webview.set_focus();
                if fullscreen {
                    let _ = webview.eval("window.__PLAZM_FS=true;");
                }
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
    core_new_tab_at(app, input, None).await
}

/// Crée un onglet. `after` = identifiant de l'onglet après lequel insérer
/// (ouverture adjacente, style Safari) ; sinon ajout en fin de liste.
async fn core_new_tab_at(
    app: &AppHandle,
    input: Option<String>,
    after: Option<u32>,
) -> Result<(), String> {
    let engine = engine_of(app);
    let (new_tab_mode, new_tab_url) = {
        let st = app.state::<AppState>();
        let store = st.store.lock().map_err(|_| "profil verrouillé")?;
        (
            store.settings.new_tab_mode.clone(),
            store.settings.new_tab_url.clone(),
        )
    };
    let target = match input {
        Some(raw) => {
            let normalized = normalize_input(&raw, &engine)?;
            validate_url(&normalized)?;
            Some(normalized)
        }
        None => {
            if new_tab_mode == "url" && !new_tab_url.trim().is_empty() {
                let normalized = normalize_input(&new_tab_url, &engine)?;
                validate_url(&normalized)?;
                Some(normalized)
            } else {
                None
            }
        }
    };

    let st = app.state::<AppState>();
    let initial_favicon = target.as_deref().and_then(|u| {
        let host = Url::parse(u).ok()?.host_str()?.to_string();
        st.store
            .lock()
            .ok()
            .and_then(|store| store.cached_favicon(&host))
    });
    let (id, label) = {
        let mut inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        let id = inner.next_id;
        inner.next_id += 1;
        let label = format!("content-{id}");
        let favicon = initial_favicon;
        let tab = Tab {
            id,
            label: label.clone(),
            url: target.clone().unwrap_or_default(),
            title: String::new(),
            loading: true,
            favicon,
        };
        match after.and_then(|anchor| inner.tabs.iter().position(|t| t.id == anchor)) {
            Some(pos) => inner.tabs.insert(pos + 1, tab),
            None => inner.tabs.push(tab),
        }
        (id, label)
    };

    let webview_url = match &target {
        Some(url) => WebviewUrl::External(url.parse::<Url>().map_err(|e| e.to_string())?),
        None => WebviewUrl::App("newtab.html".into()),
    };

    let app_title = app.clone();
    let app_load = app.clone();
    let app_nav = app.clone();
    let app_new = app.clone();
    let app_perm = app.clone();
    let app_dl = app.clone();
    let builder = WebviewBuilder::new(label.clone(), webview_url)
        .initialization_script(CONTENT_SCRIPT)
        .on_document_title_changed(move |_webview, title| {
            handle_title(&app_title, id, title);
        })
        .on_page_load(move |_webview, payload| {
            handle_page_load(&app_load, id, payload.event(), payload.url());
        })
        .on_navigation(move |url| handle_navigation(&app_nav, id, url))
        .on_new_window(move |url, _features| {
            // target="_blank" / window.open : nouvel onglet, jamais de fenêtre
            // système non maîtrisée. L'onglet d'origine reste ouvert.
            if matches!(url.scheme(), "http" | "https") {
                let app = app_new.clone();
                let target = url.to_string();
                let after = if link_open_adjacent(&app) {
                    Some(id)
                } else {
                    None
                };
                spawn_new_tab(app, target, after);
            }
            NewWindowResponse::Deny
        })
        .on_permission_request(move |webview, kind| {
            handle_permission_request(&app_perm, &webview, kind)
        })
        .on_download(move |_webview, event| handle_download_event(&app_dl, id, event));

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

fn spawn_new_tab(app: AppHandle, target: String, after: Option<u32>) {
    tauri::async_runtime::spawn(async move {
        let _ = core_new_tab_at(&app, Some(target), after).await;
    });
}

fn link_open_adjacent(app: &AppHandle) -> bool {
    app.state::<AppState>()
        .store
        .lock()
        .map(|s| s.settings.link_open_position != "end")
        .unwrap_or(true)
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
    let mut leave_fullscreen = false;
    {
        let st = app.state::<AppState>();
        let mut inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        inner.panel = open;
        if open && inner.fullscreen {
            inner.fullscreen = false;
            leave_fullscreen = true;
        }
    }
    if leave_fullscreen {
        if let Some(window) = app.get_window("main") {
            let _ = window.set_fullscreen(false);
        }
        if let Some((_, label, _, _)) = active_tab(app)
            && let Some(webview) = app.get_webview(&label)
        {
            let _ = webview.eval("window.__PLAZM_FS=false;");
        }
        let _ = app.emit("fullscreen:changed", false);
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

#[tauri::command]
async fn popup_show(
    app: AppHandle,
    kind: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    id: Option<u32>,
) -> Result<(), String> {
    if !matches!(
        kind.as_str(),
        "menu"
            | "settings"
            | "downloads"
            | "download-request"
            | "history"
            | "bookmarks"
            | "updates"
            | "about"
    ) {
        return Err("type de popup invalide".to_string());
    }
    core_panel(&app, false).await?;
    let window = app.get_window("main").ok_or("fenêtre principale absente")?;
    let origin = window.inner_position().map_err(|e| e.to_string())?;
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let (main_w, main_h) = logical_size(&window)?;
    let width = w.max(280.0).min(main_w.max(280.0));
    let height = h.max(160.0).min(main_h.max(160.0));
    let origin_x = origin.x as f64 / scale;
    let origin_y = origin.y as f64 / scale;
    let abs_x = (origin_x + x).clamp(origin_x, (origin_x + main_w - width).max(origin_x));
    let abs_y = (origin_y + y).clamp(origin_y, (origin_y + main_h - height).max(origin_y));

    if let Some(overlay) = app.get_webview_window("overlay") {
        overlay
            .set_position(LogicalPosition::new(abs_x, abs_y))
            .map_err(|e| e.to_string())?;
        overlay
            .set_size(LogicalSize::new(width, height))
            .map_err(|e| e.to_string())?;
        overlay.show().map_err(|e| e.to_string())?;
        overlay.set_always_on_top(true).map_err(|e| e.to_string())?;
        overlay.set_focus().map_err(|e| e.to_string())?;
        let _ = app.emit("popup:show", serde_json::json!({ "kind": kind, "id": id }));
        return Ok(());
    }

    let path = match id {
        Some(id) => format!("index.html?popup={}&id={}", kind, id),
        None => format!("index.html?popup={}", kind),
    };
    let overlay: WebviewWindow =
        tauri::WebviewWindowBuilder::new(&app, "overlay", WebviewUrl::App(path.into()))
            .title("Plazm Browser")
            .inner_size(width, height)
            .position(abs_x, abs_y)
            .decorations(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .shadow(false)
            .transparent(true)
            .focused(false)
            .visible(false)
            .build()
            .map_err(|e| format!("overlay : {e}"))?;
    overlay.show().map_err(|e| e.to_string())?;
    overlay.set_always_on_top(true).map_err(|e| e.to_string())?;
    overlay.set_focus().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn popup_hide(app: AppHandle) -> Result<(), String> {
    if let Some(overlay) = app.get_webview_window("overlay") {
        overlay.hide().map_err(|e| e.to_string())?;
    }
    core_panel(&app, false).await
}

async fn core_set_fullscreen(app: &AppHandle, on: bool) -> Result<bool, String> {
    let window = app.get_window("main").ok_or("fenêtre principale absente")?;
    {
        let st = app.state::<AppState>();
        let mut inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        inner.fullscreen = on;
        if on {
            inner.panel = false;
        }
    }
    let current = window.is_fullscreen().unwrap_or(false);
    if current != on {
        window.set_fullscreen(on).map_err(|e| e.to_string())?;
    }
    if let Some((_, label, _, _)) = active_tab(app)
        && let Some(webview) = app.get_webview(&label)
    {
        let _ = webview.eval(if on {
            "window.__PLAZM_FS=true;"
        } else {
            "window.__PLAZM_FS=false;"
        });
    }
    relayout(app);
    let _ = app.emit("fullscreen:changed", on);
    let _ = app.emit("panel:changed", false);
    if !on
        && let Some((_, label, _, _)) = active_tab(app)
        && let Some(webview) = app.get_webview(&label)
    {
        let _ = webview.set_focus();
    }
    Ok(on)
}

async fn core_focus_chrome(app: &AppHandle) -> Result<(), String> {
    let fullscreen = {
        let st = app.state::<AppState>();
        let mut inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        let was = inner.fullscreen;
        inner.fullscreen = false;
        inner.panel = false;
        was
    };
    if fullscreen {
        if let Some(window) = app.get_window("main") {
            let _ = window.set_fullscreen(false);
        }
        if let Some((_, label, _, _)) = active_tab(app)
            && let Some(webview) = app.get_webview(&label)
        {
            let _ = webview.eval("window.__PLAZM_FS=false;");
        }
        relayout(app);
        let _ = app.emit("fullscreen:changed", false);
        let _ = app.emit("panel:changed", false);
    }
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
        "fullscreen" => {
            let current = {
                let st = app.state::<AppState>();
                st.inner.lock().map(|i| i.fullscreen).unwrap_or(false)
            };
            core_set_fullscreen(app, !current).await.map(|_| ())
        }
        "exfull" => core_set_fullscreen(app, false).await.map(|_| ()),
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
            let after = if link_open_adjacent(app) {
                Some(id)
            } else {
                None
            };
            core_new_tab_at(app, Some(other[5..].to_string()), after).await
        }
        other if other.starts_with("fav:") => {
            let url = other[4..].to_string();
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                fetch_favicon(&app, id, url).await;
            });
            Ok(())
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
        let host = url.host_str().unwrap_or("").to_lowercase();
        let cached = st.store.lock().ok().and_then(|s| s.cached_favicon(&host));
        let Ok(mut inner) = st.inner.lock() else {
            return true;
        };
        if let Some(tab) = inner.tabs.iter_mut().find(|t| t.id == id) {
            tab.url = url.to_string();
            tab.loading = true;
            if cached.is_some() {
                tab.favicon = cached;
            }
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
    let current = {
        let st = app.state::<AppState>();
        let inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        inner.fullscreen
    };
    core_set_fullscreen(&app, !current).await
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
// Onglets : réordonnancement, suggestions live, nouvel onglet, permissions,
// téléchargements
// ---------------------------------------------------------------------------

#[tauri::command]
async fn reorder_tab(app: AppHandle, id: u32, index: usize) -> Result<(), String> {
    let st = app.state::<AppState>();
    {
        let mut inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        let Some(pos) = inner.tabs.iter().position(|t| t.id == id) else {
            return Err("onglet inconnu".to_string());
        };
        let tab = inner.tabs.remove(pos);
        let idx = index.min(inner.tabs.len());
        inner.tabs.insert(idx, tab);
    }
    emit_tabs(&app);
    Ok(())
}

#[tauri::command]
async fn live_suggest(app: AppHandle, query: String) -> Result<Vec<String>, String> {
    let q = query.trim().to_string();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let (enabled, engine) = {
        let st = app.state::<AppState>();
        let store = st.store.lock().map_err(|_| "profil verrouillé")?;
        (
            store.settings.live_suggestions,
            store.settings.search_engine.clone(),
        )
    };
    if !enabled {
        return Ok(Vec::new());
    }
    tauri::async_runtime::spawn_blocking(move || live_suggest_sync(&engine, &q))
        .await
        .map_err(|e| format!("suggestions : {e}"))?
}

fn weather_sync(city: &str) -> Result<serde_json::Value, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(5))
        .build();
    let geo_url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=en&format=json",
        percent_encode(city)
    );
    let geo_body = agent
        .get(&geo_url)
        .call()
        .map_err(|e| e.to_string())?
        .into_string()
        .map_err(|e| e.to_string())?;
    let geo: serde_json::Value = serde_json::from_str(&geo_body).map_err(|e| e.to_string())?;
    let place = geo
        .get("results")
        .and_then(|r| r.get(0))
        .ok_or("ville introuvable")?;
    let lat = place
        .get("latitude")
        .and_then(|v| v.as_f64())
        .ok_or("latitude absente")?;
    let lon = place
        .get("longitude")
        .and_then(|v| v.as_f64())
        .ok_or("longitude absente")?;
    let name = place.get("name").and_then(|v| v.as_str()).unwrap_or(city);
    let forecast_url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,weather_code&timezone=auto"
    );
    let forecast_body = agent
        .get(&forecast_url)
        .call()
        .map_err(|e| e.to_string())?
        .into_string()
        .map_err(|e| e.to_string())?;
    let forecast: serde_json::Value =
        serde_json::from_str(&forecast_body).map_err(|e| e.to_string())?;
    let current = forecast.get("current").cloned().unwrap_or_default();
    Ok(serde_json::json!({
        "city": name,
        "temperature": current.get("temperature_2m").and_then(|v| v.as_f64()),
        "code": current.get("weather_code").and_then(|v| v.as_i64()).unwrap_or(0),
    }))
}

#[tauri::command]
async fn weather_fetch(city: String) -> Result<serde_json::Value, String> {
    let city = city.trim().to_string();
    if city.is_empty() {
        return Err("ville vide".to_string());
    }
    tauri::async_runtime::spawn_blocking(move || weather_sync(&city))
        .await
        .map_err(|e| format!("météo : {e}"))?
}

#[tauri::command]
async fn newtab_get(app: AppHandle) -> Result<serde_json::Value, String> {
    let st = app.state::<AppState>();
    let store = st.store.lock().map_err(|_| "profil verrouillé")?;
    Ok(store.newtab.clone())
}

#[tauri::command]
async fn newtab_set(app: AppHandle, state: serde_json::Value) -> Result<(), String> {
    if !state.is_object() {
        return Err("disposition invalide".to_string());
    }
    let raw_len = serde_json::to_string(&state)
        .map(|s| s.len())
        .unwrap_or(usize::MAX);
    if raw_len > 200_000 {
        return Err("disposition trop volumineuse".to_string());
    }
    let st = app.state::<AppState>();
    let mut store = st.store.lock().map_err(|_| "profil verrouillé")?;
    store.newtab = state;
    store.save_newtab();
    Ok(())
}

#[tauri::command]
async fn favicon_get(app: AppHandle, url: String) -> Result<Option<String>, String> {
    let parsed = Url::parse(url.trim()).map_err(|_| "URL invalide".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("URL invalide".to_string());
    }
    let host = parsed.host_str().unwrap_or("").to_lowercase();
    {
        let st = app.state::<AppState>();
        if let Ok(store) = st.store.lock()
            && let Some(cached) = store.cached_favicon(&host)
        {
            return Ok(Some(cached));
        }
    }
    let target = parsed.to_string();
    let fetched = tauri::async_runtime::spawn_blocking(move || fetch_site_icon(&target)).await;
    let icon = match fetched {
        Ok(Some(data)) => {
            let st = app.state::<AppState>();
            if let Ok(mut store) = st.store.lock() {
                store.cache_favicon(&host, &data);
            }
            Some(data)
        }
        _ => None,
    };
    Ok(icon)
}

#[tauri::command]
async fn shortcut_add(app: AppHandle, name: String, url: String) -> Result<(), String> {
    let parsed = Url::parse(url.trim()).map_err(|_| "URL invalide".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("URL invalide".to_string());
    }
    let clean_url = parsed.to_string();
    let host = parsed.host_str().unwrap_or("").to_lowercase();
    let cached = {
        let st = app.state::<AppState>();
        st.store
            .lock()
            .ok()
            .and_then(|store| store.cached_favicon(&host))
    };
    let icon = match cached {
        Some(data) => Some(data),
        None => {
            let target = clean_url.clone();
            let fetched = tauri::async_runtime::spawn_blocking(move || fetch_site_icon(&target))
                .await
                .ok()
                .flatten();
            if let Some(ref data) = fetched {
                let st = app.state::<AppState>();
                if let Ok(mut store) = st.store.lock() {
                    store.cache_favicon(&host, data);
                }
            }
            fetched
        }
    };
    let st = app.state::<AppState>();
    let mut store = st.store.lock().map_err(|_| "profil verrouillé")?;
    let mut state = store.newtab.clone();
    merge_shortcut(&mut state, &name, &clean_url, icon)?;
    store.newtab = state.clone();
    store.save_newtab();
    drop(store);
    let _ = app.emit("newtab:updated", state);
    Ok(())
}

#[tauri::command]
async fn permissions_list(app: AppHandle) -> Result<Vec<store::PermissionRule>, String> {
    let st = app.state::<AppState>();
    let store = st.store.lock().map_err(|_| "profil verrouillé")?;
    Ok(store.permissions.clone())
}

#[tauri::command]
async fn permission_set(
    app: AppHandle,
    origin: String,
    kind: String,
    decision: String,
) -> Result<(), String> {
    let origin = origin.trim().to_lowercase();
    if !origin.starts_with("http://") && !origin.starts_with("https://") {
        return Err("origine invalide".to_string());
    }
    if !matches!(
        kind.as_str(),
        "camera" | "mic" | "notifications" | "geolocation" | "usb" | "clipboard"
    ) {
        return Err("permission inconnue".to_string());
    }
    if !matches!(decision.as_str(), "allow" | "deny") {
        return Err("décision invalide".to_string());
    }
    let st = app.state::<AppState>();
    let mut store = st.store.lock().map_err(|_| "profil verrouillé")?;
    store.set_permission(&origin, &kind, &decision);
    Ok(())
}

#[tauri::command]
async fn permissions_clear(app: AppHandle, origin: Option<String>) -> Result<(), String> {
    let st = app.state::<AppState>();
    let mut store = st.store.lock().map_err(|_| "profil verrouillé")?;
    store.clear_permissions(origin.as_deref());
    Ok(())
}

#[tauri::command]
async fn download_rules_list(app: AppHandle) -> Result<Vec<store::DownloadRule>, String> {
    let st = app.state::<AppState>();
    let store = st.store.lock().map_err(|_| "profil verrouillé")?;
    Ok(store.download_rules.clone())
}

#[tauri::command]
async fn download_rule_add(app: AppHandle, pattern: String, action: String) -> Result<(), String> {
    let st = app.state::<AppState>();
    let mut store = st.store.lock().map_err(|_| "profil verrouillé")?;
    if store.add_download_rule(&pattern, &action) {
        Ok(())
    } else {
        Err("règle invalide".to_string())
    }
}

#[tauri::command]
async fn download_rule_remove(app: AppHandle, pattern: String) -> Result<(), String> {
    let st = app.state::<AppState>();
    let mut store = st.store.lock().map_err(|_| "profil verrouillé")?;
    store.remove_download_rule(&pattern);
    Ok(())
}

#[tauri::command]
async fn downloads_list(app: AppHandle) -> Result<Vec<DownloadItem>, String> {
    let st = app.state::<AppState>();
    let inner = st.inner.lock().map_err(|_| "état verrouillé")?;
    Ok(inner.downloads.clone())
}

#[tauri::command]
async fn download_accept(app: AppHandle, id: u32) -> Result<(), String> {
    let pending = {
        let st = app.state::<AppState>();
        let mut inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        inner
            .pending_downloads
            .remove(&id)
            .ok_or("téléchargement inconnu")?
    };
    start_download(&app, id, pending);
    Ok(())
}

#[tauri::command]
async fn download_refuse(app: AppHandle, id: u32) -> Result<(), String> {
    {
        let st = app.state::<AppState>();
        let mut inner = st.inner.lock().map_err(|_| "état verrouillé")?;
        inner.pending_downloads.remove(&id);
        if let Some(item) = inner.downloads.iter_mut().find(|d| d.id == id) {
            item.state = "denied".to_string();
        }
    }
    emit_downloads(&app);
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
            popup_show,
            popup_hide,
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
            reorder_tab,
            live_suggest,
            weather_fetch,
            newtab_get,
            newtab_set,
            favicon_get,
            shortcut_add,
            permissions_list,
            permission_set,
            permissions_clear,
            download_rules_list,
            download_rule_add,
            download_rule_remove,
            downloads_list,
            download_accept,
            download_refuse,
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
    use std::collections::{BTreeMap, BTreeSet};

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

    #[test]
    fn origin_ignores_path_and_query() {
        let url = Url::parse("https://Example.org:8443/a/b?x=1").unwrap();
        assert_eq!(origin_of(&url), "https://example.org:8443");
        let plain = Url::parse("http://example.org/watch?v=1").unwrap();
        assert_eq!(origin_of(&plain), "http://example.org");
        assert_eq!(origin_of(&Url::parse("about:blank").unwrap()), "about://");
    }

    #[test]
    fn sanitize_filename_strips_paths_and_reserved_chars() {
        assert_eq!(sanitize_filename("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_filename("C:\\Windows\\evil.exe"), "evil.exe");
        assert_eq!(sanitize_filename(".."), "download.bin");
        assert_eq!(sanitize_filename("report:2026?.pdf"), "report_2026_.pdf");
        assert_eq!(sanitize_filename("a%20b%2Fc.txt"), "c.txt");
        let long = "x".repeat(300);
        assert_eq!(sanitize_filename(&long).chars().count(), 120);
    }

    #[test]
    fn filename_from_url_handles_query_and_encoding() {
        assert_eq!(
            filename_from_url("https://example.org/files/doc%20final.pdf?token=1"),
            "doc final.pdf"
        );
        assert_eq!(filename_from_url("https://example.org/"), "download.bin");
    }

    #[test]
    fn unique_destination_avoids_collisions() {
        let dir = std::env::temp_dir().join(format!(
            "plazm-dl-{}-{}",
            std::process::id(),
            store::now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("file.zip"), b"x").unwrap();
        let next = unique_destination(&dir, "file.zip");
        assert_eq!(next.file_name().unwrap(), "file (1).zip");
        std::fs::write(&next, b"x").unwrap();
        let third = unique_destination(&dir, "file.zip");
        assert_eq!(third.file_name().unwrap(), "file (2).zip");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn base64_and_percent_decoding_roundtrip() {
        assert_eq!(base64_encode(b"Man"), "TWFu");
        assert_eq!(base64_encode(b"Ma"), "TWE=");
        assert_eq!(base64_encode(b"M"), "TQ==");
        assert_eq!(base64_encode(b""), "");
        assert_eq!(percent_decode("a%20b%2Bc"), "a b+c");
        assert_eq!(percent_decode("100%"), "100%");
    }

    #[test]
    fn favicon_data_url_accepts_images_only() {
        let png = data_url_for_icon("image/png; charset=binary", b"\x89PNG");
        assert!(
            png.as_deref()
                .unwrap_or("")
                .starts_with("data:image/png;base64,")
        );
        assert!(data_url_for_icon("text/html", b"<html>").is_none());
        assert!(data_url_for_icon("image/png", &[]).is_none());
        assert!(data_url_for_icon("image/png", &vec![0u8; 70_000]).is_none());
        assert!(valid_favicon_url("javascript:alert(1)").is_none());
        assert!(valid_favicon_url("data:image/png;base64,AA").is_none());
        assert!(valid_favicon_url("https://example.org/favicon.ico").is_some());
    }

    #[test]
    fn suggestions_parser_handles_duckduckgo_and_google() {
        let ddg = r#"[{"phrase":"rust lang"},{"phrase":"rust book"},{"phrase":"rust lang"},{"phrase":""}]"#;
        let out = parse_suggestions("duckduckgo", ddg);
        assert_eq!(out, vec!["rust lang".to_string(), "rust book".to_string()]);

        let google = r#"["rust",["rust lang","rust compiler","rust"]]"#;
        let out = parse_suggestions("google", google);
        assert_eq!(
            out,
            vec![
                "rust lang".to_string(),
                "rust compiler".to_string(),
                "rust".to_string()
            ]
        );
        assert!(parse_suggestions("duckduckgo", "not json").is_empty());
    }

    #[test]
    fn default_shortcuts_only_google_with_logo() {
        let list = default_shortcuts();
        let arr = list.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["name"], "Google");
        assert_eq!(arr[0]["url"], "https://www.google.com/");
        assert_eq!(arr[0]["icon"], "google");
    }

    #[test]
    fn merge_shortcut_adds_updates_and_rejects_invalid() {
        let mut state = serde_json::json!({});
        merge_shortcut(&mut state, "YouTube", "https://youtube.com/", None).unwrap();
        let arr = state["shortcuts"].as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["name"], "Google");
        assert_eq!(arr[1]["url"], "https://youtube.com/");
        assert!(arr[1]["icon"].is_null());

        // Même URL : mise à jour du nom sans doublon.
        merge_shortcut(&mut state, "YouTube TV", "https://youtube.com/", None).unwrap();
        let arr = state["shortcuts"].as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[1]["name"], "YouTube TV");

        // Nom vide : repli sur l'hôte, icône data URI acceptée.
        merge_shortcut(
            &mut state,
            "  ",
            "https://example.org/page",
            Some("data:image/png;base64,AA==".to_string()),
        )
        .unwrap();
        let arr = state["shortcuts"].as_array().unwrap();
        assert_eq!(arr[2]["name"], "example.org");
        assert_eq!(arr[2]["icon"], "data:image/png;base64,AA==");

        // Icône non data URI refusée et URL invalide rejetée.
        assert!(merge_shortcut(&mut state, "X", "javascript:alert(1)", None).is_err());
        merge_shortcut(
            &mut state,
            "X",
            "https://x.test/",
            Some("https://evil/icon".to_string()),
        )
        .unwrap();
        let arr = state["shortcuts"].as_array().unwrap();
        assert!(arr[3]["icon"].is_null());
    }

    #[test]
    fn extract_icon_href_resolves_relative_and_skips_data() {
        let base = Url::parse("https://example.org/a/b").unwrap();
        let html =
            r#"<link rel="icon" href="/static/icon.png"><link rel="stylesheet" href="x.css">"#;
        assert_eq!(
            extract_icon_href(html, &base).as_deref(),
            Some("https://example.org/static/icon.png")
        );
        let data = r#"<link rel="shortcut icon" href="data:image/png;base64,AA">"#;
        assert!(extract_icon_href(data, &base).is_none());
        let empty = r#"<link rel="icon" href="">"#;
        assert!(extract_icon_href(empty, &base).is_none());
    }

    /* ---------- Parité i18n : 11 langues, mêmes clés, aucune clé utilisée absente ---------- */
    fn matching_brace(src: &str, open: usize) -> usize {
        let bytes = src.as_bytes();
        let mut depth = 0usize;
        let mut in_str = false;
        let mut escape = false;
        for (idx, &byte) in bytes.iter().enumerate().skip(open) {
            let ch = byte as char;
            if in_str {
                if escape {
                    escape = false;
                } else if ch == '\\' {
                    escape = true;
                } else if ch == '"' {
                    in_str = false;
                }
            } else if ch == '"' {
                in_str = true;
            } else if ch == '{' {
                depth += 1;
            } else if ch == '}' {
                depth -= 1;
                if depth == 0 {
                    return idx;
                }
            }
        }
        panic!("accolade i18n non fermée");
    }

    fn js_block<'a>(src: &'a str, marker: &str) -> &'a str {
        let start = src.find(marker).expect("marqueur i18n absent");
        let open = start + src[start..].find('{').expect("accolade i18n absente");
        let end = matching_brace(src, open);
        &src[open..=end]
    }

    fn js_keys(body: &str) -> BTreeSet<String> {
        let bytes = body.as_bytes();
        let mut keys = BTreeSet::new();
        let mut i = 0;
        while i < bytes.len() {
            let ch = bytes[i] as char;
            if ch == '"' {
                let start = i + 1;
                let mut j = start;
                let mut escape = false;
                while j < bytes.len() {
                    let c = bytes[j] as char;
                    if escape {
                        escape = false;
                    } else if c == '\\' {
                        escape = true;
                    } else if c == '"' {
                        break;
                    }
                    j += 1;
                }
                let mut k = j + 1;
                while k < bytes.len() && (bytes[k] as char).is_whitespace() {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b':' {
                    keys.insert(body[start..j].to_string());
                }
                i = j + 1;
            } else if ch.is_ascii_alphabetic() || ch == '_' {
                let start = i;
                let mut j = i;
                while j < bytes.len()
                    && ((bytes[j] as char).is_ascii_alphanumeric() || bytes[j] == b'_')
                {
                    j += 1;
                }
                let mut k = j;
                while k < bytes.len() && (bytes[k] as char).is_whitespace() {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b':' {
                    keys.insert(body[start..j].to_string());
                }
                i = j;
            } else {
                i += 1;
            }
        }
        keys
    }

    fn js_languages(block: &str) -> BTreeMap<String, BTreeSet<String>> {
        let bytes = block.as_bytes();
        let mut langs = BTreeMap::new();
        let mut i = 1;
        while i + 3 < bytes.len() {
            if bytes[i].is_ascii_lowercase()
                && bytes[i + 1].is_ascii_lowercase()
                && bytes[i + 2] == b':'
                && bytes[i + 3] == b'{'
            {
                let code = &block[i..i + 2];
                let end = matching_brace(block, i + 3);
                langs.insert(code.to_string(), js_keys(&block[i + 4..end]));
                i = end + 1;
            } else {
                i += 1;
            }
        }
        langs
    }

    fn literal_t_keys(src: &str, prefix: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut from = 0;
        while let Some(pos) = src[from..].find(prefix) {
            let abs = from + pos;
            let boundary_ok = abs == 0 || {
                let prev = src.as_bytes()[abs - 1] as char;
                !prev.is_ascii_alphanumeric() && prev != '_'
            };
            let start = abs + prefix.len();
            if boundary_ok && let Some(end) = src[start..].find('"') {
                out.insert(src[start..start + end].to_string());
            }
            from = start;
        }
        out
    }

    fn assert_same_keys(name: &str, langs: &BTreeMap<String, BTreeSet<String>>) {
        assert_eq!(langs.len(), 11, "{name} : 11 langues attendues");
        let en = langs.get("en").expect("langue en");
        for (lang, keys) in langs {
            assert_eq!(keys, en, "{name} : clés différentes pour {lang}");
        }
    }

    #[test]
    fn tab_bar_overflow_keeps_every_tab_reachable() {
        let src = include_str!("../dist/index.html");
        let tabs_rule = src
            .split("#tabs{")
            .nth(1)
            .and_then(|tail| tail.split('}').next())
            .expect("règle #tabs");
        for expected in [
            "overflow-x:auto",
            "flex:1",
            "min-width:0",
            "overscroll-behavior-x:contain",
        ] {
            assert!(
                tabs_rule.contains(expected),
                "règle #tabs : {expected} absent"
            );
        }
        let tab_rule = src
            .split(".tab{")
            .nth(1)
            .and_then(|tail| tail.split('}').next())
            .expect("règle .tab");
        assert!(tab_rule.contains("min-width:72px"));
        assert!(tab_rule.contains("flex:1 1 160px"));
        assert!(src.contains(".tab .ttl{flex:1;min-width:0;"));
        assert!(src.contains("requestAnimationFrame(revealActiveTab)"));
        assert!(src.contains("$(\"#tabs\").addEventListener(\"wheel\""));
        assert!(src.contains("el.scrollLeft += delta"));
        let tabbar = src
            .split("<div id=\"tabbar\">")
            .nth(1)
            .and_then(|tail| tail.split("<div id=\"toolbar\">").next())
            .expect("bloc #tabbar");
        assert!(!tabbar.contains("class=\"grow\""));
        assert!(tabbar.contains("id=\"btn-newtab\""));
    }

    #[test]
    fn native_popup_branding_and_download_indicators() {
        let src = include_str!("../dist/index.html");
        for expected in [
            "const POPUP_MODE = POPUP_PARAMS.has(\"popup\")",
            "async function showNativePopup(kind)",
            "async function openPopupPanel(kind, id)",
            "if (await openPanel(\"menu\")) return;",
            "if (await openPanel(\"settings\")) return;",
            "if (await openPanel(\"downloads\")) return;",
            "if (await openPanel(\"download-request\")) return;",
            "#btn-downloads.downloading::before",
            "syncDownloadButton()",
            "<img class=\"logo-mark\" src=\"plazm-logo.png\"",
            "<link rel=\"icon\" type=\"image/png\" href=\"plazm-logo.png\">",
        ] {
            assert!(src.contains(expected), "invariant absent : {expected}");
        }
        let newtab = include_str!("../dist/newtab.html");
        assert!(newtab.contains("<img class=\"orb\" src=\"plazm-logo.png\""));
        let capabilities = include_str!("../capabilities/default.json");
        assert!(capabilities.contains("\"overlay\""));
        let rust = include_str!("main.rs");
        assert!(rust.contains("async fn popup_show("));
        assert!(rust.contains("async fn popup_hide("));
        assert!(rust.contains("WebviewWindowBuilder::new(&app, \"overlay\""));
    }

    #[test]
    fn newtab_shares_all_theme_tokens_with_chrome() {
        let index = include_str!("../dist/index.html");
        let newtab = include_str!("../dist/newtab.html");
        let themes = include_str!("../dist/themes.css");
        for html in [index, newtab] {
            assert!(html.contains("<link rel=\"stylesheet\" href=\"themes.css\">"));
        }
        for theme in [
            "light", "dark", "midnight", "ocean", "forest", "sunset", "rose", "nord", "dracula",
            "sepia", "mono", "neon", "sakura", "coffee",
        ] {
            assert!(themes.contains(&format!("[data-theme=\"{theme}\"]")));
        }
        assert!(newtab.contains("document.documentElement.dataset.theme = resolvedTheme();"));
        assert!(newtab.contains("dataset.themeChoice = settings.theme || \"system\""));
    }

    #[test]
    fn downloads_have_a_red_progress_bar_and_persist_progress() {
        let src = include_str!("../dist/index.html");
        for expected in [
            ".dl-progress{",
            "background:#EA4335",
            "dl-progress-slide",
            "role=\"progressbar\"",
            "aria-valuenow",
            "d.state === \"downloading\"",
        ] {
            assert!(src.contains(expected), "invariant absent : {expected}");
        }
        let rust = include_str!("main.rs");
        assert!(rust.contains("fn emit_download_progress"));
        assert!(rust.contains("item.bytes = bytes;"));
        assert!(rust.contains("item.total = total;"));
    }

    #[test]
    fn i18n_index_covers_every_language_and_used_key() {
        let src = include_str!("../dist/index.html");
        let base = js_block(src, "const I18N = {");
        let extra = js_block(src, "const I18N_EXTRA = {");
        let base_langs = js_languages(base);
        let extra_langs = js_languages(extra);
        assert_same_keys("index I18N", &base_langs);
        assert_same_keys("index I18N_EXTRA", &extra_langs);
        let mut en = base_langs["en"].clone();
        en.extend(extra_langs["en"].iter().cloned());
        for key in literal_t_keys(src, "t(\"") {
            if key.ends_with('.') {
                continue; // clé dynamique, ex. t("downloads." + state)
            }
            assert!(en.contains(&key), "clé t() absente des traductions : {key}");
        }
    }

    #[test]
    fn i18n_newtab_covers_every_language_and_used_key() {
        let src = include_str!("../dist/newtab.html");
        let langs = js_languages(js_block(src, "const T = {"));
        assert_same_keys("newtab T", &langs);
        for key in literal_t_keys(src, "tr(\"") {
            assert!(
                langs["en"].contains(&key),
                "clé tr() absente des traductions : {key}"
            );
        }
    }
}
