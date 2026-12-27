use anyhow::Result;
use regex::Regex;
use std::path::Path;

use super::gemini::GeminiParser;
use super::parser::AnimeInfo;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaClassification {
    AnimeEpisode(AnimeInfo),
    NonSyncable {
        title: String,
        content_type: String,
        reason: String,
    },
}

pub struct AnimeClassifier;

impl AnimeClassifier {
    fn extra_dir_classification(
        path: &Path,
        raw: &str,
        path_lower: &str,
    ) -> Option<MediaClassification> {
        let has_extra = path.components().any(|c| {
            matches!(
                c.as_os_str().to_string_lossy().to_lowercase().as_str(),
                "extra" | "extras" | "bonus" | "bonuses"
            )
        });
        if !has_extra {
            return None;
        }
        let content_type = if ["camping", "live", "interview", "event"]
            .iter()
            .any(|k| path_lower.contains(k))
        {
            "live_action"
        } else if ["nced", "ncop", "creditless"]
            .iter()
            .any(|k| path_lower.contains(k))
        {
            "creditless"
        } else if path_lower.contains("sp") || path_lower.contains("special") {
            "special"
        } else {
            "bonus"
        };
        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| raw.to_string());
        Some(MediaClassification::NonSyncable {
            title,
            content_type: content_type.to_string(),
            reason: "File located in bonus/extra directory".to_string(),
        })
    }

    pub fn check_local_heuristics(raw_path_or_title: &str) -> Option<MediaClassification> {
        let p = Path::new(raw_path_or_title);
        if let Some(res) =
            Self::extra_dir_classification(p, raw_path_or_title, &raw_path_or_title.to_lowercase())
        {
            return Some(res);
        }
        let filename = p
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_else(|| raw_path_or_title.to_string());
        let name_lower = filename.to_lowercase();
        let make = |ct: &str, reason: &str| {
            Some(MediaClassification::NonSyncable {
                title: filename.clone(),
                content_type: ct.to_string(),
                reason: reason.to_string(),
            })
        };
        if ["nced", "ncop", "creditless"]
            .iter()
            .any(|k| name_lower.contains(k))
        {
            return make("creditless", "Creditless opening / ending animation");
        }
        if name_lower.contains("menu.mkv")
            || name_lower.contains("menu.mp4")
            || name_lower.starts_with("menu ")
        {
            return make("bonus", "Disc navigation menu");
        }
        if ["trailer", "preview", "teaser"]
            .iter()
            .any(|k| name_lower.contains(k))
        {
            return make("bonus", "Promotional trailer or preview");
        }
        if Regex::new(r"(?i)(?:\[sp\d+\]|\bsp\d+\b)").is_ok_and(|re| re.is_match(&name_lower)) {
            let ct = if ["camping", "live", "interview"]
                .iter()
                .any(|k| name_lower.contains(k))
            {
                "live_action"
            } else {
                "special"
            };
            return make(ct, "Identified as a special/bonus feature clip");
        }
        None
    }

    pub async fn classify(
        raw_path_or_title: &str,
        gemini: Option<&GeminiParser>,
    ) -> Result<Option<MediaClassification>> {
        if let Some(res) = Self::check_local_heuristics(raw_path_or_title) {
            return Ok(Some(res));
        }

        if let Some(parser) = gemini {
            if let Ok(Some(ai_result)) = parser.classify(raw_path_or_title).await {
                if !ai_result.is_syncable_anime {
                    let title = ai_result
                        .title
                        .unwrap_or_else(|| raw_path_or_title.to_string());
                    let content_type = ai_result
                        .content_type
                        .unwrap_or_else(|| "special".to_string());
                    let reason = ai_result
                        .reason
                        .unwrap_or_else(|| "AI classified as non-syncable media".to_string());
                    return Ok(Some(MediaClassification::NonSyncable {
                        title,
                        content_type,
                        reason,
                    }));
                } else if let (Some(title), Some(episode)) = (ai_result.title, ai_result.episode) {
                    return Ok(Some(MediaClassification::AnimeEpisode(AnimeInfo {
                        title,
                        episode,
                        season: ai_result.season,
                    })));
                }
            }
        }

        if let Ok(overrides) = super::overrides::AnimeOverrides::load() {
            if let Some(ov) = overrides.lookup(raw_path_or_title) {
                let ep = super::parser::AnimeParser::parse(raw_path_or_title)
                    .map(|i| i.episode)
                    .unwrap_or_else(|| Self::extract_fallback_episode(raw_path_or_title));
                return Ok(Some(MediaClassification::AnimeEpisode(AnimeInfo {
                    title: ov.canonical_title.clone(),
                    episode: ep,
                    season: None,
                })));
            }
        }

        if let Some(info) = super::parser::AnimeParser::parse(raw_path_or_title) {
            return Ok(Some(MediaClassification::AnimeEpisode(info)));
        }

        Ok(None)
    }

    pub(crate) fn extract_fallback_episode(raw_path: &str) -> u32 {
        let Some(file_name) = Path::new(raw_path).file_name().and_then(|f| f.to_str()) else {
            return 1;
        };
        let Ok(re) = Regex::new(r"(?i)(?:ep|episode|e|ova|oad|sp)?\s*(\d{1,4})") else {
            return 1;
        };
        for cap in re.captures_iter(file_name) {
            let Some(m) = cap.get(1) else { continue };
            if let Ok(num) = m.as_str().parse::<u32>() {
                if num > 0 {
                    return num;
                }
            }
        }
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extra_directory_detected_as_non_syncable() {
        let path = "/home/user/Anime/Yuru Camp/EXTRA/Yuru Camp [SP05] Hanamori Yumiri First Time Camping - 01.mkv";
        let res = AnimeClassifier::check_local_heuristics(path);
        assert!(res.is_some());
        match res.unwrap() {
            MediaClassification::NonSyncable { content_type, .. } => {
                assert_eq!(content_type, "live_action");
            }
            _ => panic!("Expected NonSyncable"),
        }
    }

    #[test]
    fn test_creditless_detected_as_non_syncable() {
        let path = "[SubsPlease] Frieren - NCOP1 (1080p).mkv";
        let res = AnimeClassifier::check_local_heuristics(path);
        assert!(res.is_some());
        match res.unwrap() {
            MediaClassification::NonSyncable { content_type, .. } => {
                assert_eq!(content_type, "creditless");
            }
            _ => panic!("Expected NonSyncable"),
        }
    }

    #[test]
    fn test_standard_anime_not_flagged_by_heuristics() {
        let path = "/home/user/Anime/Yuru Camp/Yuru Camp - 01.mkv";
        let res = AnimeClassifier::check_local_heuristics(path);
        assert!(res.is_none());
    }
}
