use super::*;
use crate::mal::client::{AlternativeTitles, UserListStatus};

fn make_node(id: u64, title: &str, media_type: &str, in_list: bool) -> MalAnimeNode {
    MalAnimeNode {
        id,
        title: title.to_string(),
        main_picture: None,
        num_episodes: 12,
        media_type: Some(media_type.to_string()),
        alternative_titles: None,
        my_list_status: if in_list {
            Some(UserListStatus {
                status: Some("watching".into()),
                num_episodes_watched: 0,
            })
        } else {
            None
        },
    }
}

#[test]
fn test_selects_season_1_over_season_2_when_no_season_specified() {
    let candidates = vec![
        make_node(38474, "Yuru Camp△ Season 2", "tv", false),
        make_node(34798, "Yuru Camp△", "tv", true),
        make_node(53410, "Yuru Camp△ Season 3", "tv", false),
        make_node(38475, "Yuru Camp△ Movie", "movie", false),
    ];

    let best = select_best_candidate(&candidates, "Yuru Camp", None);
    assert_eq!(best.unwrap().id, 34798);
}

#[test]
fn test_selects_season_2_when_target_season_specified() {
    let candidates = vec![
        make_node(34798, "Yuru Camp△", "tv", true),
        make_node(38474, "Yuru Camp△ Season 2", "tv", false),
        make_node(53410, "Yuru Camp△ Season 3", "tv", false),
    ];

    let best = select_best_candidate(&candidates, "Yuru Camp", Some(2));
    assert_eq!(best.unwrap().id, 38474);
}

#[test]
fn test_special_never_beats_real_season_3() {
    let mut real = make_node(53410, "Yuru Camp△ Season 3", "tv", false);
    real.alternative_titles = Some(AlternativeTitles {
        synonyms: vec!["Yuru Camp 3rd Season".into()],
        english: Some("Laid-Back Camp Season 3".into()),
        japanese: None,
    });
    let candidates = vec![
        make_node(58855, "Yuru Camp△ Season 3 Specials", "special", false),
        real,
    ];

    let best = select_best_candidate(&candidates, "Laid-Back Camp", Some(3));
    assert_eq!(best.unwrap().id, 53410);
}

#[test]
fn test_special_only_candidate_for_season_returns_none() {
    let candidates = vec![make_node(
        58855,
        "Yuru Camp△ Season 3 Specials",
        "special",
        false,
    )];

    assert!(select_best_candidate(&candidates, "Laid-Back Camp", Some(3)).is_none());
}

#[test]
fn test_movie_never_matches_series_query() {
    let candidates = vec![make_node(38475, "Yuru Camp△ Movie", "movie", false)];

    assert!(select_best_candidate(&candidates, "Yuru Camp", Some(3)).is_none());
}

#[test]
fn test_query_builder_adds_season_and_dedupes() {
    let queries = build_search_queries("Laid-Back Camp", Some(3));
    assert_eq!(
        queries,
        vec![
            "Laid-Back Camp".to_string(),
            "Laid-Back Camp Season 3".to_string()
        ]
    );

    let already = build_search_queries("Yuru Camp Season 3", Some(3));
    assert_eq!(already, vec!["Yuru Camp Season 3".to_string()]);

    assert!(build_search_queries("   ", Some(3)).is_empty());
}

#[test]
fn test_synonym_matches_base_title() {
    let mut node = make_node(53410, "Yuru Camp△ Season 3", "tv", false);
    node.alternative_titles = Some(AlternativeTitles {
        synonyms: vec!["Laid-Back Camp 3rd Season".into()],
        english: None,
        japanese: None,
    });
    let candidates = vec![node];

    let best = select_best_candidate(&candidates, "Laid-Back Camp", Some(3));
    assert_eq!(best.unwrap().id, 53410);
}

#[test]
fn seed_query_drops_year_and_dangling_article() {
    assert_eq!(
        seed_query_from_title("Laid-Back Camp the Movie (2022)"),
        "laid back camp"
    );
    assert_eq!(seed_query_from_title("Yuru Camp△ Season 2"), "yuru camp");
    assert_eq!(seed_query_from_title(""), "");
}

#[test]
fn seed_query_strips_filename_and_release_tags() {
    assert_eq!(
        seed_query_from_title("Laid-Back Camp - The Movie (2022) [Japanese] [1080p].mkv"),
        "laid back camp"
    );
    assert_eq!(
        seed_query_from_title("Laid-Back Camp - S03E01 [Japanese] [1080p].mkv"),
        "laid back camp"
    );
    assert_eq!(seed_query_from_title("Yuru Camp△ Season 2"), "yuru camp");
}
