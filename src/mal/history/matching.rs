use std::path::Path;

use super::model::AnimeSyncRecord;

fn normalize_for_match(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn matches_record(
    r: &AnimeSyncRecord,
    raw_title: &str,
    canonical_title: &str,
    episode: u32,
) -> bool {
    if r.raw_title == raw_title || r.path.as_deref() == Some(raw_title) {
        return true;
    }
    let p_a = r.path.as_deref().unwrap_or(&r.raw_title);
    if p_a.contains('/') && raw_title.contains('/') {
        if let (Some(pa), Some(pb)) = (Path::new(p_a).parent(), Path::new(raw_title).parent()) {
            if !pa.as_os_str().is_empty() && !pb.as_os_str().is_empty() && pa != pb {
                return false;
            }
        }
    }
    let file_b = Path::new(raw_title).file_name();
    let file_matches = file_b.is_some()
        && (Path::new(&r.raw_title).file_name() == file_b
            || r.path.as_deref().map(Path::new).and_then(Path::file_name) == file_b);
    if file_matches {
        return true;
    }
    if (episode > 0 || r.episode > 0) && r.episode != episode {
        return false;
    }
    if episode == 0 || r.episode == 0 {
        return false;
    }
    let n1 = normalize_for_match(&r.canonical_title);
    !n1.is_empty() && n1 == normalize_for_match(canonical_title)
}

fn parent_folder(record: &AnimeSyncRecord) -> Option<&Path> {
    let raw = record.path.as_deref().unwrap_or(&record.raw_title);
    if !raw.contains('/') {
        return None;
    }
    let parent = Path::new(raw).parent()?;
    (!parent.as_os_str().is_empty()).then_some(parent)
}

pub(super) fn is_exact_record(r: &AnimeSyncRecord, target: &AnimeSyncRecord) -> bool {
    r.raw_title == target.raw_title
        && r.path == target.path
        && r.episode == target.episode
        && r.canonical_title == target.canonical_title
}

pub(super) fn belongs_to_same_group(r: &AnimeSyncRecord, target: &AnimeSyncRecord) -> bool {
    if is_exact_record(r, target) {
        return true;
    }
    if let (Some(pa), Some(pb)) = (parent_folder(r), parent_folder(target)) {
        return pa == pb;
    }
    if let (Some(id_a), Some(id_b)) = (r.mal_anime_id, target.mal_anime_id) {
        if id_a == id_b {
            return true;
        }
    }
    let n1 = normalize_for_match(&r.canonical_title);
    !n1.is_empty() && n1 == normalize_for_match(&target.canonical_title)
}
