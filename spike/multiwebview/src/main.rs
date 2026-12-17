#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Spike Phase 0 — validation de l'architecture multi-webviews de Plasma Web.
//!
//! Objectif : une fenêtre, une webview « chrome », N webviews de contenu
//! positionnées manuellement, plus un overlay dans une fenêtre séparée.
//! Aucune logique produit : uniquement les questions GO/NO-GO du plan.

use serde::Serialize;
use std::sync::Mutex;
use std::time::Instant;
use tauri::webview::WebviewBuilder;
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, State, WebviewUrl, WebviewWindow, Window,
};

/// Hauteur du chrome en pixels logiques (barre d'onglets + barre d'outils).
const CHROME_H: f64 = 96.0;
const OVERLAY_W: f64 = 440.0;
const OVERLAY_H: f64 = 236.0;

#[derive(Default)]
struct SpikeState {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    next_id: u32,
    tabs: Vec<Tab>,
    active: Option<u32>,
    startup: Option<Instant>,
    chrome_ready_ms: Option<u128>,
    creation_ms: Vec<u128>,
}

struct Tab {
    id: u32,
    label: String,
    url: String,
    title: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TabInfo {
    id: u32,
    label: String,
    url: String,
    title: String,
    active: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Stats {
    startup_ms: u64,
    tab_count: usize,
    active: Option<u32>,
    creation_ms: Vec<u64>,
    chrome_h: f64,
}

fn title_for(url: &str) -> String {
    if url.contains("example.com") {
        "Example Domain".into()
    } else if url.contains("wikipedia.org") {
        "Wikipédia".into()
    } else if url.contains("developer.mozilla.org") {
        "MDN Web Docs".into()
    } else {
        url.trim_start_matches("https://")
            .trim_start_matches("http://")
            .split('/')
            .next()
            .unwrap_or("Nouvel onglet")
            .to_string()
    }
}

fn logical_size(window: &Window) -> Result<(f64, f64), String> {
    let size = window.inner_size().map_err(|e| e.to_string())?;
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let logical = size.to_logical::<f64>(scale);
    Ok((logical.width, logical.height))
}

fn content_bounds(w: f64, h: f64) -> tauri::Rect {
    tauri::Rect {
        position: LogicalPosition::new(0.0, CHROME_H).into(),
        size: LogicalSize::new(w.max(200.0), (h - CHROME_H).max(120.0)).into(),
    }
}

fn tab_info(inner: &Inner, tab: &Tab) -> TabInfo {
    TabInfo {
        id: tab.id,
        label: tab.label.clone(),
        url: tab.url.clone(),
        title: tab.title.clone(),
        active: inner.active == Some(tab.id),
    }
}

// ---------------------------------------------------------------------------
// Commandes IPC (toutes `async` : jamais de création de webview en synchrone)
// ---------------------------------------------------------------------------

#[tauri::command]
async fn spike_ready(state: State<'_, SpikeState>) -> Result<u64, String> {
    let mut inner = state.inner.lock().map_err(|_| "state lock")?;
    if inner.chrome_ready_ms.is_none() {
        let ms = inner.startup.map(|s| s.elapsed().as_millis()).unwrap_or(0);
        inner.chrome_ready_ms = Some(ms);
    }
    Ok(inner.chrome_ready_ms.unwrap_or(0) as u64)
}

#[tauri::command]
async fn spike_stats(state: State<'_, SpikeState>) -> Result<Stats, String> {
    let inner = state.inner.lock().map_err(|_| "state lock")?;
    Ok(Stats {
        startup_ms: inner.chrome_ready_ms.unwrap_or(0) as u64,
        tab_count: inner.tabs.len(),
        active: inner.active,
        creation_ms: inner.creation_ms.iter().map(|v| *v as u64).collect(),
        chrome_h: CHROME_H,
    })
}

#[tauri::command]
async fn spike_list_tabs(state: State<'_, SpikeState>) -> Result<Vec<TabInfo>, String> {
    let inner = state.inner.lock().map_err(|_| "state lock")?;
    Ok(inner.tabs.iter().map(|tab| tab_info(&inner, tab)).collect())
}

#[tauri::command]
async fn spike_new_tab(
    app: AppHandle,
    state: State<'_, SpikeState>,
    url: Option<String>,
) -> Result<TabInfo, String> {
    let started = Instant::now();
    let url = url.unwrap_or_else(|| "https://example.com/".into());

    let (id, label, title) = {
        let mut inner = state.inner.lock().map_err(|_| "state lock")?;
        let id = inner.next_id;
        inner.next_id += 1;
        let label = format!("content-{id}");
        let title = title_for(&url);
        inner.tabs.push(Tab {
            id,
            label: label.clone(),
            url: url.clone(),
            title: title.clone(),
        });
        (id, label, title)
    };

    let window = app.get_window("main").ok_or("fenêtre principale absente")?;
    let (w, h) = logical_size(&window)?;
    let parsed = url
        .parse::<tauri::Url>()
        .map_err(|e| format!("URL invalide : {e}"))?;

    let builder = WebviewBuilder::new(label.clone(), WebviewUrl::External(parsed))
        .initialization_script(
            r#"
            // Marqueur de test : vérifie l'injection et l'accès IPC depuis un site distant.
            window.__plasmaSpike = { injectedAt: Date.now() };
            setTimeout(async () => {
              const bridge = typeof window.__TAURI_INTERNALS__;
              let verdict = "absent";
              if (window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke) {
                try {
                  await window.__TAURI_INTERNALS__.invoke("spike_stats");
                  verdict = "ALLOWED";
                } catch (e) {
                  verdict = "DENIED";
                }
              }
              document.title = "IPC[" + bridge + "|" + verdict + "] " + document.title;
            }, 2000);
            "#,
        );

    let webview = window
        .add_child(
            builder,
            LogicalPosition::new(0.0, CHROME_H),
            LogicalSize::new(w, (h - CHROME_H).max(120.0)),
        )
        .map_err(|e| format!("add_child : {e}"))?;

    // Un onglet neuf reste caché : c'est l'appelant qui l'active.
    webview.hide().map_err(|e| e.to_string())?;

    let elapsed = started.elapsed().as_millis();
    {
        let mut inner = state.inner.lock().map_err(|_| "state lock")?;
        inner.creation_ms.push(elapsed);
    }

    Ok(TabInfo {
        id,
        label,
        url,
        title,
        active: false,
    })
}

#[tauri::command]
async fn spike_activate(
    app: AppHandle,
    state: State<'_, SpikeState>,
    id: u32,
) -> Result<(), String> {
    let labels: Vec<(u32, String)> = {
        let inner = state.inner.lock().map_err(|_| "state lock")?;
        inner.tabs.iter().map(|t| (t.id, t.label.clone())).collect()
    };

    let window = app.get_window("main").ok_or("fenêtre principale absente")?;
    let (w, h) = logical_size(&window)?;

    for (tab_id, label) in labels {
        if let Some(webview) = app.get_webview(&label) {
            if tab_id == id {
                webview
                    .set_bounds(content_bounds(w, h))
                    .map_err(|e| e.to_string())?;
                webview.show().map_err(|e| e.to_string())?;
                webview.set_focus().map_err(|e| e.to_string())?;
            } else {
                webview.hide().map_err(|e| e.to_string())?;
            }
        }
    }

    let mut inner = state.inner.lock().map_err(|_| "state lock")?;
    inner.active = Some(id);
    Ok(())
}

#[tauri::command]
async fn spike_close(app: AppHandle, state: State<'_, SpikeState>, id: u32) -> Result<(), String> {
    let (label, remaining, was_active) = {
        let mut inner = state.inner.lock().map_err(|_| "state lock")?;
        let was_active = inner.active == Some(id);
        let pos = inner.tabs.iter().position(|t| t.id == id);
        let removed = pos.map(|p| inner.tabs.remove(p));
        if was_active {
            inner.active = None;
        }
        let remaining: Vec<(u32, String)> =
            inner.tabs.iter().map(|t| (t.id, t.label.clone())).collect();
        (removed.map(|t| t.label), remaining, was_active)
    };

    if let Some(label) = label {
        if let Some(webview) = app.get_webview(&label) {
            webview.close().map_err(|e| e.to_string())?;
        }
    }

    if was_active {
        if let Some((next_id, next_label)) = remaining.first() {
            if let Some(webview) = app.get_webview(next_label) {
                let window = app.get_window("main").ok_or("fenêtre principale absente")?;
                let (w, h) = logical_size(&window)?;
                webview
                    .set_bounds(content_bounds(w, h))
                    .map_err(|e| e.to_string())?;
                webview.show().map_err(|e| e.to_string())?;
                webview.set_focus().map_err(|e| e.to_string())?;
                let mut inner = state.inner.lock().map_err(|_| "state lock")?;
                inner.active = Some(*next_id);
            }
        }
    }

    Ok(())
}

#[tauri::command]
async fn spike_navigate(
    app: AppHandle,
    state: State<'_, SpikeState>,
    id: u32,
    url: String,
) -> Result<(), String> {
    let label = {
        let mut inner = state.inner.lock().map_err(|_| "state lock")?;
        let label = inner
            .tabs
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.label.clone())
            .ok_or("onglet inconnu")?;
        let parsed = url
            .parse::<tauri::Url>()
            .map_err(|e| format!("URL invalide : {e}"))?;
        if let Some(tab) = inner.tabs.iter_mut().find(|t| t.id == id) {
            tab.url = parsed.to_string();
            tab.title = title_for(parsed.as_str());
        }
        label
    };

    let parsed = url
        .parse::<tauri::Url>()
        .map_err(|e| format!("URL invalide : {e}"))?;
    let webview = app.get_webview(&label).ok_or("webview absente")?;
    webview.navigate(parsed).map_err(|e| e.to_string())?;
    Ok(())
}

/// Reçoit les rectangles calculés par le chrome (source de vérité = Rust).
#[tauri::command]
async fn spike_layout(
    app: AppHandle,
    w: f64,
    h: f64,
    state: State<'_, SpikeState>,
) -> Result<(), String> {
    let chrome_bounds = tauri::Rect {
        position: LogicalPosition::new(0.0, 0.0).into(),
        size: LogicalSize::new(w.max(320.0), h.max(240.0)).into(),
    };
    if let Some(chrome) = app.get_webview("chrome") {
        chrome
            .set_bounds(chrome_bounds)
            .map_err(|e| e.to_string())?;
    }

    let active = {
        let inner = state.inner.lock().map_err(|_| "state lock")?;
        inner.active
    };

    if let Some(active) = active {
        let label = {
            let inner = state.inner.lock().map_err(|_| "state lock")?;
            inner
                .tabs
                .iter()
                .find(|t| t.id == active)
                .map(|t| t.label.clone())
        };
        if let Some(label) = label {
            if let Some(webview) = app.get_webview(&label) {
                webview
                    .set_bounds(content_bounds(w, h))
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

#[tauri::command]
async fn spike_focus_chrome(app: AppHandle) -> Result<(), String> {
    let chrome = app.get_webview("chrome").ok_or("chrome absent")?;
    chrome.show().map_err(|e| e.to_string())?;
    chrome.set_focus().map_err(|e| e.to_string())
}

#[tauri::command]
async fn spike_overlay_show(app: AppHandle, x: f64, y: f64, w: f64, h: f64) -> Result<(), String> {
    let window = app.get_window("main").ok_or("fenêtre principale absente")?;
    let origin = window.inner_position().map_err(|e| e.to_string())?;
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let abs_x = origin.x as f64 / scale + x;
    let abs_y = origin.y as f64 / scale + y;
    let width = if w > 0.0 { w } else { OVERLAY_W };
    let height = if h > 0.0 { h } else { OVERLAY_H };

    if let Some(overlay) = app.get_webview_window("overlay") {
        overlay
            .set_position(LogicalPosition::new(abs_x, abs_y))
            .map_err(|e| e.to_string())?;
        overlay
            .set_size(LogicalSize::new(width, height))
            .map_err(|e| e.to_string())?;
        overlay.show().map_err(|e| e.to_string())?;
        overlay.set_always_on_top(true).map_err(|e| e.to_string())?;
        return Ok(());
    }

    let overlay: WebviewWindow =
        tauri::WebviewWindowBuilder::new(&app, "overlay", WebviewUrl::App("overlay.html".into()))
            .title("Plasma Web — overlay")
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
    Ok(())
}

#[tauri::command]
async fn spike_overlay_hide(app: AppHandle) -> Result<(), String> {
    if let Some(overlay) = app.get_webview_window("overlay") {
        overlay.hide().map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn main() {
    let started = Instant::now();

    tauri::Builder::default()
        .manage(SpikeState::default())
        .invoke_handler(tauri::generate_handler![
            spike_ready,
            spike_stats,
            spike_list_tabs,
            spike_new_tab,
            spike_activate,
            spike_close,
            spike_navigate,
            spike_layout,
            spike_focus_chrome,
            spike_overlay_show,
            spike_overlay_hide,
        ])
        .setup(move |app| {
            let window = tauri::window::WindowBuilder::new(app, "main")
                .title("Plasma Web — spike multi-webviews")
                .inner_size(1280.0, 820.0)
                .min_inner_size(720.0, 480.0)
                .build()?;

            {
                let state = app.state::<SpikeState>();
                let mut inner = state.inner.lock().expect("état initial");
                inner.startup = Some(started);
            }

            let (w, h) = logical_size(&window).unwrap_or((1280.0, 820.0));
            // Nombre initial d'onglets, piloté par l'environnement pour les mesures :
            // PW_SPIKE_TABS=0|1|3|10, PW_SPIKE_URL=https://...
            let tabs_env = std::env::var("PW_SPIKE_TABS").unwrap_or_else(|_| "3".to_string());
            let tabs_n: u32 = tabs_env.parse().unwrap_or(3);
            let url_env = std::env::var("PW_SPIKE_URL")
                .unwrap_or_else(|_| "https://example.com/".to_string());
            let mut prelude = format!(
                "window.__SPIKE_TABS = {}; window.__SPIKE_URL = {:?};",
                tabs_n, url_env
            );
            let churn: u32 = std::env::var("PW_SPIKE_CHURN")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            prelude.push_str(&format!("window.__SPIKE_CHURN = {};", churn));
            window.add_child(
                WebviewBuilder::new("chrome", WebviewUrl::App("index.html".into()))
                    .initialization_script(prelude),
                LogicalPosition::new(0.0, 0.0),
                LogicalSize::new(w, h),
            )?;

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("échec du lancement de Plasma Web Spike");
}
