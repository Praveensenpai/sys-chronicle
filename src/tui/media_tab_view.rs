use chrono::{Datelike, Local, NaiveDate, NaiveDateTime};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph},
    Frame,
};
use std::collections::HashMap;

use super::media_inspector::render_anime_inspector;
use super::media_modal::{render_delete_modal, render_force_sync_modal};
use super::media_tab::{GroupMode, MediaTabState};
use crate::mal::{AnimeSyncRecord, SyncStatus};

const TIMESTAMP_FMT: &str = "%Y-%m-%d %H:%M:%S";
const TITLE_COL_WIDTH: usize = 22;

pub(super) enum MediaRow {
    Header(String),
    Record(usize),
    LoadMore(usize),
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

pub(super) fn group_label(mode: GroupMode, ts: NaiveDateTime, today: NaiveDate) -> String {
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

pub(super) fn build_rows(
    records: &[AnimeSyncRecord],
    mode: GroupMode,
    today: NaiveDate,
) -> Vec<MediaRow> {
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
        format!("  {label}  "),
        Style::default()
            .fg(Color::Black)
            .bg(Color::Magenta)
            .add_modifier(Modifier::BOLD),
    )))
}

fn record_item(record: &AnimeSyncRecord, index: usize, is_sel: bool) -> ListItem<'static> {
    let cursor = if is_sel { "► " } else { "  " };
    let (badge_text, badge_color) = match &record.status {
        SyncStatus::AheadOnMal { mal_episode } => (format!("MAL: Ep {mal_episode}"), Color::Cyan),
        _ => (record.status.badge().0.to_string(), record.status.badge().1),
    };
    let raw_title = record
        .mal_title
        .as_deref()
        .unwrap_or(&record.canonical_title);
    let title_display = super::truncate_name(
        &super::media_inspector::clean_display_title(raw_title),
        TITLE_COL_WIDTH,
    );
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
            format!("{title_display:<width$} ", width = TITLE_COL_WIDTH),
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
            format!("[{badge_text}]"),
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

fn row_to_list_item(state: &MediaTabState, row: &MediaRow) -> (ListItem<'static>, bool) {
    match row {
        MediaRow::Header(label) => (header_item(label), false),
        MediaRow::Record(idx) => {
            let is_sel = *idx == state.selected_index;
            (record_item(&state.records[*idx], *idx, is_sel), is_sel)
        }
        MediaRow::LoadMore(rem) => {
            let is_sel = state.is_load_more_selected();
            (load_more_item(*rem, is_sel), is_sel)
        }
    }
}

fn build_list_items(
    state: &MediaTabState,
    rows: &[MediaRow],
) -> (Vec<ListItem<'static>>, Option<usize>) {
    let mut items = Vec::with_capacity(rows.len());
    let mut selected_row = None;
    for (row_index, row) in rows.iter().enumerate() {
        let (item, is_sel) = row_to_list_item(state, row);
        if is_sel {
            selected_row = Some(row_index);
        }
        items.push(item);
    }
    (items, selected_row)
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
    let (items, selected_row) = build_list_items(state, &rows);
    state.list_state.select(selected_row);
    let list = List::new(items)
        .block(block)
        .highlight_style(Style::default().bg(Color::Rgb(30, 35, 50)));
    f.render_stateful_widget(list, area, &mut state.list_state);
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
