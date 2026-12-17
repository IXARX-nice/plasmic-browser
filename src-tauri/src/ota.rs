//! Mises à jour OTA (over-the-air).
//!
//! Fonctionnement :
//! 1. `fetch_manifest` lit un manifeste JSON publié sur le dépôt et vérifie sa
//!    signature Ed25519 avec la clé publique embarquée ;
//! 2. `is_newer` compare les versions ;
//! 3. `download` récupère l'installeur et vérifie son SHA-256 ;
//! 4. `install` lance l'installeur NSIS en silencieux puis l'application quitte.
//!
//! Seul le détenteur de la clé privée Ed25519 (gardée hors du dépôt) peut
//! produire un manifeste accepté : un manifeste non signé, modifié ou signé
//! avec une autre clé est refusé avant toute comparaison de version. Le dépôt
//! peut donc rester public. La signature Authenticode de l'installeur et la
//! signature de code arriveront en Phase 4 (voir ADR-013).

use ring::signature::{self, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Manifeste public. Il est régénéré et signé à chaque release.
pub const MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/IXARX-nice/plasmic-browser/main/updates/latest.json";

/// Clé publique Ed25519 (32 octets en hexadécimal) qui authentifie les
/// manifestes de mise à jour. La clé privée correspondante n'est jamais dans le
/// dépôt : elle reste sur la machine du mainteneur
/// (`%USERPROFILE%\.plazm\update-signing-key.pk8`).
pub const UPDATE_PUBLIC_KEY_HEX: &str =
    "ec0e89effa36f8bf3efce7f870d514567babecad3e62eadb9064ce451be384cb";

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
    /// Signature Ed25519 hexadécimale (128 caractères) de `signing_payload`.
    #[serde(default)]
    pub signature: Option<String>,
}

/// Charge utile canonique couverte par la signature : version, date, notes et
/// fenêtre Windows (URL, SHA-256, taille). Toute modification d'un de ces
/// champs invalide la signature.
pub fn signing_payload(manifest: &Manifest) -> String {
    let empty = UpdateAsset {
        url: String::new(),
        sha256: String::new(),
        size: 0,
    };
    let asset = manifest.windows.as_ref().unwrap_or(&empty);
    format!(
        "plazm-update-v1\n{}\n{}\n{}\n{}\n{}\n{}",
        manifest.version, manifest.pub_date, manifest.notes, asset.url, asset.sha256, asset.size
    )
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let clean = text.trim();
    if !clean.len().is_multiple_of(2) || !clean.is_ascii() {
        return None;
    }
    (0..clean.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&clean[index..index + 2], 16).ok())
        .collect()
}

/// Vérifie la signature du manifeste avec la clé publique donnée (hex).
pub fn verify_with_key(manifest: &Manifest, public_key_hex: &str) -> Result<(), String> {
    let signature_hex = manifest
        .signature
        .as_deref()
        .ok_or_else(|| "manifeste de mise à jour non signé".to_string())?;
    let public_key = from_hex(public_key_hex)
        .ok_or_else(|| "clé publique de mise à jour invalide".to_string())?;
    let signature =
        from_hex(signature_hex).ok_or_else(|| "signature de mise à jour invalide".to_string())?;
    if public_key.len() != 32 || signature.len() != 64 {
        return Err("signature de mise à jour invalide".to_string());
    }
    UnparsedPublicKey::new(&signature::ED25519, &public_key)
        .verify(signing_payload(manifest).as_bytes(), &signature)
        .map_err(|_| "signature de mise à jour invalide".to_string())
}

/// Vérifie la signature du manifeste avec la clé publique embarquée dans l'app.
pub fn verify_manifest(manifest: &Manifest) -> Result<(), String> {
    verify_with_key(manifest, UPDATE_PUBLIC_KEY_HEX)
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
    let manifest: Manifest =
        serde_json::from_str(&body).map_err(|e| format!("manifeste invalide : {e}"))?;
    verify_manifest(&manifest)?;
    Ok(manifest)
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
    use ring::signature::KeyPair;

    fn sample_manifest() -> Manifest {
        Manifest {
            version: "0.2.0".into(),
            notes: "Nouveautés".into(),
            pub_date: "2026-12-18".into(),
            windows: Some(UpdateAsset {
                url: "https://example.com/PlazmBrowser-0.2.0-setup.exe".into(),
                sha256: "a".repeat(64),
                size: 1234,
            }),
            signature: None,
        }
    }

    /// Signe le manifeste avec une clé de test et renvoie la clé publique (hex).
    fn sign_for_test(manifest: &mut Manifest) -> String {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let key_pair = signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let sig = key_pair.sign(signing_payload(manifest).as_bytes());
        manifest.signature = Some(hex(sig.as_ref()));
        hex(key_pair.public_key().as_ref())
    }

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

    #[test]
    fn accepts_signed_manifest() {
        let mut manifest = sample_manifest();
        let public_key = sign_for_test(&mut manifest);
        assert!(verify_with_key(&manifest, &public_key).is_ok());

        let mut empty = Manifest {
            version: "0.1.0".into(),
            notes: String::new(),
            pub_date: String::new(),
            windows: None,
            signature: None,
        };
        let public_key = sign_for_test(&mut empty);
        assert!(verify_with_key(&empty, &public_key).is_ok());
    }

    #[test]
    fn rejects_unsigned_manifest() {
        let manifest = sample_manifest();
        assert!(verify_with_key(&manifest, &"0".repeat(64)).is_err());
        assert!(verify_manifest(&manifest).is_err());
    }

    #[test]
    fn rejects_tampered_manifest() {
        let mut manifest = sample_manifest();
        let public_key = sign_for_test(&mut manifest);

        let mut tampered = manifest.clone();
        tampered.version = "9.9.9".into();
        assert!(verify_with_key(&tampered, &public_key).is_err());

        let mut tampered = manifest.clone();
        tampered.notes.push_str(" (modifié)");
        assert!(verify_with_key(&tampered, &public_key).is_err());

        let mut tampered = manifest.clone();
        tampered.pub_date = "2027-01-01".into();
        assert!(verify_with_key(&tampered, &public_key).is_err());

        let mut tampered = manifest.clone();
        if let Some(asset) = tampered.windows.as_mut() {
            asset.url = "https://example.com/evil.exe".into();
        }
        assert!(verify_with_key(&tampered, &public_key).is_err());

        let mut tampered = manifest.clone();
        if let Some(asset) = tampered.windows.as_mut() {
            asset.sha256 = "b".repeat(64);
        }
        assert!(verify_with_key(&tampered, &public_key).is_err());

        let mut tampered = manifest.clone();
        if let Some(asset) = tampered.windows.as_mut() {
            asset.size += 1;
        }
        assert!(verify_with_key(&tampered, &public_key).is_err());

        let mut tampered = manifest.clone();
        tampered.windows = None;
        assert!(verify_with_key(&tampered, &public_key).is_err());
    }

    #[test]
    fn rejects_signature_from_another_key_and_malformed_signatures() {
        let mut manifest = sample_manifest();
        let _ = sign_for_test(&mut manifest);

        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let other = signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let other_public = hex(other.public_key().as_ref());
        assert!(verify_with_key(&manifest, &other_public).is_err());

        let public_key = sign_for_test(&mut manifest);
        let mut bad = manifest.clone();
        bad.signature = Some("zz".into());
        assert!(verify_with_key(&bad, &public_key).is_err());
        let mut bad = manifest.clone();
        bad.signature = Some("00".repeat(63));
        assert!(verify_with_key(&bad, &public_key).is_err());
        let mut bad = manifest.clone();
        bad.signature = Some("00".repeat(64));
        assert!(verify_with_key(&bad, &public_key).is_err());
    }

    #[test]
    fn embedded_public_key_is_valid() {
        let key = from_hex(UPDATE_PUBLIC_KEY_HEX).expect("clé publique hexadécimale");
        assert_eq!(key.len(), 32, "clé publique Ed25519 de 32 octets attendue");
    }
}
