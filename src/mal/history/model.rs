use serde::{Deserialize, Serialize};

use crate::monitor::PlaybackInterval;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum SyncStatus {
    Watching,
    ThresholdMet,
    Synced,
    AheadOnMal { mal_episode: u32 },
    Failed { error: String },
    NonSyncable { reason: String },
}

impl SyncStatus {
    pub fn badge(&self) -> (&'static str, ratatui::style::Color) {
        use ratatui::style::Color::*;
        match self {
            SyncStatus::Synced => ("✔ SYNCED", Green),
            SyncStatus::AheadOnMal { .. } => ("⏩ MAL AHEAD", Cyan),
            SyncStatus::ThresholdMet => ("⏳ PENDING", Yellow),
            SyncStatus::Watching => ("▶ WATCHING", Blue),
            SyncStatus::Failed { .. } => ("✖ FAILED", Red),
            SyncStatus::NonSyncable { reason } => match reason.as_str() {
                "live_action" => ("🎬 LIVE-ACT", Magenta),
                "special" => ("⭐ SPECIAL", Magenta),
                "bonus" => ("🎁 BONUS", DarkGray),
                "creditless" => ("🎵 NC OP/ED", DarkGray),
                _ => ("🚫 NOT ANIME", DarkGray),
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimeSyncRecord {
    pub raw_title: String,
    pub canonical_title: String,
    pub episode: u32,
    pub path: Option<String>,
    pub duration_secs: u64,
    pub watched_secs: u64,
    #[serde(default)]
    pub position_secs: Option<u64>,
    pub watch_pct: f32,
    pub mal_anime_id: Option<u64>,
    pub mal_current_ep: Option<u32>,
    pub mal_total_episodes: Option<u32>,
    #[serde(default)]
    pub mal_title: Option<String>,
    #[serde(default)]
    pub mal_title_en: Option<String>,
    #[serde(default)]
    pub mal_title_ja: Option<String>,
    #[serde(default)]
    pub mal_image_url: Option<String>,
    pub status: SyncStatus,
    pub last_updated: String,
    #[serde(default)]
    pub intervals: Vec<PlaybackInterval>,
}

#[derive(Debug, Clone)]
pub struct ProgressUpdateParams<'a> {
    pub raw_title: &'a str,
    pub canonical_title: &'a str,
    pub episode: u32,
    pub path: Option<String>,
    pub duration_secs: u64,
    pub watched_secs: u64,
    pub position_secs: Option<u64>,
    pub intervals: &'a [PlaybackInterval],
}
