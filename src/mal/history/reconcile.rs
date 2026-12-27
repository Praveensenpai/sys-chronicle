use std::collections::HashMap;

use super::{AnimeSyncRecord, SyncStatus};

#[derive(Default, Clone)]
pub(super) struct AnimeMeta {
    pub(super) mal_id: Option<u64>,
    pub(super) max_synced_ep: Option<u32>,
    pub(super) total_eps: Option<u32>,
    pub(super) mal_title: Option<String>,
    pub(super) mal_title_en: Option<String>,
    pub(super) mal_title_ja: Option<String>,
    pub(super) mal_image_url: Option<String>,
}

pub(super) fn compute_watch_pct(watched: u64, duration: u64, is_completed: bool) -> f32 {
    if is_completed {
        100.0
    } else if duration > 0 {
        (watched as f32 / duration as f32 * 100.0).min(100.0)
    } else {
        0.0
    }
}

pub(super) fn higher_status(a: SyncStatus, b: SyncStatus) -> SyncStatus {
    fn rank(s: &SyncStatus) -> u8 {
        match s {
            SyncStatus::Synced => 4,
            SyncStatus::AheadOnMal { .. } => 3,
            SyncStatus::ThresholdMet => 2,
            SyncStatus::Watching => 1,
            SyncStatus::Failed { .. } | SyncStatus::NonSyncable { .. } => 0,
        }
    }
    if rank(&b) > rank(&a) {
        b
    } else {
        a
    }
}

pub(super) fn fill_missing_episode_numbers(records: &mut [AnimeSyncRecord]) {
    for r in records {
        if r.episode != 0 {
            continue;
        }
        let target = r.path.as_deref().unwrap_or(&r.raw_title);
        if let Some(info) = super::super::parser::AnimeParser::parse(target) {
            r.episode = info.episode;
        } else if r.mal_total_episodes == Some(1) {
            r.episode = 1;
        }
    }
}

pub(super) fn merge_record_fields(existing: &mut AnimeSyncRecord, rec: &AnimeSyncRecord) {
    existing.watch_pct = existing.watch_pct.max(rec.watch_pct);
    existing.watched_secs = existing.watched_secs.max(rec.watched_secs);
    existing.position_secs = rec.position_secs.or(existing.position_secs);
    existing.status = higher_status(existing.status.clone(), rec.status.clone());
    existing.mal_anime_id = existing.mal_anime_id.or(rec.mal_anime_id);
    existing.mal_current_ep = existing.mal_current_ep.or(rec.mal_current_ep);
    existing.mal_total_episodes = existing.mal_total_episodes.or(rec.mal_total_episodes);
    existing.mal_title = existing.mal_title.take().or_else(|| rec.mal_title.clone());
    existing.mal_title_en = existing
        .mal_title_en
        .take()
        .or_else(|| rec.mal_title_en.clone());
    existing.mal_title_ja = existing
        .mal_title_ja
        .take()
        .or_else(|| rec.mal_title_ja.clone());
    existing.mal_image_url = existing
        .mal_image_url
        .take()
        .or_else(|| rec.mal_image_url.clone());
    if !rec.intervals.is_empty() {
        existing.intervals =
            crate::monitor::timeline_tracker::UniqueTimelineTracker::merge_interval_lists(
                &existing.intervals,
                &rec.intervals,
            );
    }
    if rec.last_updated > existing.last_updated {
        existing.last_updated = rec.last_updated.clone();
    }
}

fn update_anime_meta(entry: &mut AnimeMeta, id: u64, r: &AnimeSyncRecord) {
    entry.mal_id = Some(id);
    if let Some(cur) = r.mal_current_ep {
        entry.max_synced_ep = Some(entry.max_synced_ep.unwrap_or(0).max(cur));
    }
    if r.status == SyncStatus::Synced {
        entry.max_synced_ep = Some(entry.max_synced_ep.unwrap_or(0).max(r.episode));
    }
    entry.total_eps = entry.total_eps.or(r.mal_total_episodes);
    if entry.mal_title.is_none() {
        entry.mal_title = r.mal_title.clone();
    }
    if entry.mal_title_en.is_none() {
        entry.mal_title_en = r.mal_title_en.clone();
    }
    if entry.mal_title_ja.is_none() {
        entry.mal_title_ja = r.mal_title_ja.clone();
    }
    if entry.mal_image_url.is_none() {
        entry.mal_image_url = r.mal_image_url.clone();
    }
}

pub(super) fn reconcile_records_metadata(records: &mut [AnimeSyncRecord]) {
    let mut by_id: HashMap<u64, AnimeMeta> = HashMap::new();
    let mut by_title: HashMap<String, AnimeMeta> = HashMap::new();
    for r in records.iter() {
        let Some(id) = r.mal_anime_id else {
            continue;
        };
        let entry = by_id.entry(id).or_default();
        update_anime_meta(entry, id, r);
        let is_special = entry.total_eps == Some(1)
            || r.canonical_title.to_lowercase().contains("ova")
            || r.raw_title.to_lowercase().contains("ova");
        if is_special {
            continue;
        }
        let key = r.canonical_title.trim().to_lowercase();
        let t_entry = by_title.entry(key).or_default();
        if t_entry.mal_id.is_none() {
            t_entry.mal_id = Some(id);
            t_entry.total_eps = entry.total_eps;
            t_entry.mal_title = entry.mal_title.clone();
            t_entry.mal_title_en = entry.mal_title_en.clone();
            t_entry.mal_title_ja = entry.mal_title_ja.clone();
            t_entry.mal_image_url = entry.mal_image_url.clone();
        }
        if let Some(max_ep) = entry.max_synced_ep {
            t_entry.max_synced_ep = Some(t_entry.max_synced_ep.unwrap_or(0).max(max_ep));
        }
    }
    for r in records.iter_mut() {
        heal_inflated_watched_metrics(r);
        let meta_opt = match r.mal_anime_id {
            Some(id) => by_id.get(&id),
            None => by_title.get(&r.canonical_title.trim().to_lowercase()),
        };
        if let Some(meta) = meta_opt {
            apply_meta_to_record(r, meta);
        }
    }
}

fn heal_inflated_watched_metrics(r: &mut AnimeSyncRecord) {
    if r.status != SyncStatus::Synced || r.intervals.is_empty() || r.duration_secs == 0 {
        return;
    }
    let unique_secs: u64 = r
        .intervals
        .iter()
        .map(|i| i.end.saturating_sub(i.start))
        .sum();
    let threshold_80 = (r.duration_secs as f64 * 0.80) as u64;
    if unique_secs < threshold_80 && r.watched_secs >= r.duration_secs.saturating_sub(3) {
        r.watched_secs = unique_secs;
        r.watch_pct = compute_watch_pct(unique_secs, r.duration_secs, false);
    }
}

fn apply_meta_to_record(r: &mut AnimeSyncRecord, meta: &AnimeMeta) {
    r.mal_anime_id = r.mal_anime_id.or(meta.mal_id);
    r.mal_total_episodes = r.mal_total_episodes.or(meta.total_eps);
    r.mal_current_ep = r.mal_current_ep.or(meta.max_synced_ep);
    if r.mal_title.is_none() {
        r.mal_title = meta.mal_title.clone();
    }
    if r.mal_title_en.is_none() {
        r.mal_title_en = meta.mal_title_en.clone();
    }
    if r.mal_title_ja.is_none() {
        r.mal_title_ja = meta.mal_title_ja.clone();
    }
    if r.mal_image_url.is_none() {
        r.mal_image_url = meta.mal_image_url.clone();
    }
    if let Some(max_ep) = meta.max_synced_ep {
        if r.episode > 0 && r.episode <= max_ep && r.status == SyncStatus::Watching {
            r.status = SyncStatus::Synced;
        }
    }
}

pub(super) fn sort_deduped_records(records: &mut [AnimeSyncRecord]) {
    let mut anime_latest: HashMap<String, String> = HashMap::new();
    for r in records.iter() {
        let key = r.canonical_title.trim().to_lowercase();
        let latest = anime_latest.entry(key).or_default();
        if r.last_updated > *latest {
            *latest = r.last_updated.clone();
        }
    }
    records.sort_by(|a, b| {
        let time_a = anime_latest.get(&a.canonical_title.trim().to_lowercase());
        let time_b = anime_latest.get(&b.canonical_title.trim().to_lowercase());
        time_b
            .cmp(&time_a)
            .then_with(|| a.canonical_title.cmp(&b.canonical_title))
            .then_with(|| a.episode.cmp(&b.episode))
    });
}
