pub fn py_repr(v: f64) -> String {
    if v.is_nan() {
        return "nan".to_string();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".to_string() } else { "-inf".to_string() };
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0.0".to_string() } else { "0.0".to_string() };
    }
    let neg = v.is_sign_negative();
    let s = format!("{}", v.abs());
    let (digits, exp): (String, i32) = match s.split_once('e') {
        Some((mant, ex)) => {
            let e: i32 = ex.parse().unwrap();
            let d: String = mant.chars().filter(|c| *c != '.').collect();
            (d.trim_start_matches('0').to_string(), e + 1)
        }
        None => match s.split_once('.') {
            Some((i, f)) => {
                let d = format!("{i}{f}");
                let leading = d.len() - d.trim_start_matches('0').len();
                (d.trim_start_matches('0').to_string(), i.len() as i32 - leading as i32)
            }
            None => (s.clone(), s.len() as i32),
        },
    };
    let digits = digits.trim_end_matches('0').to_string();
    let digits = if digits.is_empty() { "0".to_string() } else { digits };
    let mut out = if (-3..=16).contains(&exp) {
        let (intpart, fracpart) = if exp <= 0 {
            ("0".to_string(), "0".repeat(-exp as usize) + &digits)
        } else if (exp as usize) >= digits.len() {
            (digits.clone() + &"0".repeat(exp as usize - digits.len()), String::new())
        } else {
            (digits[..exp as usize].to_string(), digits[exp as usize..].to_string())
        };
        if fracpart.is_empty() {
            format!("{intpart}.0")
        } else {
            format!("{intpart}.{fracpart}")
        }
    } else {
        let (first, rest) = digits.split_at(1);
        let mant = if rest.is_empty() { first.to_string() } else { format!("{first}.{rest}") };
        let e = exp - 1;
        let esign = if e < 0 { "-" } else { "+" };
        format!("{mant}e{esign}{:0>2}", e.abs())
    };
    if neg {
        out = format!("-{out}");
    }
    out
}
