//! The offset of local time, read from what `date +%z` prints.

use triton_code::clock::parse_offset;

#[test]
fn an_offset_is_hours_and_minutes_with_a_sign() {
    assert_eq!(parse_offset("-0800"), Some(-28_800));
    assert_eq!(parse_offset("+0530"), Some(19_800));
    assert_eq!(parse_offset("+0000"), Some(0));
}

#[test]
fn anything_else_is_no_offset() {
    assert_eq!((parse_offset(""), parse_offset("0800"), parse_offset("+08:0"), parse_offset("-08")), (None, None, None, None));
    assert_eq!((parse_offset("-08:00"), parse_offset("+05:30")), (Some(-28_800), Some(19_800)), "the form PowerShell prints");
}
