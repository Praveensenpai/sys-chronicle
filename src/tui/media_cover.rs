use ratatui::{
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod halfblock;
use halfblock::decode_halfblocks;

use super::media_kitty::{
    build_kitty_payload, clear_kitty_graphics, is_kitty_terminal, write_raw_payload,
};
use crate::mal::history::AnimeSyncRecord;

const KITTY_DEBOUNCE: Duration = Duration::from_millis(60);

/// In-memory cache for rendered cover graphics (Kitty protocol or Unicode half-blocks).
pub struct CoverCache {
    rendered: HashMap<(String, u16, u16), Vec<Line<'static>>>,
    kitty_payloads: HashMap<String, String>,
    in_flight: Arc<Mutex<HashSet<String>>>,
    last_rendered_key: Option<String>,
    pending_kitty: Option<(String, Instant)>,
    kitty_enabled: bool,
}

impl CoverCache {
    pub fn new() -> Self {
        Self {
            rendered: HashMap::new(),
            kitty_payloads: HashMap::new(),
            in_flight: Arc::new(Mutex::new(HashSet::new())),
            last_rendered_key: None,
            pending_kitty: None,
            kitty_enabled: is_kitty_terminal(),
        }
    }

    pub fn has_pending(&self) -> bool {
        self.pending_kitty.is_some()
    }

    pub fn render(&mut self, f: &mut Frame, area: Rect, record: &AnimeSyncRecord) {
        if area.width < 4 || area.height < 4 {
            return;
        }

        let disk_path = cover_cache_path(record);
        let local_path = record
            .path
            .as_deref()
            .or(Some(record.raw_title.as_str()))
            .and_then(find_local_cover);

        let active_path = if let Some(local) = local_path {
            Some(local)
        } else if disk_path.exists() {
            Some(disk_path.clone())
        } else {
            None
        };

        if self.kitty_enabled {
            if let Some(ref path) = active_path {
                self.render_kitty_cover(f, area, path);
                return;
            }
            self.pending_kitty = None;
            self.reset_rendered();
        } else if let Some(ref path) = active_path {
            if self.render_halfblock_cover(f, area, path) {
                return;
            }
        }

        let is_fetching = trigger_background_fetch(record, disk_path, &self.in_flight);
        render_placeholder(f, area, is_fetching);
    }

    pub fn reset_rendered(&mut self) {
        self.pending_kitty = None;
        if self.last_rendered_key.take().is_some() && self.kitty_enabled {
            clear_kitty_graphics();
        }
    }

    fn render_kitty_cover(&mut self, f: &mut Frame, area: Rect, path: &Path) {
        let key = format!(
            "{}:{}:{}:{}:{}",
            path.display(),
            area.x,
            area.y,
            area.width,
            area.height
        );

        let blank_str = " ".repeat(area.width as usize);
        let blank_lines = vec![Line::from(blank_str); area.height as usize];
        f.render_widget(Paragraph::new(blank_lines), area);

        if self.last_rendered_key.as_deref() == Some(&key) {
            self.pending_kitty = None;
            return;
        }

        if let Some(payload) = self.kitty_payloads.get(&key) {
            self.pending_kitty = None;
            clear_kitty_graphics();
            write_raw_payload(payload);
            self.last_rendered_key = Some(key);
            return;
        }

        // Wait briefly before decoding/encoding an uncached image so rapid j/k stays instant.
        let ready = match &self.pending_kitty {
            Some((pending_key, since)) if pending_key == &key => since.elapsed() >= KITTY_DEBOUNCE,
            _ => {
                self.reset_rendered();
                self.pending_kitty = Some((key.clone(), Instant::now()));
                false
            }
        };
        if !ready {
            return;
        }

        self.pending_kitty = None;
        let in_tmux = std::env::var("TMUX").is_ok();
        if let Ok(payload) = build_kitty_payload(path, area, in_tmux) {
            clear_kitty_graphics();
            write_raw_payload(&payload);
            self.kitty_payloads.insert(key.clone(), payload);
            self.last_rendered_key = Some(key);
        }
    }

    fn render_halfblock_cover(&mut self, f: &mut Frame, area: Rect, path: &Path) -> bool {
        let key = (path.to_string_lossy().to_string(), area.width, area.height);
        if !self.rendered.contains_key(&key) {
            if let Some(lines) = decode_halfblocks(path, area.width, area.height) {
                self.rendered.insert(key.clone(), lines);
            }
        }

        if let Some(lines) = self.rendered.get(&key) {
            let p = Paragraph::new(lines.clone()).alignment(Alignment::Center);
            f.render_widget(p, area);
            true
        } else {
            false
        }
    }
}

impl Default for CoverCache {
    fn default() -> Self {
        Self::new()
    }
}

fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from("~/.cache"))
        .join("sys-chronicle")
        .join("covers")
}

fn cover_cache_path(record: &AnimeSyncRecord) -> PathBuf {
    let filename = if let Some(id) = record.mal_anime_id {
        format!("mal_{}.jpg", id)
    } else {
        let mut hasher = Sha256::new();
        hasher.update(record.canonical_title.as_bytes());
        format!("title_{:x}.jpg", hasher.finalize())
    };
    cache_dir().join(filename)
}

fn find_local_cover(media_path: &str) -> Option<PathBuf> {
    let p = Path::new(media_path);
    let dir = if p.is_dir() { p } else { p.parent()? };

    let candidates = [
        "cover.jpg",
        "cover.png",
        "cover.webp",
        "poster.jpg",
        "poster.png",
        "folder.jpg",
        "folder.png",
    ];

    for name in candidates {
        let file = dir.join(name);
        if file.exists() {
            return Some(file);
        }
    }
    None
}

fn trigger_background_fetch(
    record: &AnimeSyncRecord,
    target_path: PathBuf,
    in_flight: &Arc<Mutex<HashSet<String>>>,
) -> bool {
    let key = record
        .mal_image_url
        .clone()
        .or_else(|| record.mal_anime_id.map(|id| format!("id_{}", id)))
        .unwrap_or_else(|| format!("title_{}", record.canonical_title));

    let mut set = match in_flight.lock() {
        Ok(guard) => guard,
        Err(_) => return false,
    };

    if set.contains(&key) {
        return true;
    }
    set.insert(key.clone());
    drop(set);

    let in_flight_clone = Arc::clone(in_flight);
    let key_clone = key;
    let url_opt = record.mal_image_url.clone();
    let mal_id_opt = record.mal_anime_id;
    let title_clean = record.canonical_title.clone();

    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move {
            let _ = fetch_cover_worker(url_opt, mal_id_opt, &title_clean, target_path).await;
            if let Ok(mut set) = in_flight_clone.lock() {
                set.remove(&key_clone);
            }
        });
    } else {
        std::thread::spawn(move || {
            if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                rt.block_on(async move {
                    let _ =
                        fetch_cover_worker(url_opt, mal_id_opt, &title_clean, target_path).await;
                });
            }
            if let Ok(mut set) = in_flight_clone.lock() {
                set.remove(&key_clone);
            }
        });
    }

    true
}

async fn fetch_cover_worker(
    url_opt: Option<String>,
    mal_id_opt: Option<u64>,
    title: &str,
    target_path: PathBuf,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let image_url = if let Some(u) = url_opt {
        u
    } else {
        let config = crate::mal::MalAuth::load_config().ok();
        let token = if let Some(mut cfg) = config {
            crate::mal::MalAuth::get_valid_token(&mut cfg).await.ok()
        } else {
            None
        };

        if let Some(tok) = token {
            let client = crate::mal::MalClient::new(tok)?;
            if let Some(id) = mal_id_opt {
                let node = client.get_anime(id).await?;
                node.main_picture
                    .and_then(|p| p.best_url().map(String::from))
                    .ok_or("no picture")?
            } else {
                let query = crate::mal::candidate::seed_query_from_title(title);
                let nodes = client.search_anime_limited(&query, 3).await?;
                let best = nodes.into_iter().next().ok_or("no results")?;
                best.main_picture
                    .and_then(|p| p.best_url().map(String::from))
                    .ok_or("no picture")?
            }
        } else {
            return Err("no auth token".into());
        }
    };

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let bytes = client.get(&image_url).send().await?.bytes().await?;

    if let Some(parent) = target_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&target_path, bytes)?;
    Ok(())
}

fn render_placeholder(f: &mut Frame, area: Rect, is_fetching: bool) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray));

    let label = if is_fetching {
        "Fetching Cover"
    } else {
        "No Cover Art"
    };

    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            "┌── ✦ ──┐",
            Style::default().fg(Color::Rgb(80, 80, 110)),
        )),
        Line::from(Span::styled(
            label,
            Style::default()
                .fg(Color::Rgb(140, 140, 170))
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "└── ✦ ──┘",
            Style::default().fg(Color::Rgb(80, 80, 110)),
        )),
    ];

    let p = Paragraph::new(lines)
        .block(block)
        .alignment(Alignment::Center);
    f.render_widget(p, area);
}

#[cfg(test)]
mod tests;
