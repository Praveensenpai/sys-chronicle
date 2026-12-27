//! Non-blocking 24-hour background release check via GitHub Releases.

use std::env;
use std::fs;
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

const REPO_SLUG: &str = "Praveensenpai/sys-chronicle";
const BIN_NAME: &str = "sys-chronicle";
const NO_CHECK_ENV: &str = "SYS_CHRONICLE_NO_UPDATE_CHECK";
const STATE_FILE_NAME: &str = ".update_state.json";
const UPDATE_CHECK_INTERVAL_SECS: u64 = 86_400;
const API_TIMEOUT_SECS: &str = "8";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct UpdateState {
    last_checked_at: u64,
    ignored_forever: bool,
}

fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let core = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

fn extract_json_string(raw: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let start = raw.find(&needle)? + needle.len();
    let after_colon = raw.get(start..)?.trim_start().strip_prefix(':')?;
    let mut chars = after_colon.trim_start().strip_prefix('"')?.chars();
    let mut out = String::new();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return Some(out),
            '\\' => out.push(chars.next()?),
            other => out.push(other),
        }
    }
    None
}

fn extract_json_u64(raw: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{key}\"");
    let start = raw.find(&needle)? + needle.len();
    let after_colon = raw
        .get(start..)?
        .trim_start()
        .strip_prefix(':')?
        .trim_start();
    let digits: String = after_colon
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<u64>().ok()
}

fn extract_json_bool(raw: &str, key: &str) -> Option<bool> {
    let needle = format!("\"{key}\"");
    let start = raw.find(&needle)? + needle.len();
    let after_colon = raw
        .get(start..)?
        .trim_start()
        .strip_prefix(':')?
        .trim_start();
    if after_colon.starts_with("true") {
        Some(true)
    } else if after_colon.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn update_state_path() -> PathBuf {
    let base = env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(BIN_NAME).join(STATE_FILE_NAME)
}

fn load_update_state(path: &Path) -> UpdateState {
    let Ok(raw) = fs::read_to_string(path) else {
        return UpdateState::default();
    };
    UpdateState {
        last_checked_at: extract_json_u64(&raw, "last_checked_at").unwrap_or(0),
        ignored_forever: extract_json_bool(&raw, "ignored_forever").unwrap_or(false),
    }
}

fn save_update_state(path: &Path, state: &UpdateState) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create config dir failed: {e}"))?;
    }
    let body = format!(
        "{{\n  \"last_checked_at\": {},\n  \"ignored_forever\": {}\n}}\n",
        state.last_checked_at, state.ignored_forever
    );
    fs::write(path, body).map_err(|e| format!("write update state failed: {e}"))
}

fn should_check_for_update(state: &UpdateState, now: u64) -> bool {
    !state.ignored_forever
        && now.saturating_sub(state.last_checked_at) >= UPDATE_CHECK_INTERVAL_SECS
}

fn fetch_latest_version() -> Option<String> {
    let url = format!("https://api.github.com/repos/{REPO_SLUG}/releases/latest");
    let ua = format!("{BIN_NAME}/{}", current_version());
    let output = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            API_TIMEOUT_SECS,
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "X-GitHub-Api-Version: 2022-11-28",
            "-A",
            &ua,
            &url,
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let body = String::from_utf8(output.stdout).ok()?;
    let tag = extract_json_string(&body, "tag_name")?;
    let version = tag.trim().trim_start_matches(['v', 'V']).to_string();
    if version.is_empty() {
        None
    } else {
        Some(version)
    }
}

fn check_update_if_due() -> Option<String> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let state_path = update_state_path();
    let mut state = load_update_state(&state_path);
    if !should_check_for_update(&state, now) {
        return None;
    }
    state.last_checked_at = now;
    let _ = save_update_state(&state_path, &state);
    let latest = fetch_latest_version()?;
    if is_newer_version(current_version(), &latest) {
        Some(latest)
    } else {
        None
    }
}

pub fn spawn_background_check() -> Option<Receiver<String>> {
    if env::var_os(NO_CHECK_ENV).is_some() || !io::stderr().is_terminal() {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        if let Some(version) = check_update_if_due() {
            let _ = tx.send(version);
        }
    });
    Some(rx)
}

pub fn report_if_ready(rx: Option<Receiver<String>>) {
    let Some(receiver) = rx else {
        return;
    };
    if let Ok(version) = receiver.try_recv() {
        eprintln!(
            "Update available for {BIN_NAME}: v{} -> v{version}. Run `{BIN_NAME} update` to install.",
            current_version()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_prefixes() {
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
        assert!(!is_newer_version("0.1.0", "invalid"));
    }

    #[test]
    fn state_interval_and_ignore_flag() {
        let state = UpdateState {
            last_checked_at: 1000,
            ignored_forever: false,
        };
        assert!(!should_check_for_update(&state, 1000 + 86_399));
        assert!(should_check_for_update(&state, 1000 + 86_400));
        let ignored = UpdateState {
            last_checked_at: 0,
            ignored_forever: true,
        };
        assert!(!should_check_for_update(&ignored, 1_000_000));
    }

    #[test]
    fn parses_json_primitives() {
        let sample = r#"{"tag_name": "v1.2.3", "last_checked_at": 42, "ignored_forever": false}"#;
        assert_eq!(
            extract_json_string(sample, "tag_name").as_deref(),
            Some("v1.2.3")
        );
        assert_eq!(extract_json_u64(sample, "last_checked_at"), Some(42));
        assert_eq!(extract_json_bool(sample, "ignored_forever"), Some(false));
    }
}
