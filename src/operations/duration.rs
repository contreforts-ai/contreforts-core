//! Durations as `30s`, `15m` or `24h`, in the largest unit that is exact.

use std::time::Duration;

use serde::{Deserialize, Deserializer, Serializer, de::Error};

pub fn serialize<S: Serializer>(value: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
    let secs = value.as_secs();
    serializer.collect_str(&match secs {
        s if s > 0 && s % 3600 == 0 => format!("{}h", s / 3600),
        s if s > 0 && s % 60 == 0 => format!("{}m", s / 60),
        s => format!("{s}s"),
    })
}

pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    let text = String::deserialize(deserializer)?;
    parse(&text).ok_or_else(|| {
        D::Error::custom(format!("{text:?} isn't a duration such as 30s, 15m or 24h"))
    })
}

fn parse(text: &str) -> Option<Duration> {
    let (number, unit) = [("h", 3600), ("m", 60), ("s", 1)]
        .into_iter()
        .find_map(|(suffix, secs)| Some((text.strip_suffix(suffix)?, secs)))?;
    if !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let secs = number.parse::<u64>().ok()?.checked_mul(unit)?;
    Some(Duration::from_secs(secs))
}
