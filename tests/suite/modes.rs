//! The modes: their order under Shift+Tab and what each means to the engine.

use triton_code::args::{MODES, Mode};
use triton_code::modes::{Sandbox, engine_mode, mode_look, next_mode};
use triton_code::theme::Tone;

#[test]
fn shift_tab_goes_round_four_modes_and_never_lands_on_full_access() {
    let mut mode = Mode::Auto;
    let mut seen = Vec::new();
    for _ in 0..4 {
        mode = next_mode(mode);
        seen.push(mode);
    }
    assert_eq!(seen, [Mode::Supervised, Mode::Edits, Mode::Plan, Mode::Auto]);
    assert_eq!(next_mode(Mode::Full), Mode::Supervised);
    assert!(MODES.into_iter().all(|mode| next_mode(mode) != Mode::Full));
}

#[test]
fn full_access_is_red_and_every_mode_says_what_it_allows() {
    assert_eq!(mode_look(Mode::Full).tone, Tone::Bad);
    assert!(MODES.into_iter().all(|mode| !mode_look(mode).hint.is_empty()));
}

#[test]
fn supervised_and_plan_cannot_write_and_only_full_access_never_asks() {
    assert_eq!(engine_mode(Mode::Supervised).sandbox, Sandbox::ReadOnly);
    assert_eq!(engine_mode(Mode::Plan).sandbox, Sandbox::ReadOnly);
    assert_eq!(engine_mode(Mode::Edits).sandbox, Sandbox::Workspace);
    assert_eq!(engine_mode(Mode::Full).sandbox, Sandbox::Open);
    assert!(MODES.into_iter().all(|mode| engine_mode(mode).asks == (mode != Mode::Full)));
}

#[test]
fn only_auto_has_a_reviewer_and_only_plan_plans() {
    assert!(MODES.into_iter().all(|mode| engine_mode(mode).reviewed == (mode == Mode::Auto)));
    assert!(MODES.into_iter().all(|mode| engine_mode(mode).plan == (mode == Mode::Plan)));
}
