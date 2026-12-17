use std::time::Duration;

pub(super) const MILLISECOND: Duration = Duration::from_millis(1);
pub(super) const SECOND: Duration = Duration::from_secs(1);

// Preserve the original unit for bare numbers in each form. Reject sub-ms
// values instead of silently turning an intended delay into a burst.
pub(super) fn parse(text: &str, default_unit: Duration) -> Option<Duration> {
    let text = text.trim().to_lowercase();
    let boundary = text.find(char::is_alphabetic).unwrap_or(text.len());
    let (value, unit) = text.split_at(boundary);
    let scale = match unit {
        "" => default_unit.as_millis() as u64,
        "ms" | "мс" => 1,
        "s" | "с" => 1000,
        "m" | "min" | "мин" => 60_000,
        _ => return None,
    };
    let value = value.trim_end();
    let (integer, fraction) = match value.split_once(['.', ',']) {
        Some((integer, digits))
            if (1..=3).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()) =>
        {
            let divisor = 10u64.pow(digits.len() as u32);
            let numerator = digits.parse::<u64>().ok()? * scale;
            if numerator % divisor != 0 {
                return None;
            }
            (integer, numerator / divisor)
        }
        Some(_) => return None,
        None => (value, 0),
    };
    let ms = integer
        .parse::<u64>()
        .ok()?
        .checked_mul(scale)?
        .checked_add(fraction)?;
    (ms <= 86_400_000).then(|| Duration::from_millis(ms))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn units_and_localized_decimals() {
        assert_eq!(parse("30", SECOND), Some(Duration::from_secs(30)));
        assert_eq!(parse("30", MILLISECOND), Some(Duration::from_millis(30)));
        for value in ["1500ms", "1500 мс", "1.5s", "1,5 с", "0.025min"] {
            assert_eq!(parse(value, MILLISECOND), Some(Duration::from_millis(1500)));
        }
        for value in [
            "",
            "-2",
            "0.5ms",
            "1.0001s",
            "86401s",
            "1day",
            "18446744073709551615m",
        ] {
            assert_eq!(parse(value, SECOND), None);
        }
    }
}
