use anyhow::{Context, Result};
use chrono::Local;
use std::fs::{create_dir_all, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

mod matching;
mod model;
mod reconcile;
use matching::{belongs_to_same_group, is_exact_record, matches_record};
pub use model::{AnimeSyncRecord, ProgressUpdateParams, SyncStatus};
use reconcile::{
    compute_watch_pct, fill_missing_episode_numbers, higher_status, merge_record_fields,
    reconcile_records_metadata, sort_deduped_records,
};

pub struct AnimeSyncHistory;

fn apply_record_progress(
    r: &mut AnimeSyncRecord,
    params: &ProgressUpdateParams<'_>,
    effective_watched: u64,
    non_sync_reason: Option<String>,
) {
    if !params.intervals.is_empty() {
        r.intervals = crate::monitor::timeline_tracker::UniqueTimelineTracker::merge_interval_lists(
            &r.intervals,
            params.intervals,
        );
    }
    let unique_secs = r
        .intervals
        .iter()
        .map(|i| i.end.saturating_sub(i.start))
        .sum::<u64>();
    let watched = unique_secs.max(r.watched_secs).max(effective_watched);
    r.watched_secs = watched;
    if params.duration_secs > 0 {
        r.duration_secs = params.duration_secs;
    }
    r.position_secs = params.position_secs.or(r.position_secs);
    let is_comp = r.duration_secs > 0
        && (watched >= r.duration_secs.saturating_sub(3)
            || (watched as f64 / r.duration_secs as f64) >= 0.99);
    r.watch_pct = r
        .watch_pct
        .max(compute_watch_pct(watched, r.duration_secs, is_comp));
    r.last_updated = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    if let Some(reason) = non_sync_reason {
        r.status = SyncStatus::NonSyncable { reason };
        r.episode = 0;
    } else {
        let new_status = if r.watch_pct >= 80.0 {
            SyncStatus::ThresholdMet
        } else {
            SyncStatus::Watching
        };
        r.status = higher_status(r.status.clone(), new_status);
    }
}

fn collapse_duplicate_records(records: Vec<AnimeSyncRecord>) -> Vec<AnimeSyncRecord> {
    let mut deduped: Vec<AnimeSyncRecord> = Vec::with_capacity(records.len());
    for rec in records {
        if let Some(existing) = deduped
            .iter_mut()
            .find(|r| matches_record(r, &rec.raw_title, &rec.canonical_title, rec.episode))
        {
            merge_record_fields(existing, &rec);
        } else {
            deduped.push(rec);
        }
    }
    deduped
}

fn resolve_progress_target(
    media_path: &str,
    params: &ProgressUpdateParams<'_>,
) -> (String, u32, Option<String>, Option<u64>, Option<u32>) {
    let override_info = super::overrides::AnimeOverrides::load()
        .ok()
        .and_then(|o| o.lookup(media_path).cloned());
    if let Some(super::classifier::MediaClassification::NonSyncable { title, reason, .. }) =
        super::classifier::AnimeClassifier::check_local_heuristics(media_path)
    {
        return (title, 0, Some(reason), None, None);
    }
    if let Some(ov) = override_info {
        return (
            ov.canonical_title,
            params.episode,
            None,
            Some(ov.mal_anime_id),
            ov.total_episodes,
        );
    }
    (
        params.canonical_title.to_string(),
        params.episode,
        None,
        None,
        None,
    )
}

impl AnimeSyncHistory {
    pub fn count_group_matches(records: &[AnimeSyncRecord], target: &AnimeSyncRecord) -> usize {
        records
            .iter()
            .filter(|r| belongs_to_same_group(r, target))
            .count()
    }

    pub fn remove_record(target: &AnimeSyncRecord) -> Result<usize> {
        Self::remove_matching(|r| is_exact_record(r, target))
    }

    pub fn remove_group(target: &AnimeSyncRecord) -> Result<usize> {
        Self::remove_matching(|r| belongs_to_same_group(r, target))
    }

    fn remove_matching<F: Fn(&AnimeSyncRecord) -> bool>(predicate: F) -> Result<usize> {
        let mut records = Self::load_all()?;
        let before = records.len();
        records.retain(|r| !predicate(r));
        let removed = before.saturating_sub(records.len());
        if removed > 0 {
            Self::save_all(&records)?;
        }
        Ok(removed)
    }

    pub fn storage_path() -> PathBuf {
        #[cfg(test)]
        {
            use std::sync::OnceLock;
            thread_local! {
                static TEST_PATH: OnceLock<PathBuf> = const { OnceLock::new() };
            }
            TEST_PATH.with(|slot| {
                slot.get_or_init(|| {
                    std::env::temp_dir().join(format!(
                        "sys_chronicle_test_anime_sync_history_{:?}.json",
                        std::thread::current().id()
                    ))
                })
                .clone()
            })
        }
        #[cfg(not(test))]
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("~/.local/share"))
            .join("sys-chronicle")
            .join("anime_sync_history.json")
    }

    pub fn deduplicate(mut records: Vec<AnimeSyncRecord>) -> Vec<AnimeSyncRecord> {
        fill_missing_episode_numbers(&mut records);
        let mut deduped = collapse_duplicate_records(records);
        reconcile_records_metadata(&mut deduped);
        sort_deduped_records(&mut deduped);
        deduped
    }

    pub fn load_all() -> Result<Vec<AnimeSyncRecord>> {
        let path = Self::storage_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        let content = std::fs::read_to_string(&path)
            .with_context(|| format!("Failed to read history from {path:?}"))?;
        if content.trim().is_empty() {
            return Ok(Vec::new());
        }
        let records: Vec<AnimeSyncRecord> = serde_json::from_str(&content)
            .with_context(|| format!("Failed to parse JSON history from {path:?}"))?;
        Ok(Self::deduplicate(records))
    }

    pub fn save_all(records: &[AnimeSyncRecord]) -> Result<()> {
        let path = Self::storage_path();
        if let Some(parent) = path.parent() {
            create_dir_all(parent)?;
        }
        let content = serde_json::to_string_pretty(records)?;
        let tmp_path = path.with_extension(format!("tmp.{}", std::process::id()));
        {
            let mut file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&tmp_path)?;
            file.write_all(content.as_bytes())?;
            file.sync_all()?;
        }
        std::fs::rename(&tmp_path, &path)?;
        Ok(())
    }

    pub fn upsert(record: AnimeSyncRecord) -> Result<()> {
        let mut records = Self::load_all().unwrap_or_default();
        if let Some(idx) = records.iter().position(|r| {
            matches_record(
                r,
                &record.raw_title,
                &record.canonical_title,
                record.episode,
            )
        }) {
            let existing = &mut records[idx];
            if !record.intervals.is_empty() {
                existing.intervals =
                    crate::monitor::timeline_tracker::UniqueTimelineTracker::merge_interval_lists(
                        &existing.intervals,
                        &record.intervals,
                    );
            }
            let unique_secs: u64 = existing
                .intervals
                .iter()
                .map(|i| i.end.saturating_sub(i.start))
                .sum();
            existing.watched_secs = unique_secs
                .max(existing.watched_secs)
                .max(record.watched_secs);
            existing.duration_secs = record.duration_secs;
            existing.position_secs = record.position_secs.or(existing.position_secs);
            existing.watch_pct = existing.watch_pct.max(record.watch_pct);
            existing.last_updated = record.last_updated;
            existing.mal_anime_id = record.mal_anime_id.or(existing.mal_anime_id);
            existing.mal_current_ep = record.mal_current_ep.or(existing.mal_current_ep);
            existing.mal_total_episodes = record.mal_total_episodes.or(existing.mal_total_episodes);
            existing.mal_title = record.mal_title.or(existing.mal_title.clone());
            existing.mal_title_en = record.mal_title_en.or(existing.mal_title_en.clone());
            existing.mal_title_ja = record.mal_title_ja.or(existing.mal_title_ja.clone());
            existing.mal_image_url = record.mal_image_url.or(existing.mal_image_url.clone());
            existing.status = higher_status(existing.status.clone(), record.status);
        } else {
            records.insert(0, record);
        }
        Self::save_all(&records)
    }

    pub fn find_record(
        raw_title: &str,
        canonical_title: &str,
        episode: u32,
    ) -> Option<AnimeSyncRecord> {
        Self::load_all()
            .ok()?
            .into_iter()
            .find(|r| matches_record(r, raw_title, canonical_title, episode))
    }

    pub fn update_progress_full(params: ProgressUpdateParams<'_>) -> Result<()> {
        let mut records = Self::load_all().unwrap_or_default();
        let is_completed = params.duration_secs > 0
            && (params.watched_secs >= params.duration_secs.saturating_sub(3)
                || (params.watched_secs as f64 / params.duration_secs as f64) >= 0.99);
        let effective_watched = if is_completed {
            params.duration_secs
        } else {
            params.watched_secs
        };
        let media_path = params.path.as_deref().unwrap_or(params.raw_title);
        let (canonical, episode, non_sync_reason, init_mal_id, init_total) =
            resolve_progress_target(media_path, &params);
        if let Some(r) = records
            .iter_mut()
            .find(|r| matches_record(r, params.raw_title, &canonical, episode))
        {
            if let Some(mal_id) = init_mal_id {
                if r.mal_anime_id.is_none() {
                    r.mal_anime_id = Some(mal_id);
                    r.canonical_title = canonical;
                    r.mal_total_episodes = init_total;
                }
            }
            apply_record_progress(r, &params, effective_watched, non_sync_reason);
            return Self::save_all(&records);
        }
        let watch_pct = compute_watch_pct(effective_watched, params.duration_secs, is_completed);
        let status = match non_sync_reason {
            Some(reason) => SyncStatus::NonSyncable { reason },
            None if watch_pct >= 80.0 => SyncStatus::ThresholdMet,
            None => SyncStatus::Watching,
        };
        records.insert(
            0,
            AnimeSyncRecord {
                raw_title: params.raw_title.to_string(),
                canonical_title: canonical,
                episode,
                path: params.path,
                duration_secs: params.duration_secs,
                watched_secs: effective_watched,
                position_secs: params.position_secs,
                watch_pct,
                mal_anime_id: init_mal_id,
                mal_current_ep: None,
                mal_total_episodes: init_total,
                mal_title: None,
                mal_title_en: None,
                mal_title_ja: None,
                mal_image_url: None,
                status,
                last_updated: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                intervals: params.intervals.to_vec(),
            },
        );
        Self::save_all(&records)
    }

    pub fn update_progress(
        raw_title: &str,
        canonical_title: &str,
        episode: u32,
        path: Option<String>,
        duration_secs: u64,
        watched_secs: u64,
    ) -> Result<()> {
        Self::update_progress_full(ProgressUpdateParams {
            raw_title,
            canonical_title,
            episode,
            path,
            duration_secs,
            watched_secs,
            position_secs: None,
            intervals: &[],
        })
    }
}

#[cfg(test)]
mod tests;
