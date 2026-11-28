//! Human readable formatting helpers.
//!
//! Sizes use binary units (GiB), matching what the operating systems report.

/// Format a byte count as a compact binary-unit string, e.g. `7.8 GiB`.
pub fn bytes(value: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    if value < 1024 {
        return format!("{value} B");
    }
    let mut size = value as f64;
    let mut unit = 0usize;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    if size >= 100.0 {
        format!("{size:.0} {}", UNITS[unit])
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

/// Bytes with one decimal place and no space, e.g. `7.8GiB` (for dense tables).
pub fn bytes_dense(value: u64) -> String {
    bytes(value).replace(' ', "")
}

/// Convert bytes to gibibytes as `f64`.
pub fn to_gib(value: u64) -> f64 {
    value as f64 / (1024.0 * 1024.0 * 1024.0)
}

/// Megabytes, rounded — used for memory figures in tables.
pub fn mebibytes(value: u64) -> u64 {
    value / (1024 * 1024)
}

/// Frequency in MHz, e.g. `2400 MHz`.
pub fn mhz(value: u64) -> String {
    format!("{value} MHz")
}

/// Format `0.0..=100.0` as `42%` (no decimals when the value is large).
pub fn percent(value: f32) -> String {
    let v = value.clamp(0.0, 100.0);
    if v >= 10.0 {
        format!("{v:.0}%")
    } else {
        format!("{v:.1}%")
    }
}

/// Shorten a string to `max` characters, appending an ellipsis when cut.
pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_with_binary_units() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(1024), "1.0 KiB");
        assert_eq!(bytes(1024 * 1024), "1.0 MiB");
        assert_eq!(bytes(8 * 1024 * 1024 * 1024), "8.0 GiB");
        // Values above 100 keep precision short.
        assert_eq!(bytes(200 * 1024 * 1024 * 1024), "200 GiB");
    }

    #[test]
    fn dense_form_has_no_space() {
        assert_eq!(bytes_dense(4 * 1024 * 1024 * 1024), "4.0GiB");
    }

    #[test]
    fn formats_percentages() {
        assert_eq!(percent(0.0), "0.0%");
        assert_eq!(percent(4.44), "4.4%");
        assert_eq!(percent(42.4), "42%");
        assert_eq!(percent(140.0), "100%");
    }

    #[test]
    fn truncates_on_char_boundaries() {
        assert_eq!(truncate("short", 10), "short");
        assert_eq!(truncate("abcdef", 4), "abc…");
        // Multi-byte characters must not be split.
        assert_eq!(truncate("naïve café", 6), "naïve…");
    }

    #[test]
    fn converts_units() {
        assert!((to_gib(1024 * 1024 * 1024) - 1.0).abs() < f64::EPSILON);
        assert_eq!(mebibytes(5 * 1024 * 1024), 5);
        assert_eq!(mhz(2400), "2400 MHz");
    }
}
