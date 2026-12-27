use chrono::Local;

use super::mal_println;
use crate::mal::client::MalAnimeNode;
use crate::mal::history::{AnimeSyncHistory, AnimeSyncRecord, SyncStatus};
use crate::mal::parser::AnimeInfo;

pub(super) type MalOutcome = Option<(MalAnimeNode, u32, SyncStatus)>;

pub(super) fn save_non_syncable_record(
    raw_media: &str,
    title: String,
    content_type: String,
    reason: &str,
    duration_secs: u64,
    watched_secs: u64,
) -> AnimeSyncRecord {
    mal_println(format!(
        "[sys-chronicle-mal] Skipping MAL sync for non-syncable media: \"{title}\" ({content_type}) - {reason}"
    ));
    let existing = AnimeSyncHistory::find_record(raw_media, &title, 0);
    let final_dur = if duration_secs > 0 {
        duration_secs
    } else {
        existing.as_ref().map(|e| e.duration_secs).unwrap_or(0)
    };
    let final_watched = if watched_secs > 0 {
        watched_secs
    } else {
        existing.as_ref().map(|e| e.watched_secs).unwrap_or(0)
    };
    let record = AnimeSyncRecord {
        raw_title: raw_media.to_string(),
        canonical_title: title,
        episode: 0,
        path: Some(raw_media.to_string()),
        duration_secs: final_dur,
        watched_secs: final_watched,
        position_secs: Some(final_watched),
        watch_pct: if final_dur > 0 {
            (final_watched as f32 / final_dur as f32 * 100.0).min(100.0)
        } else {
            0.0
        },
        mal_anime_id: None,
        mal_current_ep: None,
        mal_total_episodes: None,
        mal_title: None,
        mal_title_en: None,
        mal_title_ja: None,
        mal_image_url: None,
        status: SyncStatus::NonSyncable {
            reason: content_type,
        },
        last_updated: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        intervals: existing.map(|e| e.intervals).unwrap_or_default(),
    };
    let _ = AnimeSyncHistory::upsert(record.clone());
    record
}

fn compute_final_progress(
    duration_secs: u64,
    watched_secs: u64,
    existing: Option<&AnimeSyncRecord>,
) -> (u64, u64, f32) {
    let is_completed = duration_secs > 0
        && (watched_secs >= duration_secs.saturating_sub(3)
            || (watched_secs as f64 / duration_secs as f64) >= 0.99);
    let (eff_watched, base_pct) = if is_completed {
        (duration_secs, 100.0)
    } else if duration_secs > 0 {
        (
            watched_secs,
            (watched_secs as f32 / duration_secs as f32 * 100.0).min(100.0),
        )
    } else {
        (watched_secs, 100.0)
    };
    let final_dur = if duration_secs > 0 {
        duration_secs
    } else {
        existing.map(|e| e.duration_secs).unwrap_or(0)
    };
    let final_watched = if eff_watched > 0 {
        eff_watched
    } else {
        existing.map(|e| e.watched_secs).unwrap_or(0)
    };
    let final_pct = if final_dur > 0 && final_watched >= final_dur.saturating_sub(3) {
        100.0
    } else if final_dur > 0 {
        (final_watched as f32 / final_dur as f32 * 100.0).min(100.0)
    } else {
        base_pct
    };
    (final_dur, final_watched, final_pct)
}

pub(super) fn build_synced_record(
    raw_media: &str,
    info: &AnimeInfo,
    duration_secs: u64,
    watched_secs: u64,
    force: bool,
    mal_outcome: MalOutcome,
) -> AnimeSyncRecord {
    let existing = AnimeSyncHistory::find_record(raw_media, &info.title, info.episode);
    let (final_duration, final_watched, final_pct) =
        compute_final_progress(duration_secs, watched_secs, existing.as_ref());
    let status = if final_pct >= 80.0 {
        SyncStatus::ThresholdMet
    } else {
        SyncStatus::Watching
    };
    let mut rec = AnimeSyncRecord {
        raw_title: raw_media.to_string(),
        canonical_title: existing
            .as_ref()
            .map(|e| e.canonical_title.clone())
            .unwrap_or_else(|| info.title.clone()),
        episode: info.episode,
        path: Some(raw_media.to_string()),
        duration_secs: final_duration,
        watched_secs: final_watched,
        position_secs: existing.as_ref().and_then(|e| e.position_secs),
        watch_pct: final_pct,
        mal_anime_id: existing.as_ref().and_then(|e| e.mal_anime_id),
        mal_current_ep: existing.as_ref().and_then(|e| e.mal_current_ep),
        mal_total_episodes: existing.as_ref().and_then(|e| e.mal_total_episodes),
        mal_title: existing.as_ref().and_then(|e| e.mal_title.clone()),
        mal_title_en: existing.as_ref().and_then(|e| e.mal_title_en.clone()),
        mal_title_ja: existing.as_ref().and_then(|e| e.mal_title_ja.clone()),
        mal_image_url: existing.as_ref().and_then(|e| e.mal_image_url.clone()),
        status,
        last_updated: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        intervals: existing.map(|e| e.intervals).unwrap_or_default(),
    };
    apply_mal_outcome(&mut rec, info.episode, force, mal_outcome);
    rec
}

fn apply_mal_outcome(rec: &mut AnimeSyncRecord, episode: u32, force: bool, outcome: MalOutcome) {
    let Some((anime, current_watched, status)) = outcome else {
        return;
    };
    rec.canonical_title = anime.title.clone();
    rec.mal_anime_id = Some(anime.id);
    rec.mal_current_ep = Some(if force {
        episode
    } else {
        current_watched.max(episode)
    });
    rec.mal_total_episodes = (anime.num_episodes > 0).then_some(anime.num_episodes);
    rec.mal_title = Some(anime.title);
    rec.mal_title_en = anime
        .alternative_titles
        .as_ref()
        .and_then(|a| a.english.clone());
    rec.mal_title_ja = anime
        .alternative_titles
        .as_ref()
        .and_then(|a| a.japanese.clone());
    rec.mal_image_url = anime
        .main_picture
        .as_ref()
        .and_then(|p| p.best_url().map(String::from));
    rec.status = status;
}
