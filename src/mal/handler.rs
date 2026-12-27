use anyhow::{Context, Result};
use std::io::{self, Read};
use std::process::Command;

mod record;
use record::{build_synced_record, save_non_syncable_record, MalOutcome};

use super::auth::MalAuth;
use super::client::MalClient;
use super::gemini::GeminiParser;
use super::history::{AnimeSyncHistory, AnimeSyncRecord, SyncStatus};
use super::parser::AnimeParser;
use crate::logger::ActivityEvent;

pub struct MalHandler;

pub(crate) fn mal_println(msg: impl std::fmt::Display) {
    if !crossterm::terminal::is_raw_mode_enabled().unwrap_or(false) {
        println!("{msg}");
    }
}

pub(crate) fn mal_eprintln(msg: impl std::fmt::Display) {
    if !crossterm::terminal::is_raw_mode_enabled().unwrap_or(false) {
        eprintln!("{msg}");
    }
}

fn handle_playback_event(title: String, path: Option<String>, position_secs: u64, duration: u64) {
    if duration == 0 {
        return;
    }
    let raw_media = path.as_deref().unwrap_or(&title).to_string();
    let (canonical, ep) =
        if let Some(super::classifier::MediaClassification::NonSyncable { title: t, .. }) =
            super::classifier::AnimeClassifier::check_local_heuristics(&raw_media)
        {
            (t, 0)
        } else if let Some(info) = AnimeParser::parse(&raw_media) {
            (info.title, info.episode)
        } else {
            (title, 0)
        };
    if AnimeSyncHistory::find_record(&raw_media, &canonical, ep).is_none() {
        return;
    }
    let _ = AnimeSyncHistory::update_progress_full(crate::mal::history::ProgressUpdateParams {
        raw_title: &raw_media,
        canonical_title: &canonical,
        episode: ep,
        path,
        duration_secs: duration,
        watched_secs: 0,
        position_secs: Some(position_secs),
        intervals: &[],
    });
}

impl MalHandler {
    pub async fn handle_stdin_hook() -> Result<()> {
        let mut input = String::new();
        io::stdin().read_to_string(&mut input)?;
        if input.trim().is_empty() {
            return Ok(());
        }
        let event: ActivityEvent = match serde_json::from_str(&input) {
            Ok(ev) => ev,
            Err(e) => {
                mal_eprintln(format!(
                    "[sys-chronicle-mal] Ignoring non-ActivityEvent JSON: {e}"
                ));
                return Ok(());
            }
        };
        match event {
            ActivityEvent::MediaWatchThreshold {
                title,
                path,
                duration_secs,
                watched_secs,
                watch_pct,
                ..
            } => {
                mal_println(format!(
                    "[sys-chronicle-mal] Received 80% watch threshold for: \"{title}\" ({watch_pct:.1}%)"
                ));
                let raw_media = path.as_deref().unwrap_or(&title);
                Self::sync_media_with_options(raw_media, duration_secs, watched_secs, false)
                    .await?;
            }
            ActivityEvent::MediaPlayback {
                title,
                path,
                position_secs,
                duration_secs,
                ..
            } => handle_playback_event(title, path, position_secs, duration_secs.unwrap_or(0)),
            _ => {}
        }
        Ok(())
    }

    pub async fn sync_media(raw_media: &str) -> Result<()> {
        Self::sync_media_with_options(raw_media, 0, 0, false).await?;
        Ok(())
    }

    pub async fn sync_media_with_options(
        raw_media: &str,
        duration_secs: u64,
        watched_secs: u64,
        force: bool,
    ) -> Result<Option<AnimeSyncRecord>> {
        let mut config = MalAuth::load_config()?;
        let info = match Self::resolve_media_classification(raw_media, &config).await {
            Some(super::classifier::MediaClassification::AnimeEpisode(info)) => info,
            Some(super::classifier::MediaClassification::NonSyncable {
                title,
                content_type,
                reason,
            }) => {
                let rec = save_non_syncable_record(
                    raw_media,
                    title,
                    content_type,
                    &reason,
                    duration_secs,
                    watched_secs,
                );
                return Ok(Some(rec));
            }
            None => {
                mal_println(format!(
                    "[sys-chronicle-mal] Could not identify anime title/episode from: \"{raw_media}\""
                ));
                return Ok(None);
            }
        };
        mal_println(format!(
            "[sys-chronicle-mal] Parsed: \"{}\" Episode {}",
            info.title, info.episode
        ));
        let mal_outcome = Self::sync_with_mal(&mut config, raw_media, &info, force)
            .await
            .unwrap_or_else(|e| {
                mal_eprintln(format!(
                    "[sys-chronicle-mal] Network or MAL API error ({e}). Saving local watch record."
                ));
                None
            });
        let record = build_synced_record(
            raw_media,
            &info,
            duration_secs,
            watched_secs,
            force,
            mal_outcome,
        );
        let _ = AnimeSyncHistory::upsert(record.clone());
        Ok(Some(record))
    }

    async fn push_mal_progress(
        client: &MalClient,
        anime: &super::client::MalAnimeNode,
        episode: u32,
        current_watched: u32,
        force: bool,
    ) -> Result<SyncStatus> {
        if current_watched > episode && !force {
            mal_println(format!(
                "[sys-chronicle-mal] MAL is already ahead at Episode {current_watched} for \"{}\" (watched: {episode}). Preserving higher progress.",
                anime.title
            ));
            Self::send_notification(
                &anime.title,
                &format!("Ep {episode} watched (MAL is already at Ep {current_watched})"),
            );
            return Ok(SyncStatus::AheadOnMal {
                mal_episode: current_watched,
            });
        }
        if current_watched < episode || force {
            client
                .update_episode_progress(anime.id, episode, anime.num_episodes)
                .await
                .with_context(|| {
                    format!("Failed to update MAL progress for anime ID {}", anime.id)
                })?;
            mal_println(format!(
                "✔ Updated \"{}\" on MyAnimeList to Episode {episode} (total: {})",
                anime.title, anime.num_episodes
            ));
        } else {
            mal_println(format!(
                "[sys-chronicle-mal] \"{}\" Episode {episode} already matches MAL progress.",
                anime.title
            ));
        }
        Self::send_notification(
            &anime.title,
            &format!("Episode {episode} recorded on MyAnimeList"),
        );
        Ok(SyncStatus::Synced)
    }

    async fn sync_with_mal(
        config: &mut super::auth::MalConfig,
        media_path: &str,
        info: &super::parser::AnimeInfo,
        force: bool,
    ) -> Result<MalOutcome> {
        let token = MalAuth::get_valid_token(config).await?;
        let client = MalClient::new(token)?;
        let Some(resolved) = super::resolver::resolve_anime(&client, media_path, info).await?
        else {
            mal_println(format!(
                "[sys-chronicle-mal] No confident MAL match found for: \"{}\"",
                info.title
            ));
            return Ok(None);
        };
        let anime = resolved.anime;
        let current_watched = anime
            .my_list_status
            .as_ref()
            .map(|s| s.num_episodes_watched)
            .unwrap_or(0);
        let status =
            Self::push_mal_progress(&client, &anime, info.episode, current_watched, force).await?;
        Ok(Some((anime, current_watched, status)))
    }

    async fn resolve_media_classification(
        raw_media: &str,
        config: &super::auth::MalConfig,
    ) -> Option<super::classifier::MediaClassification> {
        let parser = GeminiParser::from_config(config).ok();
        super::classifier::AnimeClassifier::classify(raw_media, parser.as_ref())
            .await
            .unwrap_or(None)
    }

    fn send_notification(title: &str, msg: &str) {
        let timeout_secs = MalAuth::load_config()
            .ok()
            .and_then(|c| c.toast_timeout_secs)
            .unwrap_or(2);
        let timeout_ms = (timeout_secs * 1000).to_string();
        let _ = Command::new("notify-send")
            .args([
                "-a",
                "sys-chronicle-mal",
                "-i",
                "video-player",
                "-t",
                &timeout_ms,
            ])
            .arg(format!("MAL: {title}"))
            .arg(msg)
            .status();
    }
}
