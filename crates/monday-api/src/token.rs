//! Where the API token comes from. v1 uses your personal token in the system's secret
//! store: the macOS Keychain, Windows Credential Manager, or the Secret Service on Linux
//! (GNOME Keyring, KWallet). OAuth can replace it later behind the same trait
//! (docs/spike-signin-2026-12-10.md).

pub trait TokenSource: Send + Sync + 'static {
    fn token(&self) -> Result<String, String>;
}

pub const KEYCHAIN_SERVICE: &str = "tuesday-monday";
pub const KEYCHAIN_ACCOUNT: &str = "api";

/// The token in the macOS Keychain, read once and then kept in memory.
#[derive(Default)]
pub struct KeychainToken {
    cached: parking_lot::Mutex<Option<String>>,
}

impl KeychainToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn exists() -> bool {
        read_keychain().is_ok()
    }

    /// Save a token (trimmed of whitespace). Replaces any existing one.
    ///
    /// Goes through `/usr/bin/security` (commands on stdin, so the token never appears in
    /// a process list). The item then trusts that tool rather than this binary, so a new
    /// build of Tuesday can read it without a Keychain password prompt.
    pub fn save(token: &str) -> Result<(), String> {
        let token = token.trim();
        let token = checked(token)?;
        write_keychain(token)
    }
}

/// A token as typed, refused when it can't be one.
fn checked(token: &str) -> Result<&str, String> {
    if token.is_empty() {
        return Err("the token is empty".into());
    }
    if token
        .chars()
        .any(|c| c.is_whitespace() || c == '"' || c == '\\')
    {
        return Err("the token has unexpected characters".into());
    }
    Ok(token)
}

#[cfg(target_os = "macos")]
fn write_keychain(token: &str) -> Result<(), String> {
    let command = format!(
        "add-generic-password -U -s {KEYCHAIN_SERVICE} -a {KEYCHAIN_ACCOUNT} -w \"{token}\"\n"
    );
    let out = security(&["-i"], Some(&command))?;
    if !out.status.success() {
        return Err(format!(
            "could not save the token: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn security(args: &[&str], stdin: Option<&str>) -> Result<std::process::Output, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("/usr/bin/security")
        .args(args)
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not run /usr/bin/security: {e}"))?;
    if let (Some(input), Some(mut pipe)) = (stdin, child.stdin.take()) {
        pipe.write_all(input.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    child.wait_with_output().map_err(|e| e.to_string())
}

/// Read through `/usr/bin/security`, which the Keychain item trusts, so rebuilt (unsigned)
/// binaries don't trigger a password prompt each time.
#[cfg(target_os = "macos")]
fn read_keychain() -> Result<String, String> {
    let out = security(
        &[
            "find-generic-password",
            "-s",
            KEYCHAIN_SERVICE,
            "-a",
            KEYCHAIN_ACCOUNT,
            "-w",
        ],
        None,
    )?;
    if !out.status.success() {
        return Err("no monday.com token in the Keychain".into());
    }
    let token = String::from_utf8(out.stdout)
        .map_err(|e| e.to_string())?
        .trim()
        .to_string();
    if token.is_empty() {
        Err("the saved monday.com token is empty".into())
    } else {
        Ok(token)
    }
}

/// Windows Credential Manager, or the Secret Service on Linux.
#[cfg(not(target_os = "macos"))]
fn entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT).map_err(|e| e.to_string())
}

#[cfg(not(target_os = "macos"))]
fn write_keychain(token: &str) -> Result<(), String> {
    entry()?
        .set_password(token)
        .map_err(|e| format!("could not save the token: {e}"))
}

#[cfg(not(target_os = "macos"))]
fn read_keychain() -> Result<String, String> {
    let token = entry()?
        .get_password()
        .map_err(|_| "no monday.com token saved".to_string())?;
    let token = token.trim().to_string();
    if token.is_empty() {
        Err("the saved monday.com token is empty".into())
    } else {
        Ok(token)
    }
}

impl TokenSource for KeychainToken {
    fn token(&self) -> Result<String, String> {
        let mut cached = self.cached.lock();
        if let Some(t) = cached.as_ref() {
            return Ok(t.clone());
        }
        let t = read_keychain()?;
        *cached = Some(t.clone());
        Ok(t)
    }
}

/// A fixed token, for tests.
pub struct StaticToken(pub String);

impl TokenSource for StaticToken {
    fn token(&self) -> Result<String, String> {
        Ok(self.0.clone())
    }
}
