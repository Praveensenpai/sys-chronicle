use chrono::{DateTime, Local};
use ratatui::widgets::ListState;
use std::time::Instant;
use sysinfo::System;

use super::media_picker::MediaPickerState;
use super::media_tab::MediaTabState;
use crate::monitor::metrics::{AppDetail, MetricsSnapshot};
use crate::monitor::power::PowerState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ActiveTab {
    Live,
    Analytics,
    MediaSync,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LimitMode {
    Top10,
    Top25,
    All,
}

impl LimitMode {
    pub(super) fn next(self) -> Self {
        match self {
            LimitMode::Top10 => LimitMode::Top25,
            LimitMode::Top25 => LimitMode::All,
            LimitMode::All => LimitMode::Top10,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            LimitMode::Top10 => "10",
            LimitMode::Top25 => "25",
            LimitMode::All => "All",
        }
    }

    pub(super) fn limit(self) -> Option<usize> {
        match self {
            LimitMode::Top10 => Some(10),
            LimitMode::Top25 => Some(25),
            LimitMode::All => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SortMetric {
    Ram,
    Cpu,
}

impl SortMetric {
    pub(super) fn next(self) -> Self {
        match self {
            SortMetric::Ram => SortMetric::Cpu,
            SortMetric::Cpu => SortMetric::Ram,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            SortMetric::Ram => "RAM",
            SortMetric::Cpu => "CPU",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SortOrder {
    Descending,
    Ascending,
}

impl SortOrder {
    pub(super) fn toggle(self) -> Self {
        match self {
            SortOrder::Descending => SortOrder::Ascending,
            SortOrder::Ascending => SortOrder::Descending,
        }
    }

    pub(super) fn symbol(self) -> &'static str {
        match self {
            SortOrder::Descending => "↓",
            SortOrder::Ascending => "↑",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ExportPreset {
    Today,
    Yesterday,
    Last7Days,
    Last30Days,
    SpecificDate,
    DateRange,
}

impl ExportPreset {
    pub(super) const ALL: [ExportPreset; 6] = [
        ExportPreset::Today,
        ExportPreset::Yesterday,
        ExportPreset::Last7Days,
        ExportPreset::Last30Days,
        ExportPreset::SpecificDate,
        ExportPreset::DateRange,
    ];

    pub(super) fn label_with_date(self, now: DateTime<Local>) -> String {
        let today_str = now.format("%Y-%m-%d").to_string();
        match self {
            ExportPreset::Today => format!("1. Today ({today_str})"),
            ExportPreset::Yesterday => {
                let yest = now - chrono::Duration::days(1);
                format!("2. Yesterday ({})", yest.format("%Y-%m-%d"))
            }
            ExportPreset::Last7Days => {
                let start = now - chrono::Duration::days(6);
                format!(
                    "3. Last 7 Days (Week: {} -> {today_str})",
                    start.format("%Y-%m-%d")
                )
            }
            ExportPreset::Last30Days => {
                let start = now - chrono::Duration::days(29);
                format!(
                    "4. Last 30 Days (Month: {} -> {today_str})",
                    start.format("%Y-%m-%d")
                )
            }
            ExportPreset::SpecificDate => "5. Specific Date (Enter custom YYYY-MM-DD)".to_string(),
            ExportPreset::DateRange => "6. Custom Date Range (Enter Start & End dates)".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ExportModalState {
    Menu {
        selected: usize,
    },
    InputSpecificDate {
        input: String,
        error: Option<String>,
    },
    InputDateRange {
        start_input: String,
        end_input: String,
        editing_end: bool,
        error: Option<String>,
    },
}

pub(super) struct ScreenTimeEntry {
    pub(super) app_name: String,
    pub(super) total_seconds: i64,
}

pub(super) struct TuiState {
    pub(super) sys: System,
    pub(super) active_tab: ActiveTab,
    pub(super) is_paused: bool,
    pub(super) paused_at: Option<DateTime<Local>>,
    pub(super) limit_mode: LimitMode,
    pub(super) sort_metric: SortMetric,
    pub(super) sort_order: SortOrder,
    pub(super) search_active: bool,
    pub(super) search_query: String,
    pub(super) kill_modal_target: Option<AppDetail>,
    pub(super) export_modal: Option<ExportModalState>,
    pub(super) toast_message: Option<(String, Instant)>,
    pub(super) media_tab_state: MediaTabState,
    pub(super) media_picker_state: MediaPickerState,
    pub(super) list_state: ListState,
    pub(super) cached_window: Option<(String, String)>,
    pub(super) cached_power: Option<PowerState>,
    pub(super) cached_metrics: MetricsSnapshot,
    pub(super) cached_analytics: Vec<ScreenTimeEntry>,
    pub(super) last_sample_at: Instant,
    pub(super) last_analytics_at: Instant,
}
