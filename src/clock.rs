//! The time of day, without a time library.

use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since 1970.
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// How many seconds local time is ahead of UTC, asked from the system's `date`; 0 when that fails.
pub fn utc_offset() -> i64 {
    let asked = Command::new("date").arg("+%z").output().ok();
    asked.and_then(|output| parse_offset(String::from_utf8_lossy(&output.stdout).trim())).unwrap_or(0)
}

/// "-0800" as seconds: -28800.
pub fn parse_offset(text: &str) -> Option<i64> {
    let sign = match text.chars().next()? {
        '+' => 1,
        '-' => -1,
        _ => return None,
    };
    let digits = text.get(1..5).filter(|digits| text.len() == 5 && digits.bytes().all(|byte| byte.is_ascii_digit()))?;
    let (hours, minutes): (i64, i64) = (digits[..2].parse().ok()?, digits[2..].parse().ok()?);
    Some(sign * (hours * 3_600 + minutes * 60))
}
