//! Numbers as the document prints them.

/// `v` to three figures, so that the last bit of a pressure is not in what is
/// printed: `0.05`, `760`, `3.21e-5`. What is less than any part of a plant
/// could mean is 0.
pub(crate) fn three(v: f64) -> String {
    if v == 0.0 || v.abs() < 1e-12 {
        return "0".to_owned();
    }
    if !v.is_finite() {
        return v.to_string();
    }
    let text = format!("{v:.2e}");
    let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
    let power: i32 = power.parse().unwrap_or(0);
    if (-3..6).contains(&power) {
        // Rounded already: this prints no figure that is not one of the three.
        let rounded: f64 = text.parse().unwrap_or(v);
        return rounded.to_string();
    }
    let digits = digits.trim_end_matches('0').trim_end_matches('.');
    format!("{digits}e{power}")
}

#[cfg(test)]
mod tests {
    use super::three;

    #[test]
    fn a_number_has_three_figures_and_no_more() {
        for (v, text) in [
            (0.0, "0"),
            (-0.0, "0"),
            (1e-30, "0"),
            (0.049_999_9, "0.05"),
            (0.001_234, "0.00123"),
            (0.000_123_4, "1.23e-4"),
            (3.0e-5, "3e-5"),
            (9.999, "10"),
            (759.96, "760"),
            (-12.345, "-12.3"),
            (27_012.0, "27000"),
            (1_234_567.0, "1.23e6"),
            (f64::NAN, "NaN"),
        ] {
            assert_eq!(three(v), text);
        }
    }
}
