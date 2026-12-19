use super::*;

fn sample(ep: u32, watched: u64, dur: u64) -> AnimeSyncRecord {
    let watch_pct = if dur > 0 {
        (watched as f32 / dur as f32 * 100.0).min(100.0)
    } else {
        0.0
    };
    AnimeSyncRecord {
        raw_title: "raw".into(),
        canonical_title: "title".into(),
        episode: ep,
        path: None,
        duration_secs: dur,
        watched_secs: watched,
        position_secs: Some(watched),
        watch_pct,
        mal_anime_id: None,
        mal_current_ep: None,
        mal_total_episodes: None,
        mal_title: None,
        mal_title_en: None,
        mal_title_ja: None,
        mal_image_url: None,
        status: SyncStatus::Watching,
        last_updated: "2026-09-17 12:00:00".into(),
        intervals: vec![],
    }
}

#[test]
fn test_sync_status_badge() {
    assert_eq!(SyncStatus::Synced.badge().0, "✔ SYNCED");
    assert_eq!(
        SyncStatus::AheadOnMal { mal_episode: 6 }.badge().0,
        "⏩ MAL AHEAD"
    );
}

#[test]
fn test_anime_record_serialization() {
    let mut r = sample(4, 1200, 1440);
    r.status = SyncStatus::AheadOnMal { mal_episode: 6 };
    let json = serde_json::to_string(&r).expect("serialize");
    let parsed: AnimeSyncRecord = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(parsed.episode, 4);
    assert_eq!(parsed.status, SyncStatus::AheadOnMal { mal_episode: 6 });
}

#[test]
fn test_deduplicate_records() {
    let mut r1 = sample(0, 100, 300);
    r1.raw_title = "SP01.mkv".into();
    let mut r2 = r1.clone();
    r2.watched_secs = 200;
    let deduped = AnimeSyncHistory::deduplicate(vec![r1, r2]);
    assert_eq!(deduped.len(), 1);
    assert_eq!(deduped[0].watched_secs, 200);
}

#[test]
fn test_update_progress_monotonic_watched_secs() {
    let (raw, title, ep) = ("Test - 01.mkv", "Test", 1);
    AnimeSyncHistory::update_progress(raw, title, ep, None, 1000, 15).expect("updated");
    assert_eq!(
        AnimeSyncHistory::find_record(raw, title, ep)
            .expect("found")
            .watched_secs,
        15
    );

    AnimeSyncHistory::update_progress_full(ProgressUpdateParams {
        raw_title: raw,
        canonical_title: title,
        episode: ep,
        path: None,
        duration_secs: 1000,
        watched_secs: 1,
        position_secs: Some(1),
        intervals: &[],
    })
    .expect("updated");
    assert_eq!(
        AnimeSyncHistory::find_record(raw, title, ep)
            .expect("found")
            .watched_secs,
        15
    );
}

#[test]
fn test_upsert_does_not_regress_watched_progress() {
    use crate::monitor::timeline_tracker::PlaybackInterval;
    let raw = "Non Non Biyori - S01E08 [1080p].mkv";
    let title = "Non Non Biyori";
    let ep = 8;

    // Simulate a fully-watched record (written by the threshold handler)
    let mut full = sample(ep, 1437, 1437);
    full.raw_title = raw.into();
    full.canonical_title = title.into();
    full.watch_pct = 100.0;
    full.status = SyncStatus::ThresholdMet;
    full.intervals = vec![PlaybackInterval {
        start: 0,
        end: 1437,
    }];
    AnimeSyncHistory::upsert(full).expect("upsert full");

    // Simulate briefly re-opening the episode and upsert being called again
    let mut brief = sample(ep, 16, 1437);
    brief.raw_title = raw.into();
    brief.canonical_title = title.into();
    brief.watch_pct = 1.1;
    brief.status = SyncStatus::Watching;
    brief.intervals = vec![PlaybackInterval {
        start: 118,
        end: 134,
    }];
    AnimeSyncHistory::upsert(brief).expect("upsert brief");

    let record = AnimeSyncHistory::find_record(raw, title, ep).expect("found");
    assert!(
        record.watched_secs >= 1437,
        "watched_secs must not regress: got {}",
        record.watched_secs
    );
    assert!(
        record.watch_pct >= 100.0,
        "watch_pct must not regress: got {}",
        record.watch_pct
    );
    assert_eq!(
        record.status,
        SyncStatus::ThresholdMet,
        "status must not regress to Watching"
    );
}

#[test]
fn test_reopen_synced_episode_does_not_regress_status_or_pct() {
    use crate::monitor::timeline_tracker::PlaybackInterval;
    let raw = "Yuru Camp - S01E05 [1080p].mkv";
    let title = "Yuru Camp";
    let ep = 5;

    // Simulate already synced record
    let mut synced = sample(ep, 1422, 1422);
    synced.raw_title = raw.into();
    synced.canonical_title = title.into();
    synced.watch_pct = 100.0;
    synced.status = SyncStatus::Synced;
    synced.intervals = vec![PlaybackInterval {
        start: 0,
        end: 1422,
    }];
    AnimeSyncHistory::upsert(synced).expect("upsert synced");

    // Simulate reopening and playing only 6 seconds
    AnimeSyncHistory::update_progress_full(ProgressUpdateParams {
        raw_title: raw,
        canonical_title: title,
        episode: ep,
        path: None,
        duration_secs: 1422,
        watched_secs: 6,
        position_secs: Some(1422),
        intervals: &[PlaybackInterval {
            start: 1416,
            end: 1422,
        }],
    })
    .expect("update progress full");

    let record = AnimeSyncHistory::find_record(raw, title, ep).expect("found");
    assert_eq!(record.watched_secs, 1422);
    assert_eq!(record.watch_pct, 100.0);
    assert_eq!(record.status, SyncStatus::Synced);
}

#[test]
fn test_reconcile_and_sort_episodes_from_start_to_finish() {
    let mut ep8 = sample(8, 6, 1422);
    ep8.raw_title = "Yuru Camp - S02E08.mkv".into();
    ep8.canonical_title = "Yuru Camp".into();
    ep8.last_updated = "2026-09-29 16:53:35".into();

    let mut ep7 = sample(7, 1342, 1422);
    ep7.raw_title = "Yuru Camp - S02E07.mkv".into();
    ep7.canonical_title = "Yuru Camp".into();
    ep7.status = SyncStatus::Synced;
    ep7.mal_anime_id = Some(38474);
    ep7.mal_current_ep = Some(7);
    ep7.mal_total_episodes = Some(13);
    ep7.last_updated = "2026-09-29 16:52:52".into();

    let mut ep5 = sample(5, 6, 1422);
    ep5.raw_title = "Yuru Camp - S02E05.mkv".into();
    ep5.canonical_title = "Yuru Camp".into();
    ep5.status = SyncStatus::Watching;
    ep5.last_updated = "2026-09-29 15:48:51".into();

    let mut ep6 = sample(6, 1347, 1422);
    ep6.raw_title = "Yuru Camp - S02E06.mkv".into();
    ep6.canonical_title = "Yuru Camp".into();
    ep6.status = SyncStatus::Synced;
    ep6.mal_anime_id = Some(38474);
    ep6.mal_current_ep = Some(6);
    ep6.mal_total_episodes = Some(13);
    ep6.last_updated = "2026-09-29 16:23:05".into();

    // Input in arbitrary order: 8, 7, 5, 6
    let records = vec![ep8, ep7, ep5, ep6];
    let reconciled = AnimeSyncHistory::deduplicate(records);

    // Verify sorted from start to finish: 5, 6, 7, 8
    assert_eq!(reconciled.len(), 4);
    assert_eq!(reconciled[0].episode, 5);
    assert_eq!(reconciled[1].episode, 6);
    assert_eq!(reconciled[2].episode, 7);
    assert_eq!(reconciled[3].episode, 8);

    // Ep 5 should be reconciled as Synced because Ep 7 is Synced on MAL,
    // without fabricating 100% watched duration.
    assert_eq!(reconciled[0].status, SyncStatus::Synced);
    assert_eq!(reconciled[0].watched_secs, 6);
    assert!(reconciled[0].watch_pct < 1.0);
    assert_eq!(reconciled[0].mal_anime_id, Some(38474));
    assert_eq!(reconciled[0].mal_total_episodes, Some(13));

    // Ep 8 should inherit mal_anime_id and mal_total_episodes, but stay Watching
    assert_eq!(reconciled[3].status, SyncStatus::Watching);
    assert_eq!(reconciled[3].mal_anime_id, Some(38474));
    assert_eq!(reconciled[3].mal_total_episodes, Some(13));
}

#[test]
fn test_heals_previously_inflated_synced_record_from_intervals() {
    use crate::monitor::timeline_tracker::PlaybackInterval;
    let mut inflated = sample(1, 1451, 1451);
    inflated.canonical_title = "K-ON!".into();
    inflated.status = SyncStatus::Synced;
    inflated.watch_pct = 100.0;
    inflated.intervals = vec![
        PlaybackInterval { start: 0, end: 11 },
        PlaybackInterval { start: 24, end: 25 },
    ];

    let reconciled = AnimeSyncHistory::deduplicate(vec![inflated]);
    assert_eq!(reconciled[0].status, SyncStatus::Synced);
    assert_eq!(reconciled[0].watched_secs, 12);
    assert!(reconciled[0].watch_pct < 1.0);
}

#[test]
fn test_reconcile_real_user_history_file() {
    let path = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("~/.local/share"))
        .join("sys-chronicle")
        .join("anime_sync_history.json");

    if !path.exists() {
        return;
    }

    let content = std::fs::read_to_string(&path).expect("read real file");
    let records: Vec<AnimeSyncRecord> = serde_json::from_str(&content).expect("parse real records");
    let result = AnimeSyncHistory::deduplicate(records);

    println!("--- Reconciled Output from Real User History File ---");
    for (i, r) in result.iter().enumerate() {
        println!(
            "#{:02} {} Ep {:<2} {:>5.1}% [{}] mal_id={:?}",
            i + 1,
            r.canonical_title,
            r.episode,
            r.watch_pct,
            r.status.badge().0,
            r.mal_anime_id
        );
    }

    // The real user file grows over time, so assert structural invariants
    // instead of frozen record counts or episode numbers.
    assert!(!result.is_empty(), "reconciled history must not be empty");

    use std::collections::HashSet;
    let mut seen: HashSet<(String, u32)> = HashSet::new();
    for r in &result {
        assert!(
            r.watch_pct >= 0.0 && r.watch_pct <= 100.0,
            "watch_pct out of range for {}: {}",
            r.canonical_title,
            r.watch_pct
        );
        assert!(
            seen.insert((r.canonical_title.trim().to_lowercase(), r.episode)),
            "duplicate (title, episode) survived dedup: {} Ep {}",
            r.canonical_title,
            r.episode
        );
    }

    // Episodes of the same anime stay contiguous and ordered ascending.
    let mut index = 0;
    while index < result.len() {
        let key = result[index].canonical_title.trim().to_lowercase();
        let mut end = index;
        while end + 1 < result.len() && result[end + 1].canonical_title.trim().to_lowercase() == key
        {
            end += 1;
        }
        for pair in result[index..=end].windows(2) {
            assert!(
                pair[0].episode <= pair[1].episode,
                "episodes not ascending for {}: {} then {}",
                result[index].canonical_title,
                pair[0].episode,
                pair[1].episode
            );
        }
        index = end + 1;
    }
}

#[test]
fn test_distinct_season_folders_do_not_match() {
    let rec1 = sample_with_path(
        "/media/Anime/Non Non Biyori/Season 01/Non Non Biyori - S01E01.mkv",
        "Non Non Biyori",
        1,
    );
    let is_match = matches_record(
        &rec1,
        "/media/Anime/Non Non Biyori/Season 02/Non Non Biyori - S02E01.mkv",
        "Non Non Biyori",
        1,
    );
    assert!(!is_match, "Episodes in different seasons must not match!");
}

#[test]
fn test_ova_metadata_does_not_leak_to_numbered_season_episodes() {
    let mut ova = sample_with_path(
        "/media/Anime/Non Non Biyori/OVA/Non Non Biyori - OVA 01.mkv",
        "Non Non Biyori",
        1,
    );
    ova.mal_anime_id = Some(21667);
    ova.mal_title = Some("Non Non Biyori: Okinawa e Ikukoto ni Natta".into());
    ova.mal_total_episodes = Some(1);

    let ep1 = sample_with_path(
        "/media/Anime/Non Non Biyori/Season 02/Non Non Biyori - S02E01.mkv",
        "Non Non Biyori",
        1,
    );

    let reconciled = AnimeSyncHistory::deduplicate(vec![ova, ep1]);
    let s2_rec = reconciled
        .iter()
        .find(|r| r.raw_title.contains("Season 02"))
        .expect("season 2 record found");

    assert_ne!(
        s2_rec.mal_anime_id,
        Some(21667),
        "Season 2 episode must not inherit OVA MAL ID!"
    );
    assert_ne!(
        s2_rec.mal_title.as_deref(),
        Some("Non Non Biyori: Okinawa e Ikukoto ni Natta"),
        "Season 2 episode must not inherit OVA title!"
    );
}

#[test]
fn test_remove_record_deletes_only_exact_entry() {
    let ep1 = sample_with_path("/media/Anime/ShowA/ShowA - 01.mkv", "ShowA", 1);
    let ep2 = sample_with_path("/media/Anime/ShowA/ShowA - 02.mkv", "ShowA", 2);
    let priv1 = sample_with_path("/media/Private/Clip1.mp4", "Clip1", 0);
    let priv2 = sample_with_path("/media/Private/Clip2.mp4", "Clip2", 0);

    AnimeSyncHistory::save_all(&[ep1.clone(), ep2.clone(), priv1.clone(), priv2.clone()])
        .expect("save history");

    let removed = AnimeSyncHistory::remove_record(&priv1).expect("remove single");
    assert_eq!(removed, 1);

    let remaining = AnimeSyncHistory::load_all().expect("load history");
    assert_eq!(remaining.len(), 3);
    assert!(remaining.iter().all(|r| r.raw_title != priv1.raw_title));
    assert!(remaining.iter().any(|r| r.raw_title == priv2.raw_title));
    assert!(remaining.iter().any(|r| r.raw_title == ep1.raw_title));
    assert!(remaining.iter().any(|r| r.raw_title == ep2.raw_title));

    let _ = std::fs::remove_file(AnimeSyncHistory::storage_path());
}

#[test]
fn test_remove_group_deletes_entire_folder_only() {
    let p1 = sample_with_path("/media/Private/FolderA/part1.mp4", "FolderA", 0);
    let p2 = sample_with_path("/media/Private/FolderA/part2.mp4", "FolderA", 0);
    let other = sample_with_path("/media/Anime/Frieren/Frieren - 01.mkv", "Frieren", 1);

    let all = vec![p1.clone(), p2.clone(), other.clone()];
    assert_eq!(AnimeSyncHistory::count_group_matches(&all, &p1), 2);
    assert_eq!(AnimeSyncHistory::count_group_matches(&all, &other), 1);

    AnimeSyncHistory::save_all(&all).expect("save history");
    let removed = AnimeSyncHistory::remove_group(&p1).expect("remove group");
    assert_eq!(removed, 2);

    let remaining = AnimeSyncHistory::load_all().expect("load history");
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].canonical_title, "Frieren");

    let _ = std::fs::remove_file(AnimeSyncHistory::storage_path());
}

fn sample_with_path(path: &str, title: &str, ep: u32) -> AnimeSyncRecord {
    let mut r = sample(ep, 100, 1400);
    r.raw_title = path.into();
    r.path = Some(path.into());
    r.canonical_title = title.into();
    r
}
