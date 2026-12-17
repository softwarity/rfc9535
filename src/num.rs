//! Numbers compared by their mathematical value, as RFC 9535 §2.3.5.2.2
//! asks: integers exactly, an integer and a double without rounding the
//! integer to a double.

use core::cmp::Ordering;

use serde_json::Number;

/// A number of the query or of the document.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Num {
    Int(i128),
    Float(f64),
}

impl Num {
    pub fn of(n: &Number) -> Num {
        if let Some(i) = n.as_i64() {
            Num::Int(i128::from(i))
        } else if let Some(u) = n.as_u64() {
            Num::Int(i128::from(u))
        } else {
            Num::Float(n.as_f64().unwrap_or(f64::NAN))
        }
    }

    /// How `self` compares with `other`; `None` with NaN.
    pub fn compare(self, other: Num) -> Option<Ordering> {
        match (self, other) {
            (Num::Int(a), Num::Int(b)) => Some(a.cmp(&b)),
            (Num::Float(a), Num::Float(b)) => a.partial_cmp(&b),
            (Num::Int(a), Num::Float(b)) => int_float(a, b),
            (Num::Float(a), Num::Int(b)) => int_float(b, a).map(Ordering::reverse),
        }
    }
}

/// Compares an integer with a double, exactly.
fn int_float(a: i128, b: f64) -> Option<Ordering> {
    // 2^127 as a double: every i128 is below it, and at or above -2^127.
    const LIMIT: f64 = 170_141_183_460_469_231_731_687_303_715_884_105_728.0;
    if b.is_nan() {
        return None;
    }
    if b >= LIMIT {
        return Some(Ordering::Less);
    }
    if b < -LIMIT {
        return Some(Ordering::Greater);
    }
    let whole = b.trunc();
    // Exact: |whole| < 2^127, and a double's integral part fits in an i128.
    #[allow(clippy::cast_possible_truncation)]
    let t = whole as i128;
    match a.cmp(&t) {
        Ordering::Equal if b > whole => Some(Ordering::Less),
        Ordering::Equal if b < whole => Some(Ordering::Greater),
        o => Some(o),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_exactly() {
        let big = (1_i128 << 53) + 1;
        // As doubles, both are 2^53.
        assert_eq!(
            Num::Int(big).compare(Num::Float(9_007_199_254_740_992.0)),
            Some(Ordering::Greater)
        );
        assert_eq!(Num::Int(1).compare(Num::Float(1.0)), Some(Ordering::Equal));
        assert_eq!(Num::Int(1).compare(Num::Float(1.5)), Some(Ordering::Less));
        assert_eq!(
            Num::Int(-1).compare(Num::Float(-1.5)),
            Some(Ordering::Greater)
        );
        assert_eq!(
            Num::Float(1.5).compare(Num::Int(1)),
            Some(Ordering::Greater)
        );
        assert_eq!(Num::Int(0).compare(Num::Float(-0.0)), Some(Ordering::Equal));
        assert_eq!(
            Num::Int(i128::MAX).compare(Num::Float(f64::INFINITY)),
            Some(Ordering::Less)
        );
        assert_eq!(
            Num::Int(i128::MIN).compare(Num::Float(f64::NEG_INFINITY)),
            Some(Ordering::Greater)
        );
        assert_eq!(Num::Int(1).compare(Num::Float(f64::NAN)), None);
        assert_eq!(
            Num::of(&Number::from(u64::MAX)).compare(Num::of(&Number::from(-1))),
            Some(Ordering::Greater)
        );
    }
}
