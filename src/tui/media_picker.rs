use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use crate::mal::client::MalAnimeNode;
use crate::mal::{AnimeOverrides, MalAuth, MalClient};

/// Delay applied after the last keystroke before hitting the MAL API.
/// Prevents one network request per typed character.
const SEARCH_DEBOUNCE: Duration = Duration::from_millis(300);

struct SearchRequest {
    generation: u64,
    query: String,
}

/// Result handed back from the background search thread.
struct SearchOutcome {
    generation: u64,
    results: Vec<MalAnimeNode>,
    error: Option<String>,
}

/// Modal that lets the user pick the MAL entry a folder should map to.
pub struct MediaPickerState {
    pub visible: bool,
    pub query: String,
    pub results: Vec<MalAnimeNode>,
    pub selected: usize,
    pub searching: bool,
    pub status: Option<String>,
    pub(super) folder: Option<PathBuf>,
    generation: u64,
    pending_since: Option<Instant>,
    request_tx: Sender<SearchRequest>,
    outcome_rx: Receiver<SearchOutcome>,
}

impl MediaPickerState {
    pub fn new() -> Self {
        let (request_tx, request_rx) = mpsc::channel::<SearchRequest>();
        let (outcome_tx, outcome_rx) = mpsc::channel::<SearchOutcome>();
        std::thread::spawn(move || search_worker(request_rx, outcome_tx));

        Self {
            visible: false,
            query: String::new(),
            results: Vec::new(),
            selected: 0,
            searching: false,
            status: None,
            folder: None,
            generation: 0,
            pending_since: None,
            request_tx,
            outcome_rx,
        }
    }

    /// Open the modal for a folder, seeded with a starting search query.
    pub fn open(&mut self, folder: Option<PathBuf>, seed_query: &str) {
        self.visible = true;
        self.folder = folder;
        self.query = seed_query.to_string();
        self.results.clear();
        self.selected = 0;
        self.status = None;
        self.start_search();
    }

    pub fn close(&mut self) {
        self.visible = false;
        self.searching = false;
        self.pending_since = None;
    }

    pub fn push_char(&mut self, c: char) {
        self.query.push(c);
        self.start_search();
    }

    pub fn pop_char(&mut self) {
        self.query.pop();
        self.start_search();
    }

    /// Re-run the current query, bypassing the debounce. Bound to a dedicated
    /// key so the user can retry without editing the text.
    pub fn retry(&mut self) {
        self.start_search();
        self.pending_since = Some(Instant::now() - SEARCH_DEBOUNCE);
    }

    /// True when there is nothing to bind, so `Enter` should re-query instead.
    pub fn needs_query(&self) -> bool {
        self.results.is_empty()
    }

    pub fn select_next(&mut self) {
        if !self.results.is_empty() {
            self.selected = (self.selected + 1) % self.results.len();
        }
    }

    pub fn select_prev(&mut self) {
        if !self.results.is_empty() {
            self.selected = if self.selected == 0 {
                self.results.len() - 1
            } else {
                self.selected - 1
            };
        }
    }

    /// Mark the current query dirty and arm the debounce timer.
    fn start_search(&mut self) {
        let query = self.query.trim().to_string();
        self.results.clear();
        self.selected = 0;
        self.status = None;
        self.generation += 1;
        self.pending_since = None;
        if query.is_empty() {
            self.searching = false;
            return;
        }

        self.searching = true;
        self.pending_since = Some(Instant::now());
    }

    /// Dispatch the pending request once the quiet period has elapsed.
    pub fn tick(&mut self) {
        let Some(since) = self.pending_since else {
            return;
        };
        if since.elapsed() < SEARCH_DEBOUNCE {
            return;
        }
        self.pending_since = None;

        let query = self.query.trim().to_string();
        if query.is_empty() {
            self.searching = false;
            return;
        }

        let request = SearchRequest {
            generation: self.generation,
            query,
        };
        // The worker thread lives for the process lifetime, so a failed send
        // only happens during shutdown. Surface it instead of hanging.
        if self.request_tx.send(request).is_err() {
            self.searching = false;
            self.status = Some("Search worker stopped unexpectedly.".to_string());
        }
    }

    fn apply_search_outcome(&mut self, outcome: SearchOutcome) -> bool {
        if outcome.generation != self.generation {
            return false;
        }
        self.searching = false;
        self.results = outcome.results;
        self.selected = 0;
        if let Some(err) = outcome.error {
            self.status = Some(err);
        }
        true
    }

    fn handle_disconnect(&mut self) {
        if self.searching {
            self.searching = false;
            self.status = Some("Search worker stopped unexpectedly.".to_string());
        }
    }

    /// Collect a finished background search, if any. Call once per UI loop.
    pub fn poll(&mut self) {
        loop {
            let outcome = match self.outcome_rx.try_recv() {
                Ok(outcome) => outcome,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => return self.handle_disconnect(),
            };
            if self.apply_search_outcome(outcome) {
                return;
            }
        }
    }

    /// Persist the selected entry as the folder override.
    /// Returns a status message describing what happened.
    pub fn apply(&mut self) -> Option<String> {
        let Some(folder) = self.folder.clone() else {
            return Some("This record has no file path to bind.".to_string());
        };
        let Some(anime) = self.results.get(self.selected).cloned() else {
            return Some("Select a MyAnimeList entry first.".to_string());
        };

        let total = if anime.num_episodes > 0 {
            Some(anime.num_episodes)
        } else {
            None
        };

        let mut overrides = match AnimeOverrides::load() {
            Ok(o) => o,
            Err(e) => return Some(format!("Could not load overrides: {e}")),
        };
        overrides.set(&folder, anime.id, &anime.title, total);
        if let Err(e) = overrides.save() {
            return Some(format!("Could not save override: {e}"));
        }

        let meta = crate::mal::overrides::ReassignMetadata {
            mal_anime_id: anime.id,
            canonical_title: anime.title.clone(),
            total_episodes: total,
            mal_title: Some(anime.title.clone()),
            mal_title_en: anime
                .alternative_titles
                .as_ref()
                .and_then(|a| a.english.clone()),
            mal_title_ja: anime
                .alternative_titles
                .as_ref()
                .and_then(|a| a.japanese.clone()),
            mal_image_url: anime
                .main_picture
                .as_ref()
                .and_then(|p| p.best_url().map(String::from)),
        };
        let touched =
            crate::mal::overrides::reassign_history_with_meta(&folder, &meta).unwrap_or(0);
        self.close();
        Some(format!(
            "Bound {} -> {} ({}); updated {} record(s)",
            folder.display(),
            anime.id,
            anime.title,
            touched
        ))
    }
}

/// Single long-lived worker. Consumes requests in order and always replies
/// with the newest query it was handed, so no request is ever lost to a race.
fn search_worker(request_rx: Receiver<SearchRequest>, outcome_tx: Sender<SearchOutcome>) {
    let mut latest: Option<SearchRequest> = None;
    loop {
        if latest.is_none() {
            match request_rx.recv() {
                Ok(req) => latest = Some(req),
                Err(_) => return,
            }
        }

        // Drain anything queued while we were busy: only the newest matters.
        while let Ok(next) = request_rx.try_recv() {
            latest = Some(next);
        }

        let Some(req) = latest.take() else { continue };
        let (results, error) = search_blocking(&req.query);
        let outcome = SearchOutcome {
            generation: req.generation,
            results,
            error,
        };
        if outcome_tx.send(outcome).is_err() {
            return;
        }
    }
}

fn search_blocking(query: &str) -> (Vec<MalAnimeNode>, Option<String>) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => return (Vec::new(), Some(format!("Runtime error: {e}"))),
    };

    runtime.block_on(async {
        let mut config = match MalAuth::load_config() {
            Ok(c) => c,
            Err(e) => return (Vec::new(), Some(format!("MAL config error: {e}"))),
        };
        let token = match MalAuth::get_valid_token(&mut config).await {
            Ok(t) => t,
            Err(e) => return (Vec::new(), Some(format!("MAL auth error: {e}"))),
        };
        let client = match MalClient::new(token) {
            Ok(c) => c,
            Err(e) => return (Vec::new(), Some(format!("MAL client error: {e}"))),
        };
        match client.search_anime(query).await {
            Ok(results) => (results, None),
            Err(e) => (Vec::new(), Some(format!("Search failed: {e}"))),
        }
    })
}

pub use super::media_picker_view::render_media_picker;
