//! Mises à jour OTA (over-the-air).
//!
//! Fonctionnement :
//! 1. `fetch_manifest` lit un manifeste JSON publié sur le dépôt ;
//! 2. `is_newer` compare les versions ;
//! 3. `download` récupère l'installeur et vérifie son SHA-256 ;
//! 4. `install` lance l'installeur NSIS en silencieux puis l'application quitte.
//!
//! Limite assumée de cette première version : l'authenticité repose sur le
//! SHA-256 du manifeste servi en HTTPS. La signature Authenticode et les
//! signatures Tauri arriveront avec la CI de release (voir ADR-013).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Manifeste public. Il est régénéré par la CI à chaque release.
pub const MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/IXARX-nice/plasmic-browser/main/updates/latest.json";

const MAX_DOWNLOAD: u64 = 200 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAsset {
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pub_date: String,
    #[serde(default)]
    pub windows: Option<UpdateAsset>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub available: bool,
    pub current: String,
    pub latest: String,
    pub notes: String,
    pub asset: Option<UpdateAsset>,
}

pub fn fetch_manifest() -> Result<Manifest, String> {
    let response = ureq::get(MANIFEST_URL)
        .timeout(Duration::from_secs(12))
        .call()
        .map_err(|e| format!("manifeste inaccessible : {e}"))?;
    let body = response
        .into_string()
        .map_err(|e| format!("lecture du manifeste : {e}"))?;
    serde_json::from_str(&body).map_err(|e| format!("manifeste invalide : {e}"))
}

/// Vrai si `latest` est strictement plus récente que `current`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let parse = |value: &str| -> Vec<u64> {
        value
            .trim_start_matches('v')
            .split(['.', '-', '+'])
            .map(|part| part.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let a = parse(latest);
    let b = parse(current);
    for index in 0..a.len().max(b.len()) {
        let left = a.get(index).copied().unwrap_or(0);
        let right = b.get(index).copied().unwrap_or(0);
        if left != right {
            return left > right;
        }
    }
    false
}

pub fn download(asset: &UpdateAsset, dir: &Path, version: &str) -> Result<PathBuf, String> {
    if !asset.url.starts_with("https://") {
        return Err("téléchargement refusé : HTTPS requis".to_string());
    }
    if asset.sha256.trim().len() != 64 {
        return Err("empreinte SHA-256 absente ou invalide".to_string());
    }

    let response = ureq::get(&asset.url)
        .timeout(Duration::from_secs(600))
        .call()
        .map_err(|e| format!("téléchargement : {e}"))?;
    let mut buffer = Vec::new();
    response
        .into_reader()
        .take(MAX_DOWNLOAD)
        .read_to_end(&mut buffer)
        .map_err(|e| format!("réception : {e}"))?;

    if buffer.len() as u64 > MAX_DOWNLOAD {
        return Err("installeur trop volumineux".to_string());
    }

    let digest = hex(&Sha256::digest(&buffer));
    if !digest.eq_ignore_ascii_case(asset.sha256.trim()) {
        return Err(format!(
            "empreinte invalide (attendu {}, obtenu {digest})",
            asset.sha256
        ));
    }

    fs::create_dir_all(dir).map_err(|e| format!("dossier de mise à jour : {e}"))?;
    let safe_version: String = version
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let path = dir.join(format!("PlazmBrowser-{safe_version}-setup.exe"));
    fs::write(&path, &buffer).map_err(|e| format!("écriture de l'installeur : {e}"))?;
    Ok(path)
}

pub fn install(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err("installeur introuvable".to_string());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new(path)
            .arg("/S")
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("lancement de l'installeur : {e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("mise à jour automatique disponible sur Windows uniquement".to_string())
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_versions() {
        assert!(is_newer("0.2.0", "0.1.9"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.1.1"));
        assert!(is_newer("v1.2.3", "1.2.2"));
        assert!(is_newer("1.10.0", "1.9.0"));
    }

    #[test]
    fn rejects_non_https_assets() {
        let asset = UpdateAsset {
            url: "http://example.com/a.exe".into(),
            sha256: "0".repeat(64),
            size: 0,
        };
        assert!(download(&asset, Path::new("."), "1.0.0").is_err());
    }
}
