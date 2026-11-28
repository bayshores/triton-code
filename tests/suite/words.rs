//! The rotating working words.

use serde_json::json;
use triton_code::words::{Word, own_words, pick_word, words_from};

fn word(doing: &str, done: &str) -> Word {
    Word { doing: doing.to_string(), done: done.to_string() }
}

#[test]
fn there_are_twelve_words_each_in_both_forms() {
    let words = own_words();
    assert_eq!(words.len(), 12);
    assert_eq!(words[0], word("Surfing", "Surfed"));
    assert!(words.iter().all(|word| word.doing.ends_with("ing") && !word.done.is_empty()));
}

#[test]
fn the_random_number_picks_the_word_and_the_highest_picks_the_last() {
    let words = own_words();
    assert_eq!(pick_word(&words, 0.0).doing, "Surfing");
    assert_eq!(pick_word(&words, 0.999).doing, "Anchoring");
    assert_eq!(pick_word(&words, 0.5).doing, "Trawling");
}

#[test]
fn a_list_in_the_settings_replaces_the_set_and_a_single_word_closes_with_worked() {
    let setting = json!(["Rowing", ["Fishing", "Fished"], 7, ""]);
    assert_eq!(words_from(Some(&setting)), vec![word("Rowing", "Worked"), word("Fishing", "Fished")]);
    assert_eq!(words_from(None), own_words());
    assert_eq!(words_from(Some(&json!([]))), own_words());
}
