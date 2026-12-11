use std::fmt;
use std::str::FromStr;

/// Money as a whole number of 0.0001 units, so arithmetic is exact.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Amount(pub i64);

impl FromStr for Amount {
    type Err = &'static str;

    /// Parses an optional sign, digits and an optional fraction: `3`, `-2.5`,
    /// `.75`, `10.` and `0.0001` are all valid.
    ///
    /// Digits past the fourth decimal place are accepted only if they are zeros
    /// (`1.50000`); anything else is rejected rather than silently rounded.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (sign, unsigned) = match s.strip_prefix('-') {
            Some(rest) => ("-", rest),
            None => ("", s.strip_prefix('+').unwrap_or(s)),
        };
        let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        let fraction = fraction.trim_end_matches('0');
        let digits = |x: &str| x.bytes().all(|b| b.is_ascii_digit());
        if matches!(unsigned, "" | ".") || !digits(whole) || !digits(fraction) || fraction.len() > 4
        {
            return Err("invalid amount");
        }
        // Drop the point and pad the fraction to 4 digits: "12.5" -> "125000", i.e. 0.0001 units.
        // i64's parser then does the digits, the sign and the overflow check.
        let units = format!("{sign}{whole}{fraction:0<4}");
        units.parse().map(Amount).map_err(|_| "amount out of range")
    }
}

impl fmt::Display for Amount {
    /// Always four decimal places: "1.5000", "-0.0001"
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let units = self.0.unsigned_abs();
        write!(f, "{sign}{}.{:04}", units / 10_000, units % 10_000)
    }
}
