//! Correspondence clocks are a start, an increment and a maximum, in
//! hours on the wire (`72` is three days). Arena clocks are the four
//! presets the public `list_arena_time_controls` query lists.

use crate::error::Error;

/// `72` hours as `3d`, `36` as `1d12h`, `8` as `8h`.
pub fn format_hours(hours: u32) -> String {
    if hours == 0 {
        return "0".to_string();
    }
    let days = hours / 24;
    let rest = hours % 24;
    if days == 0 {
        format!("{hours}h")
    } else if rest == 0 {
        format!("{days}d")
    } else {
        format!("{days}d{rest}h")
    }
}

/// `start/increment/max`, the order the challenge dialog uses.
pub fn format_clock(start_h: u32, inc_h: u32, max_h: u32) -> String {
    format!("{}/{}/{}", format_hours(start_h), format_hours(inc_h), format_hours(max_h))
}

/// A player's remaining time, from Abstract Play's millisecond count.
pub fn format_remaining(ms: i64) -> String {
    if ms <= 0 {
        return "0:00".to_string();
    }
    let total = (ms / 1000) as u64;
    let days = total / 86_400;
    let hours = (total % 86_400) / 3_600;
    let mins = (total % 3_600) / 60;
    let secs = total % 60;
    if days > 0 {
        if hours == 0 { format!("{days}d") } else { format!("{days}d {hours}h") }
    } else if hours > 0 {
        format!("{hours}:{mins:02}")
    } else {
        format!("{mins}:{secs:02}")
    }
}

/// One field of a correspondence clock: `5d`, `1d12h`, `8h` or `8`.
/// A bare number is hours, as in the challenge dialog.
pub fn parse_hours(text: &str) -> Result<u32, Error> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Error::Data("a clock field is empty".into()));
    }
    let mut total: u32 = 0;
    let mut number: Option<u32> = None;
    let mut saw_unit = false;
    let flush = |number: &mut Option<u32>, total: &mut u32, unit: u32| -> Result<(), Error> {
        let n = number
            .take()
            .ok_or_else(|| Error::Data(format!("clock field {text:?} has a unit without a number")))?;
        *total = total
            .checked_add(n.checked_mul(unit).ok_or_else(|| Error::Data("that clock is too long".into()))?)
            .ok_or_else(|| Error::Data("that clock is too long".into()))?;
        Ok(())
    };
    for c in text.chars() {
        if c.is_ascii_digit() {
            let n = number.unwrap_or(0);
            number = Some(
                n.checked_mul(10)
                    .and_then(|n| n.checked_add(c.to_digit(10).unwrap()))
                    .ok_or_else(|| Error::Data("that clock is too long".into()))?,
            );
        } else if c == 'd' || c == 'h' {
            saw_unit = true;
            flush(&mut number, &mut total, if c == 'd' { 24 } else { 1 })?;
        } else {
            return Err(Error::Data(format!("clock field {text:?} should be a number of hours or days")));
        }
    }
    if let Some(n) = number {
        if saw_unit {
            return Err(Error::Data(format!("clock field {text:?} needs a unit on every number")));
        }
        total = total.checked_add(n).ok_or_else(|| Error::Data("that clock is too long".into()))?;
    }
    Ok(total)
}

/// `start/increment/max`. Each field is [`parse_hours`].
pub fn parse_clock(text: &str) -> Result<(u32, u32, u32), Error> {
    let parts: Vec<&str> = text.trim().split('/').collect();
    if parts.len() != 3 {
        return Err(Error::Data("a correspondence clock is start/increment/max".into()));
    }
    Ok((parse_hours(parts[0])?, parse_hours(parts[1])?, parse_hours(parts[2])?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_and_clocks_read_both_ways() {
        assert_eq!(format_hours(72), "3d");
        assert_eq!(format_hours(36), "1d12h");
        assert_eq!(format_hours(8), "8h");
        assert_eq!(format_clock(24, 8, 48), "1d/8h/2d");
        assert_eq!(parse_hours("1d12h").unwrap(), 36);
        assert_eq!(parse_hours("8").unwrap(), 8);
        assert_eq!(parse_clock("3d/1d12h/5d").unwrap(), (72, 36, 120));
        assert_eq!(parse_clock("1d/8/2d").unwrap(), (24, 8, 48));
        assert!(parse_clock("5d").is_err());
    }

    #[test]
    fn remaining_time_reads_in_days_or_a_clock() {
        assert_eq!(format_remaining(432_000_000), "5d");
        assert_eq!(format_remaining(90_000), "1:30");
        assert_eq!(format_remaining(3_600_000 + 120_000), "1:02");
        assert_eq!(format_remaining(0), "0:00");
    }
}
