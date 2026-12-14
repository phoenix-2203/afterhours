//! Checked fixed-point helpers. Every rounding choice favours the pool.

use crate::Error;

pub const BPS: i128 = 10_000;
pub const YEAR: i128 = 31_536_000;

pub fn mul_div_floor(a: i128, b: i128, c: i128) -> Result<i128, Error> {
    a.checked_mul(b)
        .and_then(|x| x.checked_div(c))
        .ok_or(Error::MathOverflow)
}

pub fn mul_div_ceil(a: i128, b: i128, c: i128) -> Result<i128, Error> {
    let p = a.checked_mul(b).ok_or(Error::MathOverflow)?;
    if c <= 0 {
        return Err(Error::MathOverflow);
    }
    let q = p / c;
    Ok(if p % c > 0 { q + 1 } else { q })
}

/// Simple-interest fee on `principal` for `secs` at `rate_bps` APR, rounded up.
pub fn fee(principal: i128, rate_bps: i128, secs: u64) -> Result<i128, Error> {
    if principal <= 0 || secs == 0 {
        return Ok(0);
    }
    let num = principal
        .checked_mul(rate_bps)
        .and_then(|x| x.checked_mul(secs as i128))
        .ok_or(Error::MathOverflow)?;
    mul_div_ceil(num, 1, BPS * YEAR)
}

pub fn add(a: i128, b: i128) -> Result<i128, Error> {
    a.checked_add(b).ok_or(Error::MathOverflow)
}

pub fn sub(a: i128, b: i128) -> Result<i128, Error> {
    a.checked_sub(b).ok_or(Error::MathOverflow)
}
