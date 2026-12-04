//! The time of day, without a time library.

use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since 1970.
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// How many seconds local time is ahead of UTC, asked from the system (`date`,
/// or PowerShell on Windows); 0 when that fails.
pub fn utc_offset() -> i64 {
    let asked = if cfg!(windows) {
        Command::new("powershell").args(["-NoProfile", "-InputFormat", "None", "-Command", "Get-Date -Format zzz"]).stdin(Stdio::null()).output().ok()
    } else {
        Command::new("date").arg("+%z").stdin(Stdio::null()).output().ok()
    };
    asked.and_then(|output| parse_offset(String::from_utf8_lossy(&output.stdout).trim())).unwrap_or(0)
}

/// "-0800" or "-08:00" as seconds: -28800.
pub fn parse_offset(text: &str) -> Option<i64> {
    let joined = text.replacen(':', "", 1);
    let text = if text.len() == 6 && text.as_bytes()[3] == b':' { joined.as_str() } else { text };
    let sign = match text.chars().next()? {
        '+' => 1,
        '-' => -1,
        _ => return None,
    };
    let digits = text.get(1..5).filter(|digits| text.len() == 5 && digits.bytes().all(|byte| byte.is_ascii_digit()))?;
    let (hours, minutes): (i64, i64) = (digits[..2].parse().ok()?, digits[2..].parse().ok()?);
    Some(sign * (hours * 3_600 + minutes * 60))
}

/// The local date and time as (year, month, day, hour, minute, second).
pub fn civil_time(ms: u64, utc_offset: i64) -> (i64, i64, i64, i64, i64, i64) {
    let seconds = (ms / 1_000) as i64 + utc_offset;
    let (days, second) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Days since 1970 to a calendar date, counting eras of 400 years from 1 March 0000.
    let shifted = days + 719_468;
    let (era, day_of_era) = (shifted.div_euclid(146_097), shifted.rem_euclid(146_097));
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let march_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * march_month + 2) / 5 + 1;
    let month = if march_month < 10 { march_month + 3 } else { march_month - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day, second / 3_600, second % 3_600 / 60, second % 60)
}
