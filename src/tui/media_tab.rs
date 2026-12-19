use chrono::{Datelike, Local, NaiveDate, NaiveDateTime};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
    Frame,
};
use std::collections::HashMap;
use std::time::Instant;

use super::media_inspector::render_anime_inspector;
use super::media_modal::{render_delete_modal, render_force_sync_modal};
use crate::mal::{AnimeSyncHistory, AnimeSyncRecord, MalHandler, SyncStatus};

const TIMESTAMP_FMT: &str = "%Y-%m-%d %H:%M:%S";
const TITLE_COL_WIDTH: usize = 22;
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

/// A rendered list entry: either a non-selectable group header, a record index, or Load More.
enum MediaRow {
    Header(String),
    Record(usize),
    LoadMore(usize),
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
        if self.selected_index + 1 < count {
            self.selected_index += 1;
        } else {
            self.selected_index = 0;
        }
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
        if self.selected_index > 0 {
            self.selected_index -= 1;
        } else {
            self.selected_index = count - 1;
        }
        if self.is_load_more_selected() {
            self.cover_cache.reset_rendered();
        }
        self.list_state.select(Some(self.selected_index));
    }

    pub fn selected_record(&self) -> Option<&AnimeSyncRecord> {
        if self.selected_index >= self.visible_count() {
            return None;
        }
        self.records.get(self.selected_index)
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
                let label = if removed == 1 {
                    format!("✔ Removed \"{clean}\" from history.")
                } else {
                    format!("✔ Removed {removed} entries for \"{clean}\" from history.")
                };
                self.set_status(label);
            }
            Ok(_) => {
                self.refresh();
                self.set_status("Entry was already removed from history.".into());
            }
            Err(err) => {
                self.set_status(format!("✖ Failed to remove history: {err}"));
            }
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
        self.set_status(format!("Syncing \"{}\" to MAL in background...", title));

        let raw = record.path.unwrap_or(record.raw_title);
        let duration = record.duration_secs;
        let watched = record.watched_secs;

        let (tx, rx) = std::sync::mpsc::channel();
        self.sync_rx = Some(rx);

        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let res = MalHandler::sync_media_with_options(&raw, duration, watched, force).await;
                let outcome = match res {
                    Ok(Some(r)) => {
                        let ep_label = if r.episode > 0 {
                            format!("Ep {}", r.episode)
                        } else {
                            "OVA/Special".to_string()
                        };
                        Ok(format!(
                            "✔ Synced \"{}\" {ep_label} to MyAnimeList",
                            r.canonical_title
                        ))
                    }
                    Ok(None) => Err("Could not identify anime title/episode to sync".to_string()),
                    Err(e) => Err(format!("Sync error: {e}")),
                };
                let _ = tx.send(outcome);
            });
        } else {
            std::thread::spawn(move || {
                let mut cmd = std::process::Command::new("sys-chronicle-mal");
                cmd.arg("sync").arg(&raw);
                if force {
                    cmd.arg("--force");
                }
                cmd.stdout(std::process::Stdio::null());
                cmd.stderr(std::process::Stdio::null());
                let status = cmd.status();
                let outcome = match status {
                    Ok(s) if s.success() => Ok(format!("✔ Synced \"{title}\" to MyAnimeList")),
                    Ok(s) => Err(format!("sys-chronicle-mal exited with status {s}")),
                    Err(e) => Err(format!("Failed to execute sys-chronicle-mal: {e}")),
                };
                let _ = tx.send(outcome);
            });
        }
    }
}

fn first_of_week(date: NaiveDate) -> NaiveDate {
    date - chrono::Duration::days(date.weekday().num_days_from_monday() as i64)
}

fn first_of_month(date: NaiveDate) -> NaiveDate {
    NaiveDate::from_ymd_opt(date.year(), date.month(), 1).unwrap_or(date)
}

fn weeks_between(today: NaiveDate, date: NaiveDate) -> i64 {
    (first_of_week(today) - first_of_week(date)).num_days() / 7
}

fn months_between(today: NaiveDate, date: NaiveDate) -> i32 {
    let a = first_of_month(today);
    let b = first_of_month(date);
    (a.year() - b.year()) * 12 + a.month() as i32 - b.month() as i32
}

fn group_label(mode: GroupMode, ts: NaiveDateTime, today: NaiveDate) -> String {
    let date = ts.date();
    match mode {
        GroupMode::Flat => "All Sessions".to_string(),
        GroupMode::Day => match (today - date).num_days() {
            0 => "Today".to_string(),
            1 => "Yesterday".to_string(),
            _ => date.format("%A, %d %b %Y").to_string(),
        },
        GroupMode::Week => match weeks_between(today, date) {
            0 => format!("This Week (from {})", first_of_week(today).format("%d %b")),
            1 => format!("Last Week (from {})", first_of_week(date).format("%d %b")),
            _ => format!("Week of {}", first_of_week(date).format("%d %b %Y")),
        },
        GroupMode::Month => match months_between(today, date) {
            0 => "This Month".to_string(),
            1 => "Last Month".to_string(),
            _ => date.format("%B %Y").to_string(),
        },
    }
}

fn parse_timestamp(ts: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(ts, TIMESTAMP_FMT).ok()
}

/// Latest activity timestamp per anime so all episodes of one show stay in a single bucket.
fn anime_latest_activity(records: &[AnimeSyncRecord]) -> HashMap<String, NaiveDateTime> {
    let mut latest: HashMap<String, NaiveDateTime> = HashMap::new();
    for record in records {
        let Some(ts) = parse_timestamp(&record.last_updated) else {
            continue;
        };
        let key = record.canonical_title.trim().to_lowercase();
        latest
            .entry(key)
            .and_modify(|existing| {
                if ts > *existing {
                    *existing = ts;
                }
            })
            .or_insert(ts);
    }
    latest
}

fn build_rows(records: &[AnimeSyncRecord], mode: GroupMode, today: NaiveDate) -> Vec<MediaRow> {
    if mode == GroupMode::Flat {
        return (0..records.len()).map(MediaRow::Record).collect();
    }

    let latest = anime_latest_activity(records);
    let mut rows = Vec::with_capacity(records.len() + 8);
    let mut current: Option<String> = None;

    for (index, record) in records.iter().enumerate() {
        let key = record.canonical_title.trim().to_lowercase();
        let label = latest
            .get(&key)
            .copied()
            .or_else(|| parse_timestamp(&record.last_updated))
            .map(|ts| group_label(mode, ts, today))
            .unwrap_or_else(|| "Unknown Date".to_string());

        if current.as_deref() != Some(label.as_str()) {
            rows.push(MediaRow::Header(label.clone()));
            current = Some(label);
        }
        rows.push(MediaRow::Record(index));
    }

    rows
}

fn header_item(label: &str) -> ListItem<'static> {
    ListItem::new(Line::from(Span::styled(
        format!("  {}  ", label),
        Style::default()
            .fg(Color::Black)
            .bg(Color::Magenta)
            .add_modifier(Modifier::BOLD),
    )))
}

fn record_item(record: &AnimeSyncRecord, index: usize, is_sel: bool) -> ListItem<'static> {
    let cursor = if is_sel { "► " } else { "  " };

    let (badge_text, badge_color) = match &record.status {
        SyncStatus::AheadOnMal { mal_episode } => (format!("MAL: Ep {}", mal_episode), Color::Cyan),
        _ => (record.status.badge().0.to_string(), record.status.badge().1),
    };

    let raw_title = record
        .mal_title
        .as_deref()
        .unwrap_or(&record.canonical_title);
    let title_clean = super::media_inspector::clean_display_title(raw_title);
    let title_display = super::truncate_name(&title_clean, TITLE_COL_WIDTH);

    ListItem::new(Line::from(vec![
        Span::styled(
            cursor,
            Style::default().fg(if is_sel {
                Color::Yellow
            } else {
                Color::DarkGray
            }),
        ),
        Span::styled(
            format!("#{:02} ", index + 1),
            Style::default().fg(Color::DarkGray),
        ),
        Span::styled(
            format!("{:<width$} ", title_display, width = TITLE_COL_WIDTH),
            Style::default()
                .fg(if is_sel { Color::White } else { Color::Gray })
                .add_modifier(if is_sel {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        ),
        Span::styled(
            format!("Ep {:<2} ", record.episode),
            Style::default().fg(Color::Yellow),
        ),
        Span::styled(
            format!("{:>5.1}% ", record.watch_pct),
            Style::default().fg(if record.watch_pct >= 80.0 {
                Color::Green
            } else {
                Color::Blue
            }),
        ),
        Span::styled(
            format!("[{}]", badge_text),
            Style::default()
                .fg(badge_color)
                .add_modifier(Modifier::BOLD),
        ),
    ]))
}

fn load_more_item(remaining: usize, is_sel: bool) -> ListItem<'static> {
    let cursor = if is_sel { "► " } else { "  " };
    let hint = if is_sel { "[Enter / l]" } else { "[l]" };
    let fg = if is_sel { Color::Yellow } else { Color::Cyan };
    ListItem::new(Line::from(vec![
        Span::styled(cursor, Style::default().fg(fg)),
        Span::styled(
            format!("+ Load more ({remaining} remaining) "),
            Style::default().fg(fg).add_modifier(Modifier::BOLD),
        ),
        Span::styled(hint, Style::default().fg(Color::DarkGray)),
    ]))
}

fn render_empty_media(f: &mut Frame, area: Rect, block: Block<'_>) {
    let empty_msg = Paragraph::new(vec![
        Line::from(""),
        Line::from(Span::styled(
            "  No media playback history found.",
            Style::default().fg(Color::DarkGray),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "  ▶ Play an anime episode in MPV to track unique watch coverage.",
            Style::default().fg(Color::Gray),
        )),
        Line::from(Span::styled(
            "  ⚡ Once you reach 80% coverage, it automatically logs to MyAnimeList.",
            Style::default().fg(Color::Yellow),
        )),
    ])
    .block(block);
    f.render_widget(empty_msg, area);
}

pub fn render_media_tab(f: &mut Frame, area: Rect, state: &mut MediaTabState) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
        .split(area);

    render_anime_list(f, chunks[0], state);
    render_anime_inspector(f, chunks[1], state);

    if state.confirming_force_sync {
        render_force_sync_modal(f, area, state);
    } else if state.confirming_delete {
        render_delete_modal(f, area, state);
    }
}

fn render_anime_list(f: &mut Frame, area: Rect, state: &mut MediaTabState) {
    let visible = state.visible_count();
    let total = state.records.len();
    let remaining = state.remaining_count();
    let count_label = if remaining > 0 {
        format!("{visible}/{total}")
    } else {
        format!("{total}")
    };
    let block = Block::default()
        .title(format!(
            " 🎬 Anime & Media Chronicle ({count_label}) [Group: {} (g)] ",
            state.group_mode.label()
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));

    if state.records.is_empty() {
        render_empty_media(f, area, block);
        return;
    }

    let mut rows = build_rows(
        &state.records[..visible],
        state.group_mode,
        Local::now().date_naive(),
    );
    if remaining > 0 {
        rows.push(MediaRow::LoadMore(remaining));
    }

    let mut items: Vec<ListItem> = Vec::with_capacity(rows.len());
    let mut selected_row = None;

    for (row_index, row) in rows.iter().enumerate() {
        match row {
            MediaRow::Header(label) => items.push(header_item(label)),
            MediaRow::Record(record_index) => {
                let is_sel = *record_index == state.selected_index;
                if is_sel {
                    selected_row = Some(row_index);
                }
                items.push(record_item(
                    &state.records[*record_index],
                    *record_index,
                    is_sel,
                ));
            }
            MediaRow::LoadMore(rem) => {
                let is_sel = state.is_load_more_selected();
                if is_sel {
                    selected_row = Some(row_index);
                }
                items.push(load_more_item(*rem, is_sel));
            }
        }
    }

    state.list_state.select(selected_row);

    let list = List::new(items)
        .block(block)
        .highlight_style(Style::default().bg(Color::Rgb(30, 35, 50)));

    f.render_stateful_widget(list, area, &mut state.list_state);
}

#[cfg(test)]
mod tests;
