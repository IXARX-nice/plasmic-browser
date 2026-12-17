//! Persistance locale : réglages, historique, favoris.
//!
//! Format JSON (fichiers séparés) tant que la Phase 2 n'apporte pas SQLite.
//! Écriture atomique : fichier temporaire puis renommage.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: String,
    pub language: String,
    pub onboarding_done: bool,
    pub search_engine: String,
    pub auto_update: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".to_string(),
            language: "fr".to_string(),
            onboarding_done: false,
            search_engine: "duckduckgo".to_string(),
            auto_update: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub visited_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    pub added_at: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub url: String,
    pub title: String,
    /// `bookmark` ou `history`.
    pub kind: String,
}

pub struct Store {
    dir: PathBuf,
    pub settings: Settings,
    pub history: Vec<HistoryEntry>,
    pub bookmarks: Vec<Bookmark>,
}

impl Store {
    pub fn load(dir: PathBuf) -> Self {
        let settings = read_json(&dir.join("settings.json")).unwrap_or_default();
        let history = read_json(&dir.join("history.json")).unwrap_or_default();
        let bookmarks = read_json(&dir.join("bookmarks.json")).unwrap_or_default();
        Self {
            dir,
            settings,
            history,
            bookmarks,
        }
    }

    pub fn save_settings(&self) {
        write_json(&self.dir.join("settings.json"), &self.settings);
    }

    pub fn save_history(&self) {
        write_json(&self.dir.join("history.json"), &self.history);
    }

    pub fn save_bookmarks(&self) {
        write_json(&self.dir.join("bookmarks.json"), &self.bookmarks);
    }

    /// Enregistre une visite. Déduplique si la même URL revient dans la minute.
    pub fn record(&mut self, url: &str, title: &str) {
        if url.starts_with("about:") || url.starts_with("tauri:") {
            return;
        }
        let now = now_ms();
        let title = if title.trim().is_empty() { url } else { title };
        if let Some(last) = self.history.last_mut()
            && last.url == url
            && now.saturating_sub(last.visited_at) < 60_000
        {
            last.visited_at = now;
            last.title = title.to_string();
            self.save_history();
            return;
        }
        self.history.push(HistoryEntry {
            url: url.to_string(),
            title: title.to_string(),
            visited_at: now,
        });
        if self.history.len() > 2000 {
            let excess = self.history.len() - 2000;
            self.history.drain(0..excess);
        }
        self.save_history();
    }

    pub fn toggle_bookmark(&mut self, url: &str, title: &str) -> bool {
        if let Some(pos) = self.bookmarks.iter().position(|b| b.url == url) {
            self.bookmarks.remove(pos);
            self.save_bookmarks();
            return false;
        }
        self.bookmarks.insert(
            0,
            Bookmark {
                url: url.to_string(),
                title: if title.trim().is_empty() {
                    url.to_string()
                } else {
                    title.to_string()
                },
                added_at: now_ms(),
            },
        );
        self.save_bookmarks();
        true
    }

    /// Suggestions pour la barre d'adresse : favoris d'abord, puis historique.
    pub fn suggest(&self, query: &str, limit: usize) -> Vec<Suggestion> {
        let q = query.trim().to_lowercase();
        let mut out: Vec<Suggestion> = Vec::new();
        let mut seen: Vec<&str> = Vec::new();

        let matches = |hay_title: &str, hay_url: &str| -> bool {
            if q.is_empty() {
                return true;
            }
            hay_title.to_lowercase().contains(&q) || hay_url.to_lowercase().contains(&q)
        };

        for b in &self.bookmarks {
            if out.len() >= limit {
                break;
            }
            if matches(&b.title, &b.url) {
                seen.push(&b.url);
                out.push(Suggestion {
                    url: b.url.clone(),
                    title: b.title.clone(),
                    kind: "bookmark".to_string(),
                });
            }
        }

        for h in self.history.iter().rev() {
            if out.len() >= limit {
                break;
            }
            if seen.contains(&h.url.as_str()) {
                continue;
            }
            if matches(&h.title, &h.url) {
                seen.push(&h.url);
                out.push(Suggestion {
                    url: h.url.clone(),
                    title: h.title.clone(),
                    kind: "history".to_string(),
                });
            }
        }

        out
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_json<T: Serialize>(path: &Path, value: &T) {
    let Some(parent) = path.parent() else { return };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let Ok(raw) = serde_json::to_string_pretty(value) else {
        return;
    };
    let tmp = path.with_extension("tmp");
    if fs::write(&tmp, raw).is_err() {
        return;
    }
    let _ = fs::remove_file(path);
    let _ = fs::rename(&tmp, path);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "plazm-store-{tag}-{}-{}",
            std::process::id(),
            now_ms()
        ));
        fs::create_dir_all(&dir).expect("dossier de test");
        dir
    }

    #[test]
    fn settings_roundtrip_and_defaults() {
        let dir = temp_dir("settings");
        let mut store = Store::load(dir.clone());
        assert!(!store.settings.onboarding_done);
        assert_eq!(store.settings.language, "fr");
        assert_eq!(store.settings.search_engine, "duckduckgo");

        store.settings.onboarding_done = true;
        store.settings.language = "fr".to_string();
        store.save_settings();

        let reloaded = Store::load(dir.clone());
        assert!(reloaded.settings.onboarding_done);
        assert_eq!(reloaded.settings.language, "fr");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn record_dedupes_same_url_within_a_minute() {
        let dir = temp_dir("history");
        let mut store = Store::load(dir.clone());
        store.record("https://example.org/", "Example");
        store.record("https://example.org/", "Example 2");
        assert_eq!(store.history.len(), 1);
        assert_eq!(store.history[0].title, "Example 2");

        store.record("about:blank", "interne");
        store.record("tauri://localhost/index.html", "chrome");
        assert_eq!(store.history.len(), 1, "les pages internes sont ignorées");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn bookmark_toggle_adds_then_removes() {
        let dir = temp_dir("bookmarks");
        let mut store = Store::load(dir.clone());
        assert!(store.toggle_bookmark("https://example.org/", "Example"));
        assert_eq!(store.bookmarks.len(), 1);
        assert!(!store.toggle_bookmark("https://example.org/", "Example"));
        assert!(store.bookmarks.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn suggest_prefers_bookmarks_and_dedupes() {
        let dir = temp_dir("suggest");
        let mut store = Store::load(dir.clone());
        store.record("https://rust-lang.org/", "Rust");
        store.toggle_bookmark("https://rust-lang.org/", "Rust lang");

        let out = store.suggest("rust", 8);
        assert_eq!(out.len(), 1, "pas de doublon favori/historique");
        assert_eq!(out[0].kind, "bookmark");
        assert_eq!(out[0].title, "Rust lang");

        let empty = store.suggest("", 8);
        assert_eq!(empty.len(), 1);
        let _ = fs::remove_dir_all(dir);
    }
}
