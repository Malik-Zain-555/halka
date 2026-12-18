//! Answers sums and unit conversions typed into the address bar, such as "12*(3+4)" or "5 km to miles".

/// What to show under the address bar for this text, if it is a sum or a conversion.
pub fn answer(text: &str) -> Option<String> {
    let text = text.trim().trim_start_matches('=').trim();
    convert(text).or_else(|| sum(text))
}

// ---- Sums ----

fn sum(text: &str) -> Option<String> {
    // A plain number, or a date like 2026-12-18, is no sum.
    let has_operator = text.chars().skip(1).any(|c| "+-*/^x×÷".contains(c)) || text.contains('(');
    if !has_operator || !text.chars().any(|c| c.is_ascii_digit()) || text.matches('-').count() == 2 && !text.contains(' ') {
        return None;
    }
    let mut p = Parser { s: text.as_bytes(), i: 0, chars: text };
    let value = p.expr()?;
    p.skip();
    (p.i == p.s.len() && value.is_finite()).then(|| format!("{} = {}", text, number(value)))
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    chars: &'a str,
}

impl Parser<'_> {
    fn skip(&mut self) {
        while self.s.get(self.i).is_some_and(|b| b.is_ascii_whitespace()) {
            self.i += 1;
        }
    }
    /// The next operator, reading × and ÷ too.
    fn peek(&mut self) -> Option<char> {
        self.skip();
        self.chars.get(self.i..)?.chars().next()
    }
    fn take(&mut self, c: char) {
        self.i += c.len_utf8();
    }
    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        while let Some(c @ ('+' | '-')) = self.peek() {
            self.take(c);
            let r = self.term()?;
            v = if c == '+' { v + r } else { v - r };
        }
        Some(v)
    }
    fn term(&mut self) -> Option<f64> {
        let mut v = self.power()?;
        while let Some(c @ ('*' | '/' | 'x' | 'X' | '×' | '÷')) = self.peek() {
            self.take(c);
            let r = self.power()?;
            v = if matches!(c, '/' | '÷') { v / r } else { v * r };
        }
        Some(v)
    }
    fn power(&mut self) -> Option<f64> {
        let base = self.unary()?;
        if self.peek() == Some('^') {
            self.take('^');
            return Some(base.powf(self.power()?));
        }
        Some(base)
    }
    fn unary(&mut self) -> Option<f64> {
        match self.peek()? {
            '-' => {
                self.take('-');
                Some(-self.unary()?)
            }
            '+' => {
                self.take('+');
                self.unary()
            }
            '(' => {
                self.take('(');
                let v = self.expr()?;
                (self.peek() == Some(')')).then(|| self.take(')'))?;
                Some(v)
            }
            _ => self.number(),
        }
    }
    fn number(&mut self) -> Option<f64> {
        let start = self.i;
        while self.s.get(self.i).is_some_and(|b| b.is_ascii_digit() || *b == b'.' || *b == b',') {
            self.i += 1;
        }
        self.chars[start..self.i].replace(',', "").parse().ok()
    }
}

/// Up to ten significant digits, without trailing zeros.
fn number(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if v.abs() >= 1e15 || v.abs() < 1e-6 {
        return format!("{v:e}");
    }
    let decimals = (9 - v.abs().log10().floor() as i32).clamp(0, 12) as usize;
    let s = format!("{v:.decimals$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    if s == "-0" { "0".into() } else { s.to_owned() }
}

// ---- Units ----

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Length,
    Mass,
    Volume,
    Speed,
    Data,
    Area,
    Time,
    Temperature,
}

/// Names, kind, and how many base units one is (metres, grams, litres, km/h, bytes, square metres, seconds).
const UNITS: &[(&[&str], Kind, f64)] = &[
    (&["mm", "millimeter", "millimeters", "millimetre", "millimetres"], Kind::Length, 0.001),
    (&["cm", "centimeter", "centimeters", "centimetre", "centimetres"], Kind::Length, 0.01),
    (&["m", "meter", "meters", "metre", "metres"], Kind::Length, 1.0),
    (&["km", "kilometer", "kilometers", "kilometre", "kilometres"], Kind::Length, 1000.0),
    (&["in", "inch", "inches", "\""], Kind::Length, 0.0254),
    (&["ft", "foot", "feet", "'"], Kind::Length, 0.3048),
    (&["yd", "yard", "yards"], Kind::Length, 0.9144),
    (&["mi", "mile", "miles"], Kind::Length, 1609.344),
    (&["mg", "milligram", "milligrams"], Kind::Mass, 0.001),
    (&["g", "gram", "grams"], Kind::Mass, 1.0),
    (&["kg", "kilogram", "kilograms", "kilo", "kilos"], Kind::Mass, 1000.0),
    (&["t", "tonne", "tonnes", "ton", "tons"], Kind::Mass, 1_000_000.0),
    (&["oz", "ounce", "ounces"], Kind::Mass, 28.349523125),
    (&["lb", "lbs", "pound", "pounds"], Kind::Mass, 453.59237),
    (&["tola", "tolas"], Kind::Mass, 11.6638038),
    (&["ml", "milliliter", "milliliters", "millilitre", "millilitres"], Kind::Volume, 0.001),
    (&["l", "liter", "liters", "litre", "litres"], Kind::Volume, 1.0),
    (&["gal", "gallon", "gallons"], Kind::Volume, 3.785411784),
    (&["cup", "cups"], Kind::Volume, 0.2365882365),
    (&["kmh", "km/h", "kph"], Kind::Speed, 1.0),
    (&["mph"], Kind::Speed, 1.609344),
    (&["m/s", "mps"], Kind::Speed, 3.6),
    (&["knot", "knots", "kn"], Kind::Speed, 1.852),
    (&["b", "byte", "bytes"], Kind::Data, 1.0),
    (&["kb", "kilobyte", "kilobytes"], Kind::Data, 1024.0),
    (&["mb", "megabyte", "megabytes"], Kind::Data, 1024.0 * 1024.0),
    (&["gb", "gigabyte", "gigabytes"], Kind::Data, 1024.0 * 1024.0 * 1024.0),
    (&["tb", "terabyte", "terabytes"], Kind::Data, 1024.0 * 1024.0 * 1024.0 * 1024.0),
    (&["sqm", "m2", "m²"], Kind::Area, 1.0),
    (&["sqft", "ft2", "ft²"], Kind::Area, 0.09290304),
    (&["acre", "acres"], Kind::Area, 4046.8564224),
    (&["hectare", "hectares", "ha"], Kind::Area, 10_000.0),
    // Punjab's usual measures: 225 square feet and 20 marla.
    (&["marla", "marlas"], Kind::Area, 225.0 * 0.09290304),
    (&["kanal", "kanals"], Kind::Area, 4500.0 * 0.09290304),
    (&["s", "sec", "second", "seconds"], Kind::Time, 1.0),
    (&["min", "minute", "minutes"], Kind::Time, 60.0),
    (&["h", "hr", "hour", "hours"], Kind::Time, 3600.0),
    (&["day", "days"], Kind::Time, 86400.0),
    (&["week", "weeks"], Kind::Time, 604800.0),
    (&["c", "°c", "celsius"], Kind::Temperature, 0.0),
    (&["f", "°f", "fahrenheit"], Kind::Temperature, 1.0),
    (&["k", "kelvin"], Kind::Temperature, 2.0),
];

fn unit(name: &str) -> Option<(&'static str, Kind, f64)> {
    let name = name.to_lowercase();
    UNITS.iter().find(|(names, _, _)| names.contains(&name.as_str())).map(|(names, kind, size)| (names[0], *kind, *size))
}

fn to_celsius(v: f64, scale: f64) -> f64 {
    match scale as u8 {
        1 => (v - 32.0) * 5.0 / 9.0,
        2 => v - 273.15,
        _ => v,
    }
}

fn from_celsius(v: f64, scale: f64) -> f64 {
    match scale as u8 {
        1 => v * 9.0 / 5.0 + 32.0,
        2 => v + 273.15,
        _ => v,
    }
}

/// "5 km to miles", "100 f in c", "2.5kg lb".
fn convert(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().filter(|w| !matches!(w.to_lowercase().as_str(), "to" | "in" | "into" | "=")).collect();
    // The number may stand apart from its unit, or right before it.
    let (amount, from, to) = match words[..] {
        [n, from, to] => (n, from, to),
        [n_from, to] => {
            let split = n_from.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == ','))?;
            (&n_from[..split], &n_from[split..], to)
        }
        _ => return None,
    };
    let value: f64 = amount.replace(',', "").parse().ok()?;
    let ((from_name, kind, a), (to_name, to_kind, b)) = (unit(from)?, unit(to)?);
    if kind != to_kind || from_name == to_name {
        return None;
    }
    let result = if kind == Kind::Temperature { from_celsius(to_celsius(value, a), b) } else { value * a / b };
    Some(format!("{} {from_name} = {} {to_name}", number(value), number(result)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_are_worked_out() {
        assert_eq!(answer("2+3*4").as_deref(), Some("2+3*4 = 14"));
        assert_eq!(answer("(2+3) x 4").as_deref(), Some("(2+3) x 4 = 20"));
        assert_eq!(answer("= 2^10 / 4").as_deref(), Some("2^10 / 4 = 256"));
        assert_eq!(answer("1/3").as_deref(), Some("1/3 = 0.3333333333"));
        assert_eq!(answer("-5 + 1,500").as_deref(), Some("-5 + 1,500 = 1495"));
        assert_eq!(answer("10 ÷ 4").as_deref(), Some("10 ÷ 4 = 2.5"));
        assert_eq!(answer("0.1+0.2").as_deref(), Some("0.1+0.2 = 0.3"));
    }

    #[test]
    fn what_is_no_sum_gets_no_answer() {
        for t in ["42", "2026-12-18", "1/0", "2+", "rust 2+2 book", "x+y", "youtube", "", "c++", "a-b", "-5"] {
            assert_eq!(answer(t), None, "{t}");
        }
    }

    #[test]
    fn units_are_converted() {
        assert_eq!(answer("5 km to miles").as_deref(), Some("5 km = 3.106855961 mi"));
        assert_eq!(answer("100 f in c").as_deref(), Some("100 f = 37.77777778 c"));
        assert_eq!(answer("0 C to K").as_deref(), Some("0 c = 273.15 k"));
        assert_eq!(answer("2.5kg lb").as_deref(), Some("2.5 kg = 5.511556555 lb"));
        assert_eq!(answer("1 kanal in marla").as_deref(), Some("1 kanal = 20 marla"));
        assert_eq!(answer("1 gb to mb").as_deref(), Some("1 gb = 1024 mb"));
        for t in ["5 km to kg", "5 km to km", "five km to mi", "5 apples to pears", "in to"] {
            assert_eq!(answer(t), None, "{t}");
        }
    }
}
