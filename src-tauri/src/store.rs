//! Persistance locale : réglages, historique, favoris.
//!
//! Format JSON (fichiers séparés) tant que la Phase 2 n'apporte pas SQLite.
//! Écriture atomique : fichier temporaire puis renommage.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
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
    /// `both` (icône + titre), `icon` (icône seule) ou `title` (titre seul).
    pub tab_display_mode: String,
    /// `adjacent` (style Safari, défaut) ou `end`.
    pub link_open_position: String,
    pub download_auto_accept: bool,
    /// `ask` (défaut) ou `accept`.
    pub download_default_action: String,
    pub live_suggestions: bool,
    /// `builtin` (page à widgets) ou `url`.
    pub new_tab_mode: String,
    pub new_tab_url: String,
    pub safari_visual_refresh: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".to_string(),
            language: "fr".to_string(),
            onboarding_done: false,
            search_engine: "duckduckgo".to_string(),
            auto_update: true,
            tab_display_mode: "both".to_string(),
            link_open_position: "adjacent".to_string(),
            download_auto_accept: false,
            download_default_action: "ask".to_string(),
            live_suggestions: true,
            new_tab_mode: "builtin".to_string(),
            new_tab_url: String::new(),
            safari_visual_refresh: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRule {
    pub origin: String,
    pub kind: String,
    /// `allow` ou `deny`.
    pub decision: String,
    pub updated_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRule {
    /// Domaine (`example.com`, `*.example.com`) ou extension (`.zip`).
    pub pattern: String,
    /// `accept` ou `deny`.
    pub action: String,
    pub created_at: u64,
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
    pub permissions: Vec<PermissionRule>,
    pub download_rules: Vec<DownloadRule>,
    pub favicons: HashMap<String, String>,
    /// Disposition libre des widgets du nouvel onglet (JSON, opaque côté Rust).
    pub newtab: serde_json::Value,
}

impl Store {
    pub fn load(dir: PathBuf) -> Self {
        let settings = read_json(&dir.join("settings.json")).unwrap_or_default();
        let history = read_json(&dir.join("history.json")).unwrap_or_default();
        let bookmarks = read_json(&dir.join("bookmarks.json")).unwrap_or_default();
        let permissions = read_json(&dir.join("permissions.json")).unwrap_or_default();
        let download_rules = read_json(&dir.join("download_rules.json")).unwrap_or_default();
        let favicons = read_json(&dir.join("favicons.json")).unwrap_or_default();
        let newtab = read_json(&dir.join("newtab.json")).unwrap_or(serde_json::json!({}));
        Self {
            dir,
            settings,
            history,
            bookmarks,
            permissions,
            download_rules,
            favicons,
            newtab,
        }
    }

    pub fn save_permissions(&self) {
        write_json(&self.dir.join("permissions.json"), &self.permissions);
    }

    pub fn save_download_rules(&self) {
        write_json(&self.dir.join("download_rules.json"), &self.download_rules);
    }

    pub fn save_favicons(&self) {
        write_json(&self.dir.join("favicons.json"), &self.favicons);
    }

    pub fn save_newtab(&self) {
        write_json(&self.dir.join("newtab.json"), &self.newtab);
    }

    /// Décision mémorisée pour une origine et un type de permission.
    pub fn permission_decision(&self, origin: &str, kind: &str) -> Option<&str> {
        self.permissions
            .iter()
            .find(|p| p.origin == origin && p.kind == kind)
            .map(|p| p.decision.as_str())
    }

    pub fn set_permission(&mut self, origin: &str, kind: &str, decision: &str) {
        let origin = origin.trim().to_lowercase();
        let kind = kind.trim().to_lowercase();
        if origin.is_empty() || kind.is_empty() || !matches!(decision, "allow" | "deny") {
            return;
        }
        if let Some(rule) = self
            .permissions
            .iter_mut()
            .find(|p| p.origin == origin && p.kind == kind)
        {
            rule.decision = decision.to_string();
            rule.updated_at = now_ms();
        } else {
            self.permissions.push(PermissionRule {
                origin,
                kind,
                decision: decision.to_string(),
                updated_at: now_ms(),
            });
        }
        self.save_permissions();
    }

    pub fn clear_permissions(&mut self, origin: Option<&str>) {
        match origin {
            Some(o) => {
                let o = o.trim().to_lowercase();
                self.permissions.retain(|p| p.origin != o);
            }
            None => self.permissions.clear(),
        }
        self.save_permissions();
    }

    pub fn add_download_rule(&mut self, pattern: &str, action: &str) -> bool {
        let pattern = pattern.trim().to_lowercase();
        if pattern.is_empty() || !matches!(action, "accept" | "deny") {
            return false;
        }
        if let Some(rule) = self
            .download_rules
            .iter_mut()
            .find(|r| r.pattern == pattern)
        {
            rule.action = action.to_string();
            rule.created_at = now_ms();
        } else {
            self.download_rules.push(DownloadRule {
                pattern,
                action: action.to_string(),
                created_at: now_ms(),
            });
        }
        self.save_download_rules();
        true
    }

    pub fn remove_download_rule(&mut self, pattern: &str) {
        let pattern = pattern.trim().to_lowercase();
        self.download_rules.retain(|r| r.pattern != pattern);
        self.save_download_rules();
    }

    /// Vrai si un domaine ou un nom de fichier correspond à un motif de règle.
    /// Un motif commençant par `.` cible une extension, sinon un domaine
    /// (`*.example.com` et `example.com` couvrent les deux).
    pub fn rule_matches(pattern: &str, domain: &str, filename: &str) -> bool {
        let pattern = pattern.trim().to_lowercase();
        let domain = domain.trim().to_lowercase();
        let filename = filename.trim().to_lowercase();
        if pattern.is_empty() {
            return false;
        }
        if let Some(ext) = pattern.strip_prefix('.') {
            return filename.ends_with(&format!(".{ext}"));
        }
        let bare = pattern.strip_prefix("*.").unwrap_or(&pattern);
        domain == bare || domain.ends_with(&format!(".{bare}"))
    }

    /// Faut-il accepter automatiquement un téléchargement (réglage global ou règle) ?
    /// Une règle `deny` l'emporte toujours.
    pub fn download_auto_decision(&self, domain: &str, filename: &str) -> bool {
        for rule in &self.download_rules {
            if Self::rule_matches(&rule.pattern, domain, filename) {
                return rule.action == "accept";
            }
        }
        self.settings.download_auto_accept || self.settings.download_default_action == "accept"
    }

    pub fn cached_favicon(&self, host: &str) -> Option<String> {
        self.favicons.get(host).cloned()
    }

    pub fn cache_favicon(&mut self, host: &str, data_url: &str) {
        if host.is_empty() || !data_url.starts_with("data:image/") || data_url.len() > 200_000 {
            return;
        }
        if !self.favicons.contains_key(host)
            && self.favicons.len() >= 200
            && let Some(first) = self.favicons.keys().next().cloned()
        {
            self.favicons.remove(&first);
        }
        self.favicons
            .insert(host.to_lowercase(), data_url.to_string());
        self.save_favicons();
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

    #[test]
    fn old_settings_file_gets_v05_defaults() {
        let dir = temp_dir("compat");
        fs::write(
            dir.join("settings.json"),
            r#"{"theme":"dark","language":"en","onboardingDone":true,"searchEngine":"bing","autoUpdate":false}"#,
        )
        .expect("settings");
        let store = Store::load(dir.clone());
        assert_eq!(store.settings.tab_display_mode, "both");
        assert_eq!(store.settings.link_open_position, "adjacent");
        assert!(!store.settings.download_auto_accept);
        assert_eq!(store.settings.download_default_action, "ask");
        assert!(store.settings.live_suggestions);
        assert_eq!(store.settings.new_tab_mode, "builtin");
        assert!(store.settings.safari_visual_refresh);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn permissions_are_per_origin_and_persisted() {
        let dir = temp_dir("perms");
        let mut store = Store::load(dir.clone());
        assert!(
            store
                .permission_decision("https://example.org", "camera")
                .is_none()
        );

        store.set_permission("HTTPS://Example.org", "Camera", "allow");
        assert_eq!(
            store.permission_decision("https://example.org", "camera"),
            Some("allow")
        );
        store.set_permission("https://example.org", "camera", "deny");
        assert_eq!(store.permissions.len(), 1);
        assert_eq!(
            store.permission_decision("https://example.org", "camera"),
            Some("deny")
        );
        // Décision invalide ignorée.
        store.set_permission("https://example.org", "camera", "maybe");
        assert_eq!(
            store.permission_decision("https://example.org", "camera"),
            Some("deny")
        );

        let reloaded = Store::load(dir.clone());
        assert_eq!(reloaded.permissions.len(), 1);
        let mut store = reloaded;
        store.clear_permissions(Some("https://example.org"));
        assert!(store.permissions.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn download_rules_match_domains_and_extensions() {
        assert!(Store::rule_matches("example.com", "example.com", "a.zip"));
        assert!(Store::rule_matches("*.example.com", "cdn.example.com", "a"));
        assert!(!Store::rule_matches("example.com", "notexample.com", "a"));
        assert!(Store::rule_matches(".zip", "any.org", "archive.ZIP"));
        assert!(!Store::rule_matches(".zip", "any.org", "archive.zip.exe"));
        assert!(!Store::rule_matches("", "example.com", "a.zip"));
    }

    #[test]
    fn download_auto_decision_honours_rules_over_global() {
        let dir = temp_dir("dlrules");
        let mut store = Store::load(dir.clone());
        // Défaut : demande explicite.
        assert!(!store.download_auto_decision("example.org", "a.pdf"));

        store.add_download_rule(".zip", "accept");
        assert!(store.download_auto_decision("example.org", "a.zip"));
        assert!(!store.download_auto_decision("example.org", "a.pdf"));

        // Une règle deny l'emporte sur le réglage global.
        store.settings.download_auto_accept = true;
        assert!(store.download_auto_decision("example.org", "a.pdf"));
        store.add_download_rule("bad.example", "deny");
        assert!(!store.download_auto_decision("bad.example", "a.pdf"));

        assert!(!store.add_download_rule("  ", "accept"));
        store.settings.download_auto_accept = false;
        store.remove_download_rule(".zip");
        assert!(!store.download_auto_decision("example.org", "a.zip"));

        let reloaded = Store::load(dir.clone());
        assert_eq!(reloaded.download_rules.len(), 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn favicon_cache_rejects_non_images_and_persists() {
        let dir = temp_dir("favicons");
        let mut store = Store::load(dir.clone());
        store.cache_favicon("example.org", "javascript:alert(1)");
        assert!(store.cached_favicon("example.org").is_none());
        let data = "data:image/png;base64,AAAA";
        store.cache_favicon("Example.org", data);
        assert_eq!(store.cached_favicon("example.org"), Some(data.to_string()));
        let reloaded = Store::load(dir.clone());
        assert_eq!(
            reloaded.cached_favicon("example.org"),
            Some(data.to_string())
        );
        let _ = fs::remove_dir_all(dir);
    }
}
