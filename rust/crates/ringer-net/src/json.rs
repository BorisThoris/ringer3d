//! JSON the way the TS clients write it (`JSON.stringify`): compact, fields in declaration order,
//! and numbers in JavaScript's `Number.prototype.toString` form (`1` not `1.0`, `1e+21`,
//! `1e-7`). With that, a message this crate encodes is byte-identical to the TS encoding of the
//! same value, as long as the Rust struct declares its fields in the TS object-literal order.

use std::io;

use serde::Serialize;
use serde_json::ser::Formatter;

/// Serialize like `JSON.stringify`.
pub fn to_js_string<T: Serialize + ?Sized>(v: &T) -> String {
    let mut out = Vec::with_capacity(128);
    let mut ser = serde_json::Serializer::with_formatter(&mut out, JsFormatter);
    v.serialize(&mut ser).expect("wire types always serialize");
    String::from_utf8(out).expect("serde_json writes UTF-8")
}

/// `JSON.stringify` for numbers: ECMAScript Number::toString, and `null` for NaN and infinities.
pub fn js_number(x: f64) -> String {
    if !x.is_finite() {
        return "null".into();
    }
    if x == 0.0 {
        return "0".into();
    }
    let neg = x < 0.0;
    // Rust's `{:e}` gives the shortest digits that round-trip, which is what JS uses too.
    let sci = format!("{:e}", x.abs());
    let (mant, exp) = sci.split_once('e').expect("{:e} has an exponent");
    let exp: i32 = exp.parse().expect("integer exponent");
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    let n = exp + 1; // value = 0.d1d2..dk * 10^n
    let mut s = String::new();
    if neg {
        s.push('-');
    }
    if k <= n && n <= 21 {
        s.push_str(&digits);
        s.extend(std::iter::repeat_n('0', (n - k) as usize));
    } else if 0 < n && n <= 21 {
        s.push_str(&digits[..n as usize]);
        s.push('.');
        s.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        s.push_str("0.");
        s.extend(std::iter::repeat_n('0', (-n) as usize));
        s.push_str(&digits);
    } else {
        s.push_str(&digits[..1]);
        if k > 1 {
            s.push('.');
            s.push_str(&digits[1..]);
        }
        s.push('e');
        s.push(if n - 1 >= 0 { '+' } else { '-' });
        s.push_str(&(n - 1).abs().to_string());
    }
    s
}

pub struct JsFormatter;

impl Formatter for JsFormatter {
    fn write_f64<W: ?Sized + io::Write>(&mut self, w: &mut W, value: f64) -> io::Result<()> {
        w.write_all(js_number(value).as_bytes())
    }
    fn write_f32<W: ?Sized + io::Write>(&mut self, w: &mut W, value: f32) -> io::Result<()> {
        w.write_all(js_number(value as f64).as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::js_number;

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn numbers_print_like_javascript() {
        for (x, js) in [
            (1.0, "1"),
            (-2.0, "-2"),
            (0.5, "0.5"),
            (-0.0, "0"),
            (123456789.0, "123456789"),
            (1e21, "1e+21"),
            (1.5e21, "1.5e+21"),
            (1e20, "100000000000000000000"),
            (0.000001, "0.000001"),
            (1e-7, "1e-7"),
            (1.2345e-7, "1.2345e-7"),
            (0.1 + 0.2, "0.30000000000000004"),
            (3.141592653589793, "3.141592653589793"),
            (2147483647.0, "2147483647"),
            (f64::NAN, "null"),
        ] {
            assert_eq!(js_number(x), js, "{x:?}");
        }
    }
}
