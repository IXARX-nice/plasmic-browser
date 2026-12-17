//! Outil local de signature des manifestes OTA de Plazm Browser.
//!
//! La clé privée Ed25519 ne doit JAMAIS être committée dans le dépôt : elle
//! reste sur la machine du mainteneur (par défaut
//! `%USERPROFILE%\.plazm\update-signing-key.pk8`). Seule la clé publique est
//! embarquée dans l'application (`UPDATE_PUBLIC_KEY_HEX` dans `ota.rs`).
//!
//! Usage :
//!   cargo run --offline --example sign_manifest -- keygen <chemin-cle-privee>
//!   cargo run --offline --example sign_manifest -- sign <chemin-cle-privee> <manifest.json> [--write]
//!   cargo run --offline --example sign_manifest -- verify <cle-publique-hex> <manifest.json>
//!
//! `sign` affiche le manifeste signé sur la sortie standard ; `--write` remplace
//! le fichier sur place. `verify` contrôle la signature avec une clé publique.

#![allow(dead_code)]

#[path = "../src/ota.rs"]
mod ota;

use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn usage() -> ExitCode {
    eprintln!(
        "Usage :\n  sign_manifest keygen <chemin-cle-privee>\n  sign_manifest sign <chemin-cle-privee> <manifest.json> [--write]\n  sign_manifest verify <cle-publique-hex> <manifest.json>"
    );
    ExitCode::from(2)
}

fn keygen(path: &Path) -> Result<(), String> {
    if path.exists() {
        return Err(format!(
            "la clé privée existe déjà : {} (refus d'écraser)",
            path.display()
        ));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("dossier de clé : {e}"))?;
    }
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| "génération de la clé Ed25519 impossible".to_string())?;
    fs::write(path, pkcs8.as_ref()).map_err(|e| format!("écriture de la clé privée : {e}"))?;
    let key_pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
        .map_err(|_| "relecture de la clé Ed25519 impossible".to_string())?;
    println!("Clé privée écrite (hors dépôt) : {}", path.display());
    println!(
        "Clé publique Ed25519 (hex, à mettre dans UPDATE_PUBLIC_KEY_HEX) :\n{}",
        hex(key_pair.public_key().as_ref())
    );
    Ok(())
}

fn sign(key_path: &Path, manifest_path: &Path, write: bool) -> Result<(), String> {
    let pkcs8 = fs::read(key_path).map_err(|e| format!("lecture de la clé privée : {e}"))?;
    let key_pair = Ed25519KeyPair::from_pkcs8(&pkcs8)
        .map_err(|_| "clé privée Ed25519 invalide".to_string())?;
    let body =
        fs::read_to_string(manifest_path).map_err(|e| format!("lecture du manifeste : {e}"))?;
    let mut manifest: ota::Manifest =
        serde_json::from_str(&body).map_err(|e| format!("manifeste invalide : {e}"))?;
    let payload = ota::signing_payload(&manifest);
    let signature = key_pair.sign(payload.as_bytes());
    let signature_hex = hex(signature.as_ref());
    manifest.signature = Some(signature_hex);
    ota::verify_with_key(&manifest, &hex(key_pair.public_key().as_ref()))
        .map_err(|e| format!("auto-vérification échouée : {e}"))?;
    let mut json =
        serde_json::to_string_pretty(&manifest).map_err(|e| format!("sérialisation : {e}"))?;
    json.push('\n');
    if write {
        fs::write(manifest_path, json).map_err(|e| format!("écriture du manifeste : {e}"))?;
        println!("Manifeste signé : {}", manifest_path.display());
    } else {
        print!("{json}");
    }
    Ok(())
}

fn verify(public_key_hex: &str, manifest_path: &Path) -> Result<(), String> {
    let body =
        fs::read_to_string(manifest_path).map_err(|e| format!("lecture du manifeste : {e}"))?;
    let manifest: ota::Manifest =
        serde_json::from_str(&body).map_err(|e| format!("manifeste invalide : {e}"))?;
    ota::verify_with_key(&manifest, public_key_hex)?;
    println!("Signature valide pour la version {}", manifest.version);
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let result = match args.as_slice() {
        [cmd, key] if cmd == "keygen" => keygen(Path::new(key)),
        [cmd, key, manifest] if cmd == "sign" => sign(Path::new(key), Path::new(manifest), false),
        [cmd, key, manifest, flag] if cmd == "sign" && flag == "--write" => {
            sign(Path::new(key), Path::new(manifest), true)
        }
        [cmd, public_key, manifest] if cmd == "verify" => verify(public_key, Path::new(manifest)),
        _ => return usage(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("Erreur : {message}");
            ExitCode::FAILURE
        }
    }
}
