//! The row of agents above the message box: what it names, how it fits a
//! narrow screen, and where a click lands.

use triton_code::agent_bar::{Bar, Spread, bar_row};
use triton_code::team::{Listed, State};
use triton_code::theme::{PLAIN, strip_ansi};

fn agents(named: &[(&str, State)]) -> Vec<Listed> {
    named.iter().enumerate().map(|(at, (name, state))| Listed { id: at as u64 + 1, name: (*name).to_string(), state: *state }).collect()
}

fn drawn(bar: Bar, room: usize) -> (String, Spread) {
    let (line, spread) = bar_row(&bar, room, &PLAIN);
    (strip_ansi(&line), spread)
}

#[test]
fn no_agents_means_no_names() {
    let (line, spread) = drawn(Bar { agents: &[], shown: None, focus: None }, 80);
    assert!(line.is_empty() && spread.is_empty());
}

#[test]
fn the_row_names_main_and_every_agent_with_what_it_does() {
    let list = agents(&[("ada", State::Working), ("bo", State::Idle), ("general", State::Done)]);
    let (line, spread) = drawn(Bar { agents: &list, shown: None, focus: None }, 80);
    assert_eq!(line, "  [main]   ada: working   bo: idle   general: done   ↓ choose");
    let at = |id: Option<u64>| spread.iter().find(|tab| tab.id == id).map(|tab| line.chars().skip(tab.from).take(tab.to - tab.from).collect::<String>());
    assert_eq!(at(None).as_deref(), Some("[main]"));
    assert_eq!(at(Some(2)).as_deref(), Some("bo: idle"));
    assert_eq!(spread.len(), 4);
}

#[test]
fn the_chat_on_screen_is_in_brackets_and_the_chosen_name_is_pointed_at_without_moving_the_others() {
    let list = agents(&[("ada", State::Asking), ("bo", State::Held)]);
    let (line, _) = drawn(Bar { agents: &list, shown: Some(1), focus: None }, 80);
    assert_eq!(line, "  main   [ada: asking]   bo: held   ↓ choose");
    let (chosen, spread) = drawn(Bar { agents: &list, shown: Some(1), focus: Some(Some(2)) }, 80);
    assert_eq!(chosen, "  main   [ada: asking] ▸ bo: held   ← → · enter opens");
    assert_eq!(spread.iter().map(|tab| tab.from).collect::<Vec<_>>(), [2, 9, 25]);
    let (first, _) = drawn(Bar { agents: &list, shown: None, focus: Some(None) }, 80);
    assert!(first.starts_with("▸ [main]   ada"), "{first}");
}

#[test]
fn names_that_do_not_fit_are_counted_and_the_chosen_one_is_always_shown() {
    let list = agents(&[("ada", State::Working), ("bo", State::Working), ("cy", State::Queued), ("general", State::Failed)]);
    let (line, spread) = drawn(Bar { agents: &list, shown: None, focus: None }, 36);
    assert_eq!(line, "  [main]   ada: working   +3 more");
    assert_eq!(spread.len(), 2);
    let (line, spread) = drawn(Bar { agents: &list, shown: None, focus: Some(Some(4)) }, 36);
    assert!(line.contains("▸ general: failed") && line.contains("+3 more"), "{line}");
    assert!(spread.iter().any(|tab| tab.id == Some(4)));
}

#[test]
fn a_name_too_long_for_the_screen_is_cut() {
    let list = agents(&[("a-very-long-helper-name-from-a-plugin", State::Stopped)]);
    let (line, spread) = drawn(Bar { agents: &list, shown: Some(1), focus: None }, 30);
    assert!(line.chars().count() <= 30, "{line}");
    assert!(spread.iter().all(|tab| tab.to <= 30) && spread.iter().any(|tab| tab.id == Some(1)), "{spread:?}");
}
