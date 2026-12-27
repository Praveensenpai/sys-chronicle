use ratatui::widgets::ListState;
use std::time::Instant;

pub use super::media_tab_view::render_media_tab;
#[cfg(test)]
use super::media_tab_view::{build_rows, MediaRow};
use crate::mal::{AnimeSyncHistory, AnimeSyncRecord, MalHandler, SyncStatus};
#[cfg(test)]
use chrono::NaiveDate;

pub const PAGE_SIZE: usize = 50;

/// Temporal bucket used to group watching sessions in the anime list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupMode {
    Day,
    Week,
    Month,
    Flat,
}

impl GroupMode {
    pub fn next(self) -> Self {
        match self {
            GroupMode::Day => GroupMode::Week,
            GroupMode::Week => GroupMode::Month,
            GroupMode::Month => GroupMode::Flat,
            GroupMode::Flat => GroupMode::Day,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            GroupMode::Day => "Day",
            GroupMode::Week => "Week",
            GroupMode::Month => "Month",
            GroupMode::Flat => "Flat",
        }
    }
}

pub struct MediaTabState {
    pub records: Vec<AnimeSyncRecord>,
    pub selected_index: usize,
    pub visible_limit: usize,
    pub status_message: Option<(String, Instant)>,
    pub confirming_force_sync: bool,
    pub confirming_delete: bool,
    pub list_state: ListState,
    pub group_mode: GroupMode,
    pub cover_cache: super::media_cover::CoverCache,
    pub sync_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
}

impl MediaTabState {
    pub fn new() -> Self {
        let records = AnimeSyncHistory::load_all().unwrap_or_default();
        let mut list_state = ListState::default();
        if !records.is_empty() {
            list_state.select(Some(0));
        }
        Self {
            records,
            selected_index: 0,
            visible_limit: PAGE_SIZE,
            status_message: None,
            confirming_force_sync: false,
            confirming_delete: false,
            list_state,
            group_mode: GroupMode::Day,
            cover_cache: super::media_cover::CoverCache::new(),
            sync_rx: None,
        }
    }

    pub fn visible_count(&self) -> usize {
        self.records.len().min(self.visible_limit)
    }

    pub fn remaining_count(&self) -> usize {
        self.records.len().saturating_sub(self.visible_limit)
    }

    pub fn has_more(&self) -> bool {
        self.remaining_count() > 0
    }

    pub fn is_load_more_selected(&self) -> bool {
        self.has_more() && self.selected_index == self.visible_count()
    }

    fn selectable_count(&self) -> usize {
        self.visible_count() + usize::from(self.has_more())
    }

    fn clamp_selection(&mut self) {
        let total_selectable = self.selectable_count();
        if total_selectable == 0 {
            self.selected_index = 0;
            self.list_state.select(None);
        } else {
            self.selected_index = self.selected_index.min(total_selectable - 1);
            self.list_state.select(Some(self.selected_index));
        }
    }

    pub fn load_more(&mut self) {
        if !self.has_more() {
            self.set_status(format!(
                "All {} entries are already shown.",
                self.records.len()
            ));
            return;
        }
        let prev_visible = self.visible_count();
        self.visible_limit = self.visible_limit.saturating_add(PAGE_SIZE);
        let new_visible = self.visible_count();
        if self.selected_index == prev_visible && new_visible > prev_visible {
            self.selected_index = prev_visible;
        }
        self.clamp_selection();
        let added = new_visible.saturating_sub(prev_visible);
        self.set_status(format!(
            "Loaded {added} more ({new_visible}/{} shown).",
            self.records.len()
        ));
    }

    pub fn tick(&mut self) {
        if let Some(ref rx) = self.sync_rx {
            if let Ok(result) = rx.try_recv() {
                self.sync_rx = None;
                self.refresh();
                match result {
                    Ok(msg) => self.set_status(msg),
                    Err(err) => self.set_status(format!("✖ {err}")),
                }
            }
        }
    }

    pub fn refresh(&mut self) {
        self.records = AnimeSyncHistory::load_all().unwrap_or_default();
        self.visible_limit = self.visible_limit.max(PAGE_SIZE);
        if self.records.is_empty() {
            self.cover_cache.reset_rendered();
        }
        self.clamp_selection();
    }

    pub fn cycle_group_mode(&mut self) {
        self.group_mode = self.group_mode.next();
        self.set_status(format!(
            "Grouped watching sessions by {}",
            self.group_mode.label()
        ));
    }

    pub fn select_next(&mut self) {
        let count = self.selectable_count();
        if count == 0 {
            return;
        }
        self.selected_index = if self.selected_index + 1 < count {
            self.selected_index + 1
        } else {
            0
        };
        if self.is_load_more_selected() {
            self.cover_cache.reset_rendered();
        }
        self.list_state.select(Some(self.selected_index));
    }

    pub fn select_prev(&mut self) {
        let count = self.selectable_count();
        if count == 0 {
            return;
        }
        self.selected_index = if self.selected_index > 0 {
            self.selected_index - 1
        } else {
            count - 1
        };
        if self.is_load_more_selected() {
            self.cover_cache.reset_rendered();
        }
        self.list_state.select(Some(self.selected_index));
    }

    pub fn selected_record(&self) -> Option<&AnimeSyncRecord> {
        (self.selected_index < self.visible_count())
            .then(|| self.records.get(self.selected_index))
            .flatten()
    }

    pub fn selected_group_count(&self) -> usize {
        self.selected_record()
            .map(|r| AnimeSyncHistory::count_group_matches(&self.records, r))
            .unwrap_or(0)
    }

    pub fn request_delete(&mut self) {
        if self.selected_record().is_some() {
            self.confirming_delete = true;
        } else {
            self.set_status("No anime entry selected to remove.".into());
        }
    }

    pub fn cancel_delete(&mut self) {
        self.confirming_delete = false;
    }

    pub fn delete_selected(&mut self, remove_all_in_group: bool) {
        self.confirming_delete = false;
        let Some(record) = self.selected_record().cloned() else {
            self.set_status("No anime entry selected to remove.".into());
            return;
        };
        let result = if remove_all_in_group {
            AnimeSyncHistory::remove_group(&record)
        } else {
            AnimeSyncHistory::remove_record(&record)
        };
        match result {
            Ok(removed) if removed > 0 => {
                self.cover_cache.reset_rendered();
                self.refresh();
                let title = record
                    .mal_title
                    .as_deref()
                    .unwrap_or(&record.canonical_title);
                let clean = super::media_inspector::clean_display_title(title);
                let msg = if removed == 1 {
                    format!("✔ Removed \"{clean}\" from history.")
                } else {
                    format!("✔ Removed {removed} entries for \"{clean}\" from history.")
                };
                self.set_status(msg);
            }
            Ok(_) => {
                self.refresh();
                self.set_status("Entry was already removed from history.".into());
            }
            Err(err) => self.set_status(format!("✖ Failed to remove history: {err}")),
        }
    }

    pub fn set_status(&mut self, msg: String) {
        self.status_message = Some((msg, Instant::now()));
    }

    pub fn trigger_sync(&mut self, force: bool) {
        let Some(record) = self.selected_record().cloned() else {
            self.set_status("No anime selected to sync.".into());
            return;
        };
        if matches!(record.status, SyncStatus::AheadOnMal { .. }) && !force {
            self.confirming_force_sync = true;
            return;
        }
        self.confirming_force_sync = false;
        let title = record.canonical_title.clone();
        self.set_status(format!("Syncing \"{title}\" to MAL in background..."));
        let (raw, duration, watched) = (
            record.path.unwrap_or(record.raw_title),
            record.duration_secs,
            record.watched_secs,
        );
        let (tx, rx) = std::sync::mpsc::channel();
        self.sync_rx = Some(rx);
        spawn_sync_task(tx, raw, title, duration, watched, force);
    }
}

fn spawn_sync_task(
    tx: std::sync::mpsc::Sender<Result<String, String>>,
    raw: String,
    title: String,
    duration: u64,
    watched: u64,
    force: bool,
) {
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move {
            let outcome =
                match MalHandler::sync_media_with_options(&raw, duration, watched, force).await {
                    Ok(Some(r)) => {
                        let ep = if r.episode > 0 {
                            format!("Ep {}", r.episode)
                        } else {
                            "OVA/Special".into()
                        };
                        Ok(format!(
                            "✔ Synced \"{}\" {ep} to MyAnimeList",
                            r.canonical_title
                        ))
                    }
                    Ok(None) => Err("Could not identify anime title/episode to sync".to_string()),
                    Err(e) => Err(format!("Sync error: {e}")),
                };
            let _ = tx.send(outcome);
        });
        return;
    }
    std::thread::spawn(move || {
        let mut cmd = std::process::Command::new("sys-chronicle-mal");
        cmd.arg("sync").arg(&raw);
        if force {
            cmd.arg("--force");
        }
        cmd.stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let outcome = match cmd.status() {
            Ok(s) if s.success() => Ok(format!("✔ Synced \"{title}\" to MyAnimeList")),
            Ok(s) => Err(format!("sys-chronicle-mal exited with status {s}")),
            Err(e) => Err(format!("Failed to execute sys-chronicle-mal: {e}")),
        };
        let _ = tx.send(outcome);
    });
}

#[cfg(test)]
mod tests;
