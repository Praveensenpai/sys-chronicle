use chrono::Local;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::Instant;
use sysinfo::System;

use super::export::handle_export_modal_key;
use super::media_kitty;
use super::types::{ActiveTab, ExportModalState, TuiState};
use crate::monitor::metrics::AppDetail;

pub(super) fn handle_key_event(
    state: &mut TuiState,
    key: KeyEvent,
    visible_apps: &[AppDetail],
) -> bool {
    if let Some(target) = state.kill_modal_target.clone() {
        handle_kill_modal_key(state, key.code, &target);
        return false;
    }
    if state.export_modal.is_some() {
        handle_export_modal_key(key.code, &mut state.export_modal, &mut state.toast_message);
        return false;
    }
    if state.search_active {
        handle_search_key(state, key.code);
        return false;
    }
    if state.active_tab == ActiveTab::MediaSync {
        return handle_media_tab_key(state, key);
    }
    handle_standard_key(state, key.code, visible_apps)
}

fn handle_kill_modal_key(state: &mut TuiState, code: KeyCode, target: &AppDetail) {
    match code {
        KeyCode::Char('y') | KeyCode::Char('Y') => {
            let count = kill_app_processes(&mut state.sys, target);
            state.toast_message = Some((
                format!("✔ Terminated {count} instance(s) of '{}'", target.name),
                Instant::now(),
            ));
            state.kill_modal_target = None;
        }
        KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
            state.kill_modal_target = None;
        }
        _ => {}
    }
}

fn handle_search_key(state: &mut TuiState, code: KeyCode) {
    match code {
        KeyCode::Esc | KeyCode::Enter => state.search_active = false,
        KeyCode::Backspace => {
            state.search_query.pop();
        }
        KeyCode::Char(c) => state.search_query.push(c),
        _ => {}
    }
}

fn handle_media_picker_key(state: &mut TuiState, key: KeyEvent) {
    let picker = &mut state.media_picker_state;
    match key.code {
        KeyCode::Esc => picker.close(),
        KeyCode::Char('r') | KeyCode::Char('R')
            if key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            picker.retry();
        }
        KeyCode::Enter if picker.needs_query() => picker.retry(),
        KeyCode::Enter => {
            if let Some(msg) = picker.apply() {
                state.media_tab_state.refresh();
                state.media_tab_state.set_status(msg);
            }
        }
        KeyCode::Down | KeyCode::Tab => picker.select_next(),
        KeyCode::Up => picker.select_prev(),
        KeyCode::Backspace => picker.pop_char(),
        KeyCode::Char(c) => picker.push_char(c),
        _ => {}
    }
}

fn open_media_picker(state: &mut TuiState) {
    let record = state.media_tab_state.selected_record().cloned();
    let folder = record
        .as_ref()
        .and_then(|r| r.path.as_deref().or(Some(r.raw_title.as_str())))
        .map(std::path::Path::new)
        .map(|p| p.parent().unwrap_or(p).to_path_buf());
    let seed = record
        .as_ref()
        .map(|r| crate::mal::candidate::seed_query_from_title(&r.canonical_title))
        .filter(|s| !s.is_empty())
        .unwrap_or_default();
    state.media_picker_state.open(folder, &seed);
}

fn handle_media_tab_key(state: &mut TuiState, key: KeyEvent) -> bool {
    if state.media_picker_state.visible {
        handle_media_picker_key(state, key);
        return false;
    }
    if state.media_tab_state.confirming_force_sync {
        match key.code {
            KeyCode::Char('f') | KeyCode::Char('F') => state.media_tab_state.trigger_sync(true),
            KeyCode::Esc => state.media_tab_state.confirming_force_sync = false,
            _ => {}
        }
        return false;
    }
    if state.media_tab_state.confirming_delete {
        match key.code {
            KeyCode::Char('y' | 'Y' | 'd' | 'D') | KeyCode::Enter => {
                state.media_tab_state.delete_selected(false);
            }
            KeyCode::Char('a' | 'A') if state.media_tab_state.selected_group_count() > 1 => {
                state.media_tab_state.delete_selected(true);
            }
            KeyCode::Char('n' | 'N') | KeyCode::Esc => state.media_tab_state.cancel_delete(),
            _ => {}
        }
        return false;
    }
    match key.code {
        KeyCode::Char('q') => return true,
        KeyCode::Tab | KeyCode::Esc => {
            media_kitty::clear_kitty_graphics();
            state.active_tab = ActiveTab::Live;
        }
        KeyCode::Down | KeyCode::Char('j') => state.media_tab_state.select_next(),
        KeyCode::Up | KeyCode::Char('k') => state.media_tab_state.select_prev(),
        KeyCode::Enter if state.media_tab_state.is_load_more_selected() => {
            state.media_tab_state.load_more();
        }
        KeyCode::Char('l' | 'L') => state.media_tab_state.load_more(),
        KeyCode::Char('d' | 'D') | KeyCode::Delete => state.media_tab_state.request_delete(),
        KeyCode::Char('s' | 'S') | KeyCode::Enter => state.media_tab_state.trigger_sync(false),
        KeyCode::Char('f' | 'F') => state.media_tab_state.trigger_sync(true),
        KeyCode::Char('m' | 'M') => open_media_picker(state),
        KeyCode::Char('r' | 'R') => {
            state.media_tab_state.refresh();
            state
                .media_tab_state
                .set_status("Refreshed anime playback history.".into());
        }
        KeyCode::Char('g' | 'G') => state.media_tab_state.cycle_group_mode(),
        _ => {}
    }
    false
}

fn handle_standard_key(state: &mut TuiState, code: KeyCode, visible_apps: &[AppDetail]) -> bool {
    let current_sel = state.list_state.selected().unwrap_or(0);
    let visible_count = visible_apps.len();
    match code {
        KeyCode::Char('q') | KeyCode::Esc => return true,
        KeyCode::Tab => {
            state.active_tab = match state.active_tab {
                ActiveTab::Live => ActiveTab::Analytics,
                ActiveTab::Analytics => {
                    state.media_tab_state.refresh();
                    ActiveTab::MediaSync
                }
                ActiveTab::MediaSync => {
                    media_kitty::clear_kitty_graphics();
                    ActiveTab::Live
                }
            };
        }
        KeyCode::Char('/') => state.search_active = true,
        KeyCode::Char('K') => {
            if let Some(app) = visible_apps.get(current_sel) {
                state.kill_modal_target = Some(app.clone());
            }
        }
        KeyCode::Char('e' | 'E') => {
            state.export_modal = Some(ExportModalState::Menu { selected: 0 })
        }
        KeyCode::Char('p' | 'P') => {
            state.is_paused = !state.is_paused;
            state.paused_at = state.is_paused.then(Local::now);
        }
        KeyCode::Char('s' | 'S') => state.sort_metric = state.sort_metric.next(),
        KeyCode::Char('o' | 'O') => state.sort_order = state.sort_order.toggle(),
        KeyCode::Char('t' | 'T') => state.limit_mode = state.limit_mode.next(),
        KeyCode::Down | KeyCode::Char('j') if visible_count > 0 => {
            let next = if current_sel + 1 >= visible_count {
                0
            } else {
                current_sel + 1
            };
            state.list_state.select(Some(next));
        }
        KeyCode::Up | KeyCode::Char('k') if visible_count > 0 => {
            let prev = if current_sel == 0 {
                visible_count - 1
            } else {
                current_sel - 1
            };
            state.list_state.select(Some(prev));
        }
        _ => {}
    }
    false
}

fn kill_app_processes(sys: &mut System, target: &AppDetail) -> usize {
    sys.refresh_processes_specifics(sysinfo::ProcessRefreshKind::everything());
    let mut killed = 0;
    for p in sys.processes().values() {
        let (resolved_name, _, _) = crate::monitor::process::resolve_process_identity(p);
        if resolved_name == target.name && p.kill() {
            killed += 1;
        }
    }
    killed
}
