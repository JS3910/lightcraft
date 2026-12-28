//! The boxes themselves: their folds, and the settings kept for them.

use serde_json::json;

use super::{ask, has, rect, two_selected};

// Given the Keywords panel,
// when the title of Keywording or of the Keyword List is clicked,
// then that section folds shut and the other stays; a second click opens it, and what is folded is
// kept with the interface's settings.
#[test]
fn the_sections_fold_by_their_titles() {
    let (mut h, _) = two_selected();
    assert!(has(&h, "field:keyword") && has(&h, "field:keywordFilter"));
    let list_before = rect(&h, "field:keywordFilter").top();
    ask(&mut h, "ui.clickWidget", json!({"id": "section:keywording"}));
    assert!(!has(&h, "field:keyword") && !has(&h, "keywordChip:beach") && !has(&h, "kwSet:1"), "Keywording is shut");
    assert!(has(&h, "field:keywordFilter"), "the Keyword List stays");
    assert!(rect(&h, "field:keywordFilter").top() < list_before - 100.0);
    let saved = serde_json::to_string(&h.app.ui).unwrap();
    let back = serde_json::from_str::<crate::UiState>(&saved).unwrap().sanitized();
    assert!(back.section_folded("keywording") && !back.section_folded("keywordList"));
    assert!(!serde_json::from_str::<crate::UiState>("{}").unwrap().section_folded("keywording"), "settings from before: open");

    ask(&mut h, "ui.clickWidget", json!({"id": "section:keywordList"}));
    assert!(!has(&h, "field:keywordFilter") && !has(&h, "keywordCheck:beach"), "the Keyword List is shut");
    ask(&mut h, "ui.clickWidget", json!({"id": "section:keywording"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "section:keywordList"}));
    assert!(has(&h, "field:keyword") && has(&h, "field:keywordFilter") && has(&h, "keywordChip:beach"));
}

// Settings files with something else under the two new keys keep every other setting (and these
// two at their defaults): a wrong value used to discard the whole file.
#[test]
fn wrong_values_for_the_new_settings_keep_the_rest() {
    let ui: crate::UiState = serde_json::from_str(r#"{"foldedSections": "oops", "rightWidth": 300.0}"#).unwrap();
    assert!(!ui.section_folded("keywording") && ui.right_width == 300.0);
    let ui: crate::UiState =
        serde_json::from_str(r#"{"foldedSections": [1, "keywordList", null], "settings": {"keywordChips": "bogus", "filmNames": true}}"#).unwrap();
    assert!(ui.section_folded("keywordList") && !ui.section_folded("keywording"));
    assert_eq!(ui.settings.keyword_chips, crate::state::KeywordChips::Paths);
    assert!(ui.settings.film_names, "the other settings are read");
    let ui: crate::UiState = serde_json::from_str(r#"{"settings": {"keywordChips": "grouped"}}"#).unwrap();
    assert_eq!(ui.settings.keyword_chips, crate::state::KeywordChips::Grouped);
}
