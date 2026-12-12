//! Signs app copies with a certificate kept in Twiins' own keychain, never the user's.
//! A stable certificate lets macOS remember "Always Allow" for a copy after it is remade.
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const KEYCHAIN: &str = "twiins-signing.keychain-db";
const PASSWORD: &str = "keychain-password";
const OPENSSL: &str = "/usr/bin/openssl";
const SECURITY: &str = "/usr/bin/security";

fn run(command: &mut Command) -> Result<Output> {
    let output = command.output().context("could not start a command")?;
    if !output.status.success() {
        bail!("{}", String::from_utf8_lossy(&output.stderr));
    }
    Ok(output)
}

fn security(args: &[&str]) -> Result<String> {
    Ok(String::from_utf8_lossy(&run(Command::new(SECURITY).args(args))?.stdout).into_owned())
}

pub(crate) fn quoted_paths(listing: &str) -> Vec<String> {
    listing.lines().filter_map(|line| line.trim().strip_prefix('"')?.strip_suffix('"').map(str::to_string)).collect()
}

pub(crate) fn first_identity_hash(listing: &str) -> Option<String> {
    listing
        .split_whitespace()
        .find(|word| word.len() == 40 && word.chars().all(|c| c.is_ascii_hexdigit()))
        .map(str::to_string)
}

/// Creates the keychain and certificate once; later calls only unlock it.
fn ready_keychain(folder: &Path) -> Result<(PathBuf, String)> {
    let keychain = folder.join(KEYCHAIN);
    let password_file = folder.join(PASSWORD);
    if !keychain.exists() || !password_file.exists() {
        create_keychain(folder, &keychain, &password_file)?;
    }
    let password = std::fs::read_to_string(&password_file)?.trim().to_string();
    security(&["unlock-keychain", "-p", &password, &keychain.to_string_lossy()])?;
    Ok((keychain, password))
}

fn create_keychain(folder: &Path, keychain: &Path, password_file: &Path) -> Result<()> {
    let _ = std::fs::remove_file(keychain);
    std::fs::create_dir_all(folder)?;
    let password = String::from_utf8_lossy(&run(Command::new(OPENSSL).args(["rand", "-hex", "24"]))?.stdout).trim().to_string();
    let keychain_path = keychain.to_string_lossy();
    security(&["create-keychain", "-p", &password, &keychain_path])?;
    security(&["set-keychain-settings", &keychain_path])?;
    let work = folder.join("new-identity");
    std::fs::create_dir_all(&work)?;
    let (key, cert, bundle) = (work.join("key.pem"), work.join("cert.pem"), work.join("identity.p12"));
    let created = (|| -> Result<()> {
        run(Command::new(OPENSSL)
            .args(["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "3650", "-subj", "/CN=Twiins Local Signing"])
            .args(["-addext", "keyUsage=critical,digitalSignature", "-addext", "extendedKeyUsage=critical,codeSigning"])
            .arg("-keyout").arg(&key).arg("-out").arg(&cert))?;
        run(Command::new(OPENSSL)
            .args(["pkcs12", "-export", "-name", "Twiins Local Signing", "-passout", &format!("pass:{password}")])
            .arg("-inkey").arg(&key).arg("-in").arg(&cert).arg("-out").arg(&bundle))?;
        security(&["import", &bundle.to_string_lossy(), "-k", &keychain_path, "-P", &password, "-T", "/usr/bin/codesign"])?;
        security(&["set-key-partition-list", "-S", "apple-tool:,apple:,codesign:", "-s", "-k", &password, &keychain_path])?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&work);
    created?;
    std::fs::write(password_file, &password)?;
    std::fs::set_permissions(password_file, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    Ok(())
}

/// codesign only finds identities in the search list, so the keychain joins it for the signing and leaves right after.
pub fn sign(app: &Path, folder: &Path) -> Result<()> {
    sign_with(app, None, folder)
}

/// Signs a single executable under `identifier`, so it runs under the copy's name rather than the original's.
pub fn sign_as(executable: &Path, identifier: &str, folder: &Path) -> Result<()> {
    sign_with(executable, Some(identifier), folder)
}

fn sign_with(path: &Path, identifier: Option<&str>, folder: &Path) -> Result<()> {
    let (keychain, _) = ready_keychain(folder)?;
    let keychain_path = keychain.to_string_lossy().into_owned();
    let identity = first_identity_hash(&security(&["find-identity", "-p", "codesigning", &keychain_path])?)
        .context("the Twiins signing certificate is missing")?;
    let original = quoted_paths(&security(&["list-keychains", "-d", "user"])?);
    let mut with_ours: Vec<&str> = original.iter().map(String::as_str).collect();
    with_ours.push(&keychain_path);
    security(&[&["list-keychains", "-d", "user", "-s"][..], &with_ours].concat())?;
    let signed = run(Command::new("/usr/bin/codesign")
        .args(["--force", "--keychain", &keychain_path, "--sign", &identity])
        .args(identifier.map(|id| ["--identifier", id]).into_iter().flatten())
        .arg(path));
    let originals: Vec<&str> = original.iter().map(String::as_str).collect();
    security(&[&["list-keychains", "-d", "user", "-s"][..], &originals].concat())?;
    signed.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_keychain_search_list_one_path_each() {
        let listing = "    \"/Users/a/Library/Keychains/login.keychain-db\"\n    \"/Users/a/Library/Keychains/vpn.keychain-db\"\n";
        assert_eq!(
            quoted_paths(listing),
            vec!["/Users/a/Library/Keychains/login.keychain-db", "/Users/a/Library/Keychains/vpn.keychain-db"]
        );
    }

    #[test]
    fn finds_the_identity_hash_even_when_macos_does_not_trust_it() {
        let listing = "  1) 6CAD0F02707051F73E75E364EDB89309DBDC1430 \"Twiins Local Signing\" (CSSMERR_TP_NOT_TRUSTED)\n     1 identities found";
        assert_eq!(first_identity_hash(listing).as_deref(), Some("6CAD0F02707051F73E75E364EDB89309DBDC1430"));
        assert_eq!(first_identity_hash("     0 valid identities found"), None);
    }
}
