//! The terminal's clipboard sequence.

use triton_code::clipboard::{base64, terminal_copy};

#[test]
fn text_is_wrapped_in_the_terminal_s_copy_sequence_as_base64() {
    assert_eq!((base64(b""), base64(b"a"), base64(b"ab"), base64(b"abc")), (String::new(), "YQ==".to_string(), "YWI=".to_string(), "YWJj".to_string()));
    assert_eq!(base64("ψ ok".as_bytes()), "z4ggb2s=");
    assert_eq!(terminal_copy("hi"), "\u{1b}]52;c;aGk=\u{7}");
}
