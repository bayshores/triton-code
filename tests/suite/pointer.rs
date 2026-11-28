//! The mouse in the full-screen view.

use triton_code::dock::Spot;
use triton_code::pointer::{Mouse, Pointer, PointerAct};

fn rows() -> Vec<String> {
    vec!["alpha beta".to_string(), "gamma".to_string()]
}

fn at(row: usize, col: usize) -> Spot {
    Spot { row, col }
}

#[test]
fn the_wheel_scrolls_three_rows_and_one_click_is_a_click() {
    let mut pointer = Pointer::default();
    assert_eq!(pointer.handle(Mouse::Wheel(-1), at(0, 0), &rows(), 0), PointerAct::Scroll(-3));
    assert_eq!(pointer.handle(Mouse::Down, at(1, 2), &rows(), 0), PointerAct::None);
    assert_eq!(pointer.handle(Mouse::Up, at(1, 2), &rows(), 50), PointerAct::Click(at(1, 2)));
    assert_eq!(pointer.handle(Mouse::Up, at(1, 2), &rows(), 60), PointerAct::None, "a release without a press is nothing");
}

#[test]
fn a_drag_selects_and_copies_on_release() {
    let mut pointer = Pointer::default();
    pointer.handle(Mouse::Down, at(0, 6), &rows(), 0);
    assert_eq!(pointer.handle(Mouse::Drag, at(1, 2), &rows(), 10), PointerAct::None);
    assert!(pointer.selection.is_some());
    assert_eq!(pointer.handle(Mouse::Up, at(1, 2), &rows(), 20), PointerAct::Copy("beta\ngam".to_string()));
    pointer.clear();
    assert!(pointer.selection.is_none());
}

#[test]
fn two_clicks_take_a_word_and_three_the_row_and_a_slow_second_click_is_a_new_click() {
    let mut pointer = Pointer::default();
    let click = |pointer: &mut Pointer, now: u64| {
        pointer.handle(Mouse::Down, at(0, 7), &rows(), now);
        pointer.handle(Mouse::Up, at(0, 7), &rows(), now + 10)
    };
    assert_eq!(click(&mut pointer, 0), PointerAct::Click(at(0, 7)));
    assert_eq!(click(&mut pointer, 100), PointerAct::Copy("beta".to_string()));
    assert_eq!(click(&mut pointer, 200), PointerAct::Copy("alpha beta".to_string()));
    assert_eq!(click(&mut pointer, 2_000), PointerAct::Click(at(0, 7)));
    let mut blank = Pointer::default();
    blank.handle(Mouse::Down, at(0, 5), &rows(), 0);
    blank.handle(Mouse::Up, at(0, 5), &rows(), 10);
    blank.handle(Mouse::Down, at(0, 5), &rows(), 20);
    assert_eq!(blank.handle(Mouse::Up, at(0, 5), &rows(), 30), PointerAct::None, "two clicks on a space select nothing");
}
