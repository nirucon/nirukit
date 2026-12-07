//! The part of TOML the theme files use, for an app built without the
//! `toml` feature (a binary that has no other use for a TOML parser saves
//! about 200 KB): tables and dotted table names, bare and quoted keys,
//! basic and literal strings, integers, floats and booleans. Arrays,
//! inline tables, dates and multi-line strings are skipped (their value is
//! [`Value::Other`]), so a NIRUWM `config.toml` that has them still gives
//! its `theme`, `font_path` and `font_size`. The few methods the theme
//! code calls have `toml::Value`'s names and meaning.
/// The keys of a table in the order they were written (a list: the
/// tables are a handful of keys).
pub type Table = Vec<(String, Value)>;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    String(String),
    Integer(i64),
    Float(f64),
    Boolean(bool),
    Table(Table),
    /// An array, an inline table, a date or a multi-line string.
    Other,
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.as_table()?
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_integer(&self) -> Option<i64> {
        match self {
            Value::Integer(i) => Some(*i),
            _ => None,
        }
    }
    pub fn as_float(&self) -> Option<f64> {
        match self {
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Boolean(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_table(&self) -> Option<&Table> {
        match self {
            Value::Table(t) => Some(t),
            _ => None,
        }
    }
}

impl std::str::FromStr for Value {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        parse(s)
    }
}

/// A key or a table name: bare words and quoted parts, joined by dots.
fn key_path(s: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut rest = s.trim();
    loop {
        let (part, after) = if let Some(r) = rest.strip_prefix('"') {
            let (v, n) = basic_string(r)?;
            (v, &r[n..])
        } else if let Some(r) = rest.strip_prefix('\'') {
            let end = r.find('\'')?;
            (r[..end].to_string(), &r[end + 1..])
        } else {
            let end = rest
                .find(|c: char| c == '.' || c.is_whitespace())
                .unwrap_or(rest.len());
            let word = &rest[..end];
            if word.is_empty()
                || !word
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return None;
            }
            (word.to_string(), &rest[end..])
        };
        out.push(part);
        let after = after.trim_start();
        if after.is_empty() {
            return Some(out);
        }
        rest = after.strip_prefix('.')?.trim_start();
    }
}

/// A basic string after its opening quote: the text and how many bytes
/// were read, the closing quote included.
fn basic_string(s: &str) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut chars = s.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((out, i + 1)),
            '\\' => {
                let (_, e) = chars.next()?;
                match e {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    'b' => out.push('\u{8}'),
                    'f' => out.push('\u{c}'),
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'u' | 'U' => {
                        let n = if e == 'u' { 4 } else { 8 };
                        let hex: String = (0..n)
                            .filter_map(|_| chars.next().map(|(_, h)| h))
                            .collect();
                        out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                    }
                    _ => return None,
                }
            }
            _ => out.push(c),
        }
    }
    None
}

/// A value and what follows it on the line (a comment or nothing).
fn value(s: &str) -> Option<(Value, &str)> {
    if let Some(r) = s.strip_prefix('"') {
        let (v, n) = basic_string(r)?;
        return Some((Value::String(v), &r[n..]));
    }
    if let Some(r) = s.strip_prefix('\'') {
        let end = r.find('\'')?;
        return Some((Value::String(r[..end].to_string()), &r[end + 1..]));
    }
    let end = s.find('#').unwrap_or(s.len());
    let word = s[..end].trim();
    let v = match word {
        "true" => Value::Boolean(true),
        "false" => Value::Boolean(false),
        _ => number(word).unwrap_or(Value::Other),
    };
    Some((v, &s[end..]))
}

/// How far `s` opens (positive) or closes brackets and braces, outside
/// strings: an array or inline table that goes on to the next lines.
fn depth(s: &str) -> i32 {
    let (mut d, mut quote) = (0, None);
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some('"'), '\\') => {
                chars.next();
            }
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '#') => break,
            (None, '[' | '{') => d += 1,
            (None, ']' | '}') => d -= 1,
            _ => {}
        }
    }
    d
}

/// The slot of `key` in `t`, added when it is new.
fn slot<'a>(t: &'a mut Table, key: &str, new: impl FnOnce() -> Value) -> &'a mut Value {
    let i = match t.iter().position(|(k, _)| k == key) {
        Some(i) => i,
        None => {
            t.push((key.to_string(), new()));
            t.len() - 1
        }
    };
    &mut t[i].1
}

fn table_at<'a>(root: &'a mut Table, path: &[String]) -> Option<&'a mut Table> {
    let mut t = root;
    for part in path {
        t = match slot(t, part, || Value::Table(Table::new())) {
            Value::Table(t) => t,
            _ => return None,
        };
    }
    Some(t)
}

/// A decimal number such as `12`, `-3` or `12.5` (no exponent: the theme
/// files have none).
fn number(word: &str) -> Option<Value> {
    let (neg, digits) = match word.strip_prefix('-') {
        Some(d) => (true, d),
        None => (false, word.strip_prefix('+').unwrap_or(word)),
    };
    let (whole, frac) = match digits.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (digits, None),
    };
    let int = |s: &str| -> Option<i64> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit() || b == b'_') {
            return None;
        }
        s.bytes().filter(u8::is_ascii_digit).try_fold(0i64, |n, b| {
            n.checked_mul(10)?.checked_add(i64::from(b - b'0'))
        })
    };
    let w = int(whole)?;
    let sign = if neg { -1 } else { 1 };
    match frac {
        None => Some(Value::Integer(sign * w)),
        Some(f) => {
            let places = f.bytes().filter(u8::is_ascii_digit).count() as i32;
            let v = w as f64 + int(f)? as f64 / 10f64.powi(places);
            Some(Value::Float(sign as f64 * v))
        }
    }
}

pub fn parse(text: &str) -> Result<Value, String> {
    let mut root = Table::new();
    let mut section: Vec<String> = Vec::new();
    let mut open = 0i32;
    let mut multi: Option<&str> = None;
    for (n, line) in text.lines().enumerate() {
        let bad = || format!("line {}: not understood", n + 1);
        if let Some(q) = multi {
            if line.contains(q) {
                multi = None;
            }
            continue;
        }
        if open > 0 {
            open += depth(line);
            continue;
        }
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(r) = line.strip_prefix('[') {
            if r.starts_with('[') {
                // An array of tables: nothing the theme reads.
                section = vec![String::new()];
                continue;
            }
            let end = r.rfind(']').ok_or_else(bad)?;
            section = key_path(&r[..end]).ok_or_else(bad)?;
            table_at(&mut root, &section).ok_or_else(bad)?;
            continue;
        }
        let eq = line.find('=').ok_or_else(bad)?;
        let key = key_path(&line[..eq]).ok_or_else(bad)?;
        let rest = line[eq + 1..].trim_start();
        let v = if let Some(q) = ["\"\"\"", "'''"].into_iter().find(|q| rest.starts_with(q)) {
            if !rest[3..].contains(q) {
                multi = Some(q);
            }
            Value::Other
        } else if rest.starts_with('[') || rest.starts_with('{') {
            open = depth(rest);
            Value::Other
        } else {
            let (v, after) = value(rest).ok_or_else(bad)?;
            let after = after.trim_start();
            if !after.is_empty() && !after.starts_with('#') {
                return Err(bad());
            }
            v
        };
        if section.first().is_some_and(|s| s.is_empty()) {
            continue;
        }
        let (last, parents) = key.split_last().ok_or_else(bad)?;
        let mut path = section.clone();
        path.extend_from_slice(parents);
        let t = table_at(&mut root, &path).ok_or_else(bad)?;
        *slot(t, last, || Value::Other) = v;
    }
    Ok(Value::Table(root))
}

#[cfg(all(test, feature = "toml"))]
mod tests {
    use super::*;

    #[test]
    fn theme_files_read_like_toml() {
        let text = r##"# NIRUWM
theme = "niru-nord" # the palette
font_path = '~/fonts/My Mono.ttf'
font_size = 12
gap = 1.5
autostart = [
  "nirubar",   # [not a table]
  "nirunotify",
]
note = """
theme = "wrong"
"""
inline = { a = 1, b = [2, 3] }

[colors]
background = "#2e3440"
"focus" = "88c0d0"

[bar.modules]
clock = "on"
"##;
        let v: Value = text.parse().unwrap();
        let t: toml::Value = text.parse().unwrap();
        for key in ["theme", "font_path"] {
            assert_eq!(
                v.get(key).and_then(Value::as_str),
                t.get(key).and_then(toml::Value::as_str)
            );
        }
        assert_eq!(v.get("font_size").and_then(Value::as_integer), Some(12));
        assert_eq!(v.get("gap").and_then(Value::as_float), Some(1.5));
        let b: Value = "bar = true\n".parse().unwrap();
        assert_eq!(b.get("bar").and_then(Value::as_bool), Some(true));
        assert_eq!(v.get("note"), Some(&Value::Other));
        let colors = v.get("colors").and_then(Value::as_table).unwrap();
        let tc = t.get("colors").and_then(toml::Value::as_table).unwrap();
        assert_eq!(colors.len(), tc.len());
        for (k, x) in colors {
            assert_eq!(x.as_str(), tc[k].as_str());
        }
        let n: Value = "a = -3\nb = 12.25\nc = 1_000\nd = 1e3\n".parse().unwrap();
        assert_eq!(n.get("a").and_then(Value::as_integer), Some(-3));
        assert_eq!(n.get("b").and_then(Value::as_float), Some(12.25));
        assert_eq!(n.get("c").and_then(Value::as_integer), Some(1000));
        assert_eq!(n.get("d"), Some(&Value::Other));
        let modules = v.get("bar").and_then(|b| b.get("modules")).unwrap();
        assert_eq!(modules.get("clock").and_then(Value::as_str), Some("on"));
        assert!("bar = true\n[bar.modules]\n".parse::<Value>().is_err());
        let v: Value = "[a.b]\nc = \"x\\u00e5\"\n".parse().unwrap();
        assert_eq!(
            v.get("a")
                .and_then(|a| a.get("b"))
                .and_then(|b| b.get("c"))
                .and_then(Value::as_str),
            Some("xå")
        );
        assert!("key".parse::<Value>().is_err());
        assert!("[colors\n".parse::<Value>().is_err());
    }
}
