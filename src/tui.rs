use anyhow::Result;
use chrono::{DateTime, Local};
use crossterm::{
    event::{self, Event},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout, Rect},
    widgets::ListState,
    Terminal,
};
use std::collections::BTreeMap;
use std::io::stdout;
use std::time::{Duration, Instant};
use sysinfo::System;

use crate::logger::{ActivityEvent, LogWriter};
use crate::monitor::metrics::AppDetail;
use crate::monitor::{MetricsMonitor, PowerMonitor, WindowMonitor};

mod dashboard_tabs;
mod dashboard_view;
mod export;
mod export_view;
mod keys;
pub mod media_cover;
mod media_inspector;
pub mod media_kitty;
mod media_modal;
mod media_picker;
mod media_picker_view;
mod media_tab;
mod media_tab_view;
mod types;

use media_picker::MediaPickerState;
use media_tab::MediaTabState;
use types::{ActiveTab, LimitMode, ScreenTimeEntry, SortMetric, SortOrder, TuiState};

const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);
const ANALYTICS_INTERVAL: Duration = Duration::from_secs(5);
const FAST_POLL: Duration = Duration::from_millis(30);
const IDLE_POLL: Duration = Duration::from_millis(250);

fn truncate_name(name: &str, max_len: usize) -> String {
    if name.chars().count() > max_len {
        let truncated: String = name.chars().take(max_len.saturating_sub(2)).collect();
        format!("{truncated}..")
    } else {
        name.to_string()
    }
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vertical[1])[1]
}

fn compute_daily_screen_time() -> Vec<ScreenTimeEntry> {
    let today = Local::now().format("%Y-%m-%d").to_string();
    let Ok(events) = LogWriter::read_events_for_date(&today) else {
        return Vec::new();
    };
    if events.is_empty() {
        return Vec::new();
    }
    let mut duration_map: BTreeMap<String, i64> = BTreeMap::new();
    let mut window_events: Vec<(DateTime<Local>, String)> = Vec::new();
    for event in events {
        let ActivityEvent::WindowFocus {
            timestamp,
            app_class,
            duration_secs,
            ..
        } = event
        else {
            continue;
        };
        if let Some(dur) = duration_secs {
            *duration_map.entry(app_class).or_insert(0) += dur as i64;
        } else if let Ok(dt) = DateTime::parse_from_rfc3339(&timestamp) {
            window_events.push((dt.with_timezone(&Local::now().timezone()), app_class));
        }
    }
    for window in window_events.windows(2) {
        let diff_secs = (window[1].0 - window[0].0).num_seconds();
        if diff_secs > 0 && diff_secs < 600 {
            *duration_map.entry(window[0].1.clone()).or_insert(0) += diff_secs;
        }
    }
    let mut entries: Vec<ScreenTimeEntry> = duration_map
        .into_iter()
        .map(|(app_name, total_seconds)| ScreenTimeEntry {
            app_name,
            total_seconds,
        })
        .collect();
    entries.sort_by_key(|e| std::cmp::Reverse(e.total_seconds));
    entries
}

fn build_initial_state() -> TuiState {
    let mut sys = System::new_all();
    let cached_metrics = MetricsMonitor::sample_metrics(&mut sys);
    let mut list_state = ListState::default();
    list_state.select(Some(0));
    TuiState {
        sys,
        active_tab: ActiveTab::Live,
        is_paused: false,
        paused_at: None,
        limit_mode: LimitMode::Top10,
        sort_metric: SortMetric::Ram,
        sort_order: SortOrder::Descending,
        search_active: false,
        search_query: String::new(),
        kill_modal_target: None,
        export_modal: None,
        toast_message: None,
        media_tab_state: MediaTabState::new(),
        media_picker_state: MediaPickerState::new(),
        list_state,
        cached_window: WindowMonitor::get_current_window(),
        cached_power: PowerMonitor::read_current_state(),
        cached_metrics,
        cached_analytics: compute_daily_screen_time(),
        last_sample_at: Instant::now(),
        last_analytics_at: Instant::now(),
    }
}

fn refresh_samples(state: &mut TuiState) {
    if state.is_paused || state.active_tab == ActiveTab::MediaSync {
        return;
    }
    if state.last_sample_at.elapsed() >= SAMPLE_INTERVAL {
        state.cached_window = WindowMonitor::get_current_window();
        state.cached_power = PowerMonitor::read_current_state();
        state.cached_metrics = MetricsMonitor::sample_metrics(&mut state.sys);
        state.last_sample_at = Instant::now();
    }
    if state.active_tab == ActiveTab::Analytics
        && state.last_analytics_at.elapsed() >= ANALYTICS_INTERVAL
    {
        state.cached_analytics = compute_daily_screen_time();
        state.last_analytics_at = Instant::now();
    }
}

fn filter_and_sort_apps(state: &TuiState) -> Vec<AppDetail> {
    let mut apps = state.cached_metrics.app_details.clone();
    if !state.search_query.trim().is_empty() {
        let query = state.search_query.to_lowercase();
        apps.retain(|a| {
            a.name.to_lowercase().contains(&query)
                || a.exe_path.to_lowercase().contains(&query)
                || a.cmdline.to_lowercase().contains(&query)
        });
    }
    match (state.sort_metric, state.sort_order) {
        (SortMetric::Ram, SortOrder::Descending) => {
            apps.sort_by_key(|a| std::cmp::Reverse(a.ram_mb))
        }
        (SortMetric::Ram, SortOrder::Ascending) => apps.sort_by_key(|a| a.ram_mb),
        (SortMetric::Cpu, SortOrder::Descending) => {
            apps.sort_by(|a, b| b.cpu_pct.total_cmp(&a.cpu_pct))
        }
        (SortMetric::Cpu, SortOrder::Ascending) => {
            apps.sort_by(|a, b| a.cpu_pct.total_cmp(&b.cpu_pct))
        }
    }
    if let Some(lim) = state.limit_mode.limit() {
        apps.truncate(lim);
    }
    apps
}

fn poll_quit(state: &mut TuiState, visible_apps: &[AppDetail]) -> Result<bool> {
    let poll_wait = if state.media_tab_state.cover_cache.has_pending()
        || state.media_tab_state.sync_rx.is_some()
        || state.media_picker_state.visible
    {
        FAST_POLL
    } else {
        SAMPLE_INTERVAL
            .saturating_sub(state.last_sample_at.elapsed())
            .min(IDLE_POLL)
            .max(Duration::from_millis(16))
    };
    if !event::poll(poll_wait)? {
        return Ok(false);
    }
    let Event::Key(key) = event::read()? else {
        return Ok(false);
    };
    Ok(keys::handle_key_event(state, key, visible_apps))
}

pub fn run_status_tui() -> Result<()> {
    enable_raw_mode()?;
    let mut out = stdout();
    execute!(out, EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(out))?;
    let mut state = build_initial_state();

    loop {
        state.media_picker_state.poll();
        state.media_picker_state.tick();
        state.media_tab_state.tick();
        let now = Local::now();
        refresh_samples(&mut state);
        let visible_apps = filter_and_sort_apps(&state);
        if !visible_apps.is_empty() {
            let sel = state
                .list_state
                .selected()
                .unwrap_or(0)
                .min(visible_apps.len() - 1);
            state.list_state.select(Some(sel));
        }
        terminal.draw(|f| dashboard_view::render_tui(f, &mut state, &visible_apps, now))?;
        if poll_quit(&mut state, &visible_apps)? {
            break;
        }
    }

    media_kitty::clear_kitty_graphics();
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    Ok(())
}

fn format_relative_time(secs: i64) -> String {
    if secs < 60 {
        format!("{secs}s ago")
    } else {
        format!("{}m {}s ago", secs / 60, secs % 60)
    }
}

fn format_screen_time(secs: i64) -> String {
    let hours = secs / 3600;
    let mins = (secs % 3600) / 60;
    let s = secs % 60;
    if hours > 0 {
        format!("{hours}h {mins}m {s}s")
    } else if mins > 0 {
        format!("{mins}m {s}s")
    } else {
        format!("{s}s")
    }
}
