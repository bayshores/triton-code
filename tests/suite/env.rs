//! Environment variables as a lookup.

use triton_code::env::Env;

#[test]
fn a_variable_is_read_and_an_empty_one_does_not_count_as_filled() {
    let env = Env::of(&[("A", "1"), ("EMPTY", "")]);
    assert_eq!((env.get("A"), env.get("EMPTY"), env.get("MISSING")), (Some("1"), Some(""), None));
    assert_eq!((env.filled("A"), env.filled("EMPTY")), (Some("1"), None));
}

#[test]
fn the_home_folder_is_home_or_on_windows_userprofile() {
    assert_eq!(Env::of(&[("HOME", "/home/x"), ("USERPROFILE", r"C:\Users\x")]).home(), Some("/home/x"));
    assert_eq!(Env::of(&[("HOME", ""), ("USERPROFILE", r"C:\Users\x")]).home(), Some(r"C:\Users\x"));
    assert_eq!(Env::of(&[]).home(), None);
}

#[test]
fn lookup_can_match_variable_names_without_case_as_on_windows() {
    let env = Env::of(&[("UserProfile", r"C:\Users\x"), ("Path", "/bin")]);
    assert_eq!(env.lookup("USERPROFILE", false), None);
    assert_eq!(env.lookup("USERPROFILE", true), Some(r"C:\Users\x"));
    assert_eq!(env.lookup("PATH", true), Some("/bin"));
}
