use super::{Error, Result};
use serde_json::Number;

/// Read a NUMERIC(20,s) value or its exact JSON-number representation. Never round
/// an individual event or compare prices through SQLite's REAL affinity.
pub(crate) fn units(raw: &str, scale: u32) -> Result<i128> {
    let value = wide_units(raw, scale)?;
    if value.unsigned_abs() >= 10_u128.pow(20) {
        return Err(Error::Data);
    }
    Ok(value)
}

/// Products of two NUMERIC columns can exceed the precision of either operand.
pub(crate) fn wide_units(raw: &str, scale: u32) -> Result<i128> {
    let raw = raw.parse::<Number>().map_err(|_| Error::Data)?.to_string();
    let (base, exp) = match raw.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i32>().map_err(|_| Error::Data)?),
        None => (raw.as_str(), 0),
    };
    let negative = base.starts_with('-');
    let base = base.trim_start_matches('-');
    let (whole, frac) = base.split_once('.').unwrap_or((base, ""));
    let mut mantissa = format!("{whole}{frac}")
        .parse::<i128>()
        .map_err(|_| Error::Data)?;
    if mantissa == 0 {
        return Ok(0);
    }
    let shift = (exp as i64) + (scale as i64) - frac.len() as i64;
    let power = u32::try_from(shift.unsigned_abs())
        .ok()
        .and_then(|s| 10_i128.checked_pow(s))
        .ok_or(Error::Data)?;
    if shift >= 0 {
        mantissa = mantissa.checked_mul(power).ok_or(Error::Data)?
    } else if mantissa % power == 0 {
        mantissa /= power
    } else {
        return Err(Error::Data);
    }
    Ok(if negative { -mantissa } else { mantissa })
}
pub(crate) fn number(n: i128, scale: usize) -> Number {
    let factor = 10_i128.pow(scale as u32);
    debug_assert!(n >= 0);
    let text = format!("{}.{:0scale$}", n / factor, n % factor);
    text.trim_end_matches('0')
        .trim_end_matches('.')
        .parse()
        .expect("nonnegative fixed-point number")
}
