use anyhow::Result;
use chrono::{Local, NaiveDate};
use crossterm::event::KeyCode;
use std::process::{Command, Stdio};
use std::time::Instant;

use super::types::{ExportModalState, ExportPreset};
use crate::exporter::generate_ai_report;
use crate::logger::{ActivityEvent, LogWriter};

pub(super) fn copy_to_clipboard(text: &str) -> Result<()> {
    let mut child = Command::new("wl-copy").stdin(Stdio::piped()).spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        stdin.write_all(text.as_bytes())?;
    }
    child.wait()?;
    Ok(())
}

fn copy_report_toast(
    events: &[ActivityEvent],
    title: &str,
    label: &str,
    toast: &mut Option<(String, Instant)>,
) {
    let report = generate_ai_report(events, title);
    let msg = if copy_to_clipboard(&report).is_ok() {
        format!("✔ AI payload for {label} copied to clipboard!")
    } else {
        "❌ Failed to run wl-copy".to_string()
    };
    *toast = Some((msg, Instant::now()));
}

fn export_recent(days: usize, label: &str, toast: &mut Option<(String, Instant)>) {
    let Ok(events) = LogWriter::read_recent_events(days) else {
        return;
    };
    let now = Local::now();
    let start = (now - chrono::Duration::days(days as i64 - 1))
        .format("%Y-%m-%d")
        .to_string();
    let today = now.format("%Y-%m-%d").to_string();
    copy_report_toast(
        &events,
        &format!("Past {days} Days ({start} to {today})"),
        label,
        toast,
    );
}

pub(super) fn execute_export_preset(
    preset: ExportPreset,
    export_modal: &mut Option<ExportModalState>,
    toast: &mut Option<(String, Instant)>,
) {
    let now = Local::now();
    let today = now.format("%Y-%m-%d").to_string();
    match preset {
        ExportPreset::Today => {
            if let Ok(ev) = LogWriter::read_events_for_date(&today) {
                copy_report_toast(&ev, &format!("Today ({today})"), "Today", toast);
            }
            *export_modal = None;
        }
        ExportPreset::Yesterday => {
            let yest = (now - chrono::Duration::days(1))
                .format("%Y-%m-%d")
                .to_string();
            if let Ok(ev) = LogWriter::read_events_for_date(&yest) {
                copy_report_toast(&ev, &format!("Yesterday ({yest})"), "Yesterday", toast);
            }
            *export_modal = None;
        }
        ExportPreset::Last7Days => {
            export_recent(7, "Last 7 Days", toast);
            *export_modal = None;
        }
        ExportPreset::Last30Days => {
            export_recent(30, "Last 30 Days", toast);
            *export_modal = None;
        }
        ExportPreset::SpecificDate => {
            *export_modal = Some(ExportModalState::InputSpecificDate {
                input: today,
                error: None,
            });
        }
        ExportPreset::DateRange => {
            let start = (now - chrono::Duration::days(7))
                .format("%Y-%m-%d")
                .to_string();
            *export_modal = Some(ExportModalState::InputDateRange {
                start_input: start,
                end_input: today,
                editing_end: false,
                error: None,
            });
        }
    }
}

pub(super) fn handle_export_modal_key(
    code: KeyCode,
    export_modal: &mut Option<ExportModalState>,
    toast: &mut Option<(String, Instant)>,
) {
    let Some(state) = export_modal.clone() else {
        return;
    };
    match state {
        ExportModalState::Menu { selected } => handle_menu_key(code, selected, export_modal, toast),
        ExportModalState::InputSpecificDate { input, .. } => {
            handle_specific_date_key(code, input, export_modal, toast);
        }
        ExportModalState::InputDateRange {
            start_input,
            end_input,
            editing_end,
            ..
        } => {
            handle_date_range_key(
                code,
                start_input,
                end_input,
                editing_end,
                export_modal,
                toast,
            );
        }
    }
}

fn handle_menu_key(
    code: KeyCode,
    selected: usize,
    export_modal: &mut Option<ExportModalState>,
    toast: &mut Option<(String, Instant)>,
) {
    match code {
        KeyCode::Esc | KeyCode::Char('q') => *export_modal = None,
        KeyCode::Up | KeyCode::Char('k') => {
            let next = if selected == 0 {
                ExportPreset::ALL.len() - 1
            } else {
                selected - 1
            };
            *export_modal = Some(ExportModalState::Menu { selected: next });
        }
        KeyCode::Down | KeyCode::Char('j') => {
            *export_modal = Some(ExportModalState::Menu {
                selected: (selected + 1) % ExportPreset::ALL.len(),
            });
        }
        KeyCode::Char(c @ '1'..='6') => {
            execute_export_preset(
                ExportPreset::ALL[(c as u8 - b'1') as usize],
                export_modal,
                toast,
            );
        }
        KeyCode::Enter => execute_export_preset(ExportPreset::ALL[selected], export_modal, toast),
        _ => {}
    }
}

fn handle_specific_date_key(
    code: KeyCode,
    mut input: String,
    export_modal: &mut Option<ExportModalState>,
    toast: &mut Option<(String, Instant)>,
) {
    match code {
        KeyCode::Esc => *export_modal = Some(ExportModalState::Menu { selected: 4 }),
        KeyCode::Backspace => {
            input.pop();
            *export_modal = Some(ExportModalState::InputSpecificDate { input, error: None });
        }
        KeyCode::Char(c) if (c.is_ascii_digit() || c == '-') && input.len() < 10 => {
            input.push(c);
            *export_modal = Some(ExportModalState::InputSpecificDate { input, error: None });
        }
        KeyCode::Enter => submit_specific_date(input, export_modal, toast),
        _ => {}
    }
}

fn submit_specific_date(
    input: String,
    export_modal: &mut Option<ExportModalState>,
    toast: &mut Option<(String, Instant)>,
) {
    if NaiveDate::parse_from_str(&input, "%Y-%m-%d").is_err() {
        *export_modal = Some(ExportModalState::InputSpecificDate {
            input,
            error: Some("Invalid format! Use YYYY-MM-DD (e.g. 2026-08-18)".to_string()),
        });
        return;
    }
    match LogWriter::read_events_for_date(&input) {
        Ok(events) => {
            copy_report_toast(&events, &input, &input, toast);
            *export_modal = None;
        }
        Err(e) => {
            *export_modal = Some(ExportModalState::InputSpecificDate {
                input,
                error: Some(format!("Error reading logs: {e}")),
            });
        }
    }
}

fn handle_date_range_key(
    code: KeyCode,
    mut start_input: String,
    mut end_input: String,
    editing_end: bool,
    export_modal: &mut Option<ExportModalState>,
    toast: &mut Option<(String, Instant)>,
) {
    match code {
        KeyCode::Esc => *export_modal = Some(ExportModalState::Menu { selected: 5 }),
        KeyCode::Tab => {
            *export_modal = Some(ExportModalState::InputDateRange {
                start_input,
                end_input,
                editing_end: !editing_end,
                error: None,
            });
        }
        KeyCode::Backspace => {
            let target = if editing_end {
                &mut end_input
            } else {
                &mut start_input
            };
            target.pop();
            *export_modal = Some(ExportModalState::InputDateRange {
                start_input,
                end_input,
                editing_end,
                error: None,
            });
        }
        KeyCode::Char(c) if c.is_ascii_digit() || c == '-' => {
            let target = if editing_end {
                &mut end_input
            } else {
                &mut start_input
            };
            if target.len() < 10 {
                target.push(c);
            }
            *export_modal = Some(ExportModalState::InputDateRange {
                start_input,
                end_input,
                editing_end,
                error: None,
            });
        }
        KeyCode::Enter if !editing_end => {
            *export_modal = Some(ExportModalState::InputDateRange {
                start_input,
                end_input,
                editing_end: true,
                error: None,
            });
        }
        KeyCode::Enter => submit_date_range(start_input, end_input, export_modal, toast),
        _ => {}
    }
}

fn submit_date_range(
    start_input: String,
    end_input: String,
    export_modal: &mut Option<ExportModalState>,
    toast: &mut Option<(String, Instant)>,
) {
    let (Ok(s_date), Ok(e_date)) = (
        NaiveDate::parse_from_str(&start_input, "%Y-%m-%d"),
        NaiveDate::parse_from_str(&end_input, "%Y-%m-%d"),
    ) else {
        *export_modal = Some(ExportModalState::InputDateRange {
            start_input,
            end_input,
            editing_end: true,
            error: Some("Invalid dates! Format must be YYYY-MM-DD".to_string()),
        });
        return;
    };
    if s_date > e_date {
        *export_modal = Some(ExportModalState::InputDateRange {
            start_input,
            end_input,
            editing_end: true,
            error: Some("Start date cannot be after end date!".to_string()),
        });
        return;
    }
    match LogWriter::read_events_for_date_range(&start_input, &end_input) {
        Ok(events) => {
            let title = format!("{start_input} to {end_input}");
            copy_report_toast(&events, &title, &title, toast);
            *export_modal = None;
        }
        Err(e) => {
            *export_modal = Some(ExportModalState::InputDateRange {
                start_input,
                end_input,
                editing_end: true,
                error: Some(format!("Error reading logs: {e}")),
            });
        }
    }
}
