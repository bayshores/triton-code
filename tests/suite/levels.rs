//! The effort each gateway model takes, and which model and effort a helper
//! agent works with. The table is what the gateway did on 2026-11-28.

use triton_code::levels::{Pick, Wish, choices, helper_models, models_line, pick, sent, shown, takes, unasked};

const DEEPSEEK: &str = "api-deepseek-4.1-flash";
const GLM: &str = "api-glm-5.3";
const FLASH: &str = "api-glm-5.3-flash";
const MUSE: &str = "api-muse-glimmer-30b";

fn wish<'a>(model: Option<&'a str>, effort: Option<&'a str>) -> Wish<'a> {
    Wish { model, effort }
}

fn picked(model: &str, effort: Option<&str>) -> Pick {
    Pick { model: model.to_string(), effort: effort.map(str::to_string) }
}

#[test]
fn only_levels_a_model_really_takes_are_offered() {
    assert!(takes(DEEPSEEK, "low") && takes(DEEPSEEK, "high") && takes(GLM, "high") && takes(FLASH, "low"));
    // The gateway refuses these, and Muse ignores the setting.
    assert!(!takes(DEEPSEEK, "max") && !takes(DEEPSEEK, "medium") && !takes(MUSE, "low") && !takes("api-unknown", "high"));
    assert_eq!((sent(DEEPSEEK, Some("low")), sent(MUSE, Some("low")), sent(DEEPSEEK, None)), (Some("low"), None, None));
}

#[test]
fn the_effort_is_said_in_words_with_what_the_model_takes() {
    assert_eq!(shown(DEEPSEEK, None), "default (none is sent)");
    assert_eq!(shown(DEEPSEEK, Some("high")), "high");
    assert_eq!(shown(MUSE, Some("low")), "low, saved but not sent: api-muse-glimmer-30b does not take it");
    assert_eq!(choices(DEEPSEEK), "api-deepseek-4.1-flash takes: low, high. Change it: /effort low | high | default");
    assert_eq!(choices(MUSE), "api-muse-glimmer-30b takes no effort level.");
    let flash = choices(FLASH);
    assert!(flash.ends_with("\nOn this model, default thinks the longest, longer than high."), "{flash}");
}

#[test]
fn the_agent_is_told_the_helper_models_and_what_each_takes() {
    assert_eq!(helper_models(), [DEEPSEEK, FLASH, MUSE]);
    let expected = "Models (and the effort values each takes): api-deepseek-4.1-flash, called DeepSeek (low, high); \
api-glm-5.3-flash, called GLM Flash (low, high); api-muse-glimmer-30b, called Muse (none).";
    assert_eq!(models_line(), expected);
}

#[test]
fn a_helper_works_like_the_conversation_unless_something_asks_otherwise() {
    assert_eq!(unasked(Wish::default(), GLM, Some("high")), picked(GLM, Some("high")));
    assert_eq!(unasked(Wish::default(), MUSE, Some("high")), picked(MUSE, None));
    // A plugin's file may name a model of the table; other names mean the conversation's own.
    assert_eq!(unasked(wish(Some(FLASH), Some("low")), DEEPSEEK, Some("high")), picked(FLASH, Some("low")));
    for other in ["sonnet", "opus", "inherit", GLM, ""] {
        assert_eq!(unasked(wish(Some(other), None), DEEPSEEK, Some("low")), picked(DEEPSEEK, Some("low")), "{other}");
    }
    // The conversation's effort goes only with the conversation's model; a level the model does not take is left out.
    assert_eq!(unasked(wish(Some(FLASH), Some("max")), DEEPSEEK, Some("high")), picked(FLASH, None));
    assert_eq!(unasked(wish(None, Some("low")), DEEPSEEK, Some("high")), picked(DEEPSEEK, Some("low")));
}

#[test]
fn what_the_agent_asks_for_wins_over_the_helper_s_file_and_the_conversation() {
    let file = wish(Some(MUSE), Some("high"));
    assert_eq!(pick(wish(Some(FLASH), Some("low")), file, DEEPSEEK, Some("high")), Ok(picked(FLASH, Some("low"))));
    assert_eq!(pick(wish(Some(FLASH), None), file, DEEPSEEK, Some("low")), Ok(picked(FLASH, Some("high"))));
    assert_eq!(pick(wish(None, Some("low")), Wish::default(), DEEPSEEK, None), Ok(picked(DEEPSEEK, Some("low"))));
    // Empty is the same as left out, and the conversation's own model may always be named.
    assert_eq!(pick(wish(Some(""), Some(" ")), Wish::default(), DEEPSEEK, Some("low")), Ok(picked(DEEPSEEK, Some("low"))));
    assert_eq!(pick(wish(Some(GLM), None), file, GLM, None), Ok(picked(GLM, Some("high"))));
    assert_eq!((picked(FLASH, Some("low")).words(), picked(MUSE, None).words()), (format!("{FLASH}, effort low"), MUSE.to_string()));
}

#[test]
fn a_wrong_wish_is_answered_with_the_right_ones() {
    let wrong = pick(wish(Some("gpt-9"), None), Wish::default(), DEEPSEEK, None);
    let expected = "A helper agent cannot be given the model gpt-9. The models are: api-deepseek-4.1-flash, api-glm-5.3-flash, api-muse-glimmer-30b.";
    assert_eq!(wrong, Err(expected.to_string()));
    let max = pick(wish(None, Some("max")), Wish::default(), DEEPSEEK, None);
    assert_eq!(max, Err("api-deepseek-4.1-flash takes the effort low or high, not max.".to_string()));
    let muse = pick(wish(Some(MUSE), Some("low")), Wish::default(), DEEPSEEK, None);
    assert_eq!(muse, Err("api-muse-glimmer-30b takes no effort level: leave effort out.".to_string()));
}
