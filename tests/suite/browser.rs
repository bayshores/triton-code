//! Opening a web address in the user's browser: which program does it, and which addresses are opened at all.

use triton_code::browser::{is_web, opener};
use triton_code::env::Env;

const ADDRESS: &str = "https://login.example.com/authorize?state=abc&code_challenge=x";

fn made(env: &Env, system: &str) -> (String, Vec<String>) {
    opener(env, system, ADDRESS)
}

#[test]
fn each_system_has_its_own_program_and_the_variable_browser_names_another() {
    let none = Env::of(&[]);
    assert_eq!(made(&none, "macos"), ("open".to_string(), vec![ADDRESS.to_string()]));
    assert_eq!(made(&none, "linux"), ("xdg-open".to_string(), vec![ADDRESS.to_string()]));
    assert_eq!(made(&none, "freebsd").0, "xdg-open");
    assert_eq!(made(&none, "windows"), ("rundll32".to_string(), vec!["url.dll,FileProtocolHandler".to_string(), ADDRESS.to_string()]));
    assert_eq!(made(&Env::of(&[("BROWSER", "firefox")]), "macos"), ("firefox".to_string(), vec![ADDRESS.to_string()]));
    assert_eq!(made(&Env::of(&[("BROWSER", "  ")]), "macos").0, "open");
}

#[test]
fn only_a_web_address_is_opened() {
    assert!(is_web(ADDRESS) && is_web("http://127.0.0.1:8094/authorize?a=b"));
    for other in [
        "",
        "https://",
        "file:///etc/hosts",
        "javascript:alert(1)",
        "ftp://example.com/a",
        "-https://example.com",
        "https://example.com/a b",
        "https://example.com/\n",
        "https://example.com/a\"b",
        "https://example.com/a<b",
        "https://example.com/a\\b",
    ] {
        assert!(!is_web(other), "{other:?} is not a web address");
    }
}
