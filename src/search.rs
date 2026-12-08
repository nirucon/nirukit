//! The suite's one search engine: how a typed query matches and orders rows.
//!
//! NIRULAUNCHER (every view and NIRUPANEL) and NIRUSETTINGS rank with these
//! functions, so the same words give the same best answer everywhere. Pure
//! std, no allocation per comparison beyond the folded query.
//!
//! - [`fold`]: lowercase text with diacritics folded (`é` to `e`).
//! - [`Fields`]: the five texts a row is matched on, exact and folded, built
//!   once per row; [`Fields::score`] is the query's score (lower is better).
//! - [`term_rank`]: the order of match kinds for one word.
//! - [`Usage`]: launch frecency, only a tie-breaker inside one score.
//! - [`rank`] / [`Index`]: favourites, score, frecency, shorter label.
//! - [`Kind`] and [`best_of`]: one order across kinds of rows (the panel's
//!   Top hit and the unified launcher view).
//! - [`highlight`]: which characters of a label to underline.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Fold a lowercase Latin letter with a diacritic to its base letter, one
/// character for one, so match positions stay the same in both strings.
pub fn fold_char(ch: char) -> char {
    match ch {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' => 'c',
        'ď' | 'đ' => 'd',
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
        'ķ' => 'k',
        'ĺ' | 'ļ' | 'ľ' | 'ł' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' => 's',
        'ţ' | 'ť' => 't',
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

/// [`fold_char`] over a string (expects lowercase text).
pub fn fold(text: &str) -> String {
    text.chars().map(fold_char).collect()
}

/// True when every character of `needle` appears in `haystack` in order.
pub fn subsequence(haystack: &str, needle: &str) -> bool {
    let mut wanted = needle.chars();
    let Some(mut next) = wanted.next() else {
        return true;
    };
    for ch in haystack.chars() {
        if ch == next {
            match wanted.next() {
                Some(ch) => next = ch,
                None => return true,
            }
        }
    }
    false
}

/// How strongly one lowercase word matches a row; lower is better.
///
/// The order is deliberate: exact and prefix matches stay in front of a
/// multiword hit, metadata comes after the visible name, and fuzzy matching
/// is last so a typo never hides an obvious result.
pub fn term_rank(
    term: &str,
    name: &str,
    label: &str,
    group: &str,
    detail: &str,
    keywords: &str,
) -> Option<u8> {
    if name == term {
        Some(0)
    } else if name.starts_with(term) || label.starts_with(term) {
        Some(1)
    } else if name
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|word| word == term)
    {
        Some(2)
    } else if name.contains(term) || label.contains(term) {
        Some(3)
    } else if keywords.contains(term) || group.contains(term) || detail.contains(term) {
        Some(4)
    } else if term.chars().count() >= 3 && (subsequence(name, term) || subsequence(label, term)) {
        Some(5)
    } else {
        None
    }
}

/// The lowercased texts of one row (name, label, group, detail, keywords),
/// plus the same texts with diacritics folded.
#[derive(Clone, Debug, Default)]
pub struct Fields {
    exact: [String; 5],
    folded: [String; 5],
    /// The length of the lowercased label, the tie-breaker "closer match".
    label_len: usize,
}

impl Fields {
    pub fn new(name: &str, label: &str, group: &str, detail: &str, keywords: &str) -> Self {
        let exact = [
            name.to_lowercase(),
            label.to_lowercase(),
            group.to_lowercase(),
            detail.to_lowercase(),
            keywords.to_lowercase(),
        ];
        let folded = exact.clone().map(|text| fold(&text));
        let label_len = exact[1].len();
        Self {
            exact,
            folded,
            label_len,
        }
    }

    /// The lowercased label.
    pub fn label(&self) -> &str {
        &self.exact[1]
    }

    /// The rank of one lowercase word; lower is better. A match on the exact
    /// text ranks ahead of the same kind of match that needed folding, so
    /// `é` finds `é` first while `e` still finds `é`.
    pub fn rank(&self, term: &str) -> Option<u8> {
        self.rank_folded(term, &fold(term))
    }

    fn rank_folded(&self, term: &str, folded_term: &str) -> Option<u8> {
        let [name, label, group, detail, keywords] = &self.exact;
        let exact = term_rank(term, name, label, group, detail, keywords).map(|rank| rank * 2);
        if exact == Some(0) {
            return exact;
        }
        let [name, label, group, detail, keywords] = &self.folded;
        let folded =
            term_rank(folded_term, name, label, group, detail, keywords).map(|rank| rank * 2 + 1);
        match (exact, folded) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// The score of a whole query (the sum over its words, every word must
    /// match); `Some(0)` for an empty query.
    pub fn score(&self, query: &Query) -> Option<u16> {
        let mut total = 0u16;
        for (term, folded) in query.terms.iter().zip(&query.folded) {
            total += u16::from(self.rank_folded(term, folded)?);
        }
        Some(total)
    }
}

/// A typed query, split into lowercase words and folded once.
#[derive(Clone, Debug, Default)]
pub struct Query {
    terms: Vec<String>,
    folded: Vec<String>,
}

impl Query {
    pub fn new(text: &str) -> Self {
        let terms: Vec<String> = text
            .trim()
            .to_lowercase()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let folded = terms.iter().map(|t| fold(t)).collect();
        Self { terms, folded }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    pub fn terms(&self) -> &[String] {
        &self.terms
    }
}

// ------------------------------------------------------------------ usage

/// A launch loses half its weight every week, so last week's daily app
/// ranks above one used a lot two months ago.
const HALF_LIFE_SECS: f64 = 7.0 * 86_400.0;

/// Launch rows a history file keeps; older launches are dropped first.
pub const MAX_USAGE_ROWS: usize = 500;

/// Launch history: the newest launch and the decayed launch count per key.
#[derive(Clone, Debug, Default)]
pub struct Usage {
    last: HashMap<String, u64>,
    score: HashMap<String, f64>,
}

impl Usage {
    /// Build the score from `(key, unix seconds)` rows at time `now`.
    pub fn from_rows<'a>(rows: impl IntoIterator<Item = (&'a str, u64)>, now: u64) -> Self {
        let mut usage = Self::default();
        for (key, stamp) in rows {
            let age = now.saturating_sub(stamp) as f64;
            *usage.score.entry(key.to_string()).or_default() += 0.5f64.powf(age / HALF_LIFE_SECS);
            let last = usage.last.entry(key.to_string()).or_default();
            *last = (*last).max(stamp);
        }
        usage
    }

    /// The frecency of `key`, scaled to an integer so it sorts exactly.
    pub fn score(&self, key: &str) -> u32 {
        self.score
            .get(key)
            .map(|value| (value * 1000.0).round().clamp(0.0, u32::MAX as f64) as u32)
            .unwrap_or(0)
    }

    pub fn last(&self, key: &str) -> Option<u64> {
        self.last.get(key).copied()
    }

    pub fn is_empty(&self) -> bool {
        self.last.is_empty()
    }
}

/// Now, in unix seconds.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Parse `key<TAB>unix-seconds` rows, skipping anything else.
pub fn parse_usage(text: &str) -> Vec<(String, u64)> {
    text.lines()
        .filter_map(|line| {
            let (key, stamp) = line.rsplit_once('\t')?;
            let stamp = stamp.trim().parse::<u64>().ok()?;
            (!key.is_empty()).then(|| (key.to_string(), stamp))
        })
        .collect()
}

/// Read a history file (the newest [`MAX_USAGE_ROWS`] rows).
pub fn load_usage(path: &Path, now: u64) -> Usage {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let rows = parse_usage(&text);
    let skip = rows.len().saturating_sub(MAX_USAGE_ROWS);
    Usage::from_rows(
        rows.iter()
            .skip(skip)
            .map(|(key, stamp)| (key.as_str(), *stamp)),
        now,
    )
}

/// Append one launch and keep the newest [`MAX_USAGE_ROWS`] rows, oldest
/// first, written through a temporary file and a rename.
pub fn record_usage(path: &Path, key: &str, now: u64) {
    if key.is_empty() || key.contains('\n') {
        return;
    }
    let mut rows = parse_usage(&std::fs::read_to_string(path).unwrap_or_default());
    rows.push((key.to_string(), now));
    rows.sort_by_key(|(_, stamp)| *stamp);
    let skip = rows.len().saturating_sub(MAX_USAGE_ROWS);
    let text: String = rows
        .iter()
        .skip(skip)
        .map(|(key, stamp)| format!("{key}\t{stamp}\n"))
        .collect();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let temporary = path.with_extension(format!("tsv.{}", std::process::id()));
    if std::fs::write(&temporary, text).is_ok() && std::fs::rename(&temporary, path).is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
}

// ---------------------------------------------------------------- ranking

/// A row that can be searched.
pub trait Entry {
    /// A stable id, for the launch history.
    fn key(&self) -> &str;
    /// The texts it is matched on.
    fn fields(&self) -> Fields;
    /// Pinned rows come first.
    fn favorite(&self) -> bool {
        false
    }
}

/// The ordered rows for a query, and which of them form the "Recent" block.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ranked {
    pub order: Vec<usize>,
    pub recent: std::ops::Range<usize>,
}

/// How many recent rows an empty query shows after the favourites.
pub const RECENT_ROWS: usize = 5;

/// How many favourites are pinned at most.
pub const FAVORITES: usize = 5;

/// Rows with their fields built once, to rank many queries quickly (a
/// panel that searches on every key press).
#[derive(Clone, Debug, Default)]
pub struct Index {
    keys: Vec<String>,
    fields: Vec<Fields>,
    favorite: Vec<bool>,
}

impl Index {
    pub fn new<T: Entry>(items: &[T]) -> Self {
        Self {
            keys: items.iter().map(|i| i.key().to_string()).collect(),
            fields: items.iter().map(Entry::fields).collect(),
            favorite: items.iter().map(Entry::favorite).collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// The score of row `i`, `None` when the query does not match it.
    pub fn score(&self, i: usize, query: &Query) -> Option<u16> {
        self.fields.get(i)?.score(query)
    }

    /// Every match with its place in the one order, best first: what
    /// [`best_of`] merges across kinds.
    pub fn scored(&self, kind: Kind, query: &Query, usage: &Usage) -> Vec<Scored> {
        let mut hits: Vec<Scored> = (0..self.len())
            .filter_map(|i| {
                let score = self.fields[i].score(query)?;
                Some(Scored {
                    kind,
                    index: i,
                    pinned: self.favorite[i],
                    score,
                    frecency: if query.is_empty() {
                        0
                    } else {
                        usage.score(&self.keys[i])
                    },
                    label_len: if query.is_empty() {
                        0
                    } else {
                        self.fields[i].label_len
                    },
                })
            })
            .collect();
        hits.sort_by(|a, b| {
            a.within(b)
                .then_with(|| {
                    self.fields[a.index]
                        .label()
                        .cmp(self.fields[b.index].label())
                })
                .then_with(|| a.index.cmp(&b.index))
        });
        hits
    }

    /// Every match in the one order across kinds, when the rows of one list
    /// are of several kinds (the unified launcher view): the same order
    /// [`best_of`] gives for the kinds ranked one by one.
    pub fn scored_by(
        &self,
        kind_of: impl Fn(usize) -> Kind,
        query: &Query,
        usage: &Usage,
    ) -> Vec<Scored> {
        let mut hits: Vec<Scored> = (0..self.len())
            .filter_map(|i| {
                let score = self.fields[i].score(query)?;
                Some(Scored {
                    kind: kind_of(i),
                    index: i,
                    pinned: self.favorite[i],
                    score,
                    frecency: usage.score(&self.keys[i]),
                    label_len: self.fields[i].label_len,
                })
            })
            .collect();
        hits.sort_by(|a, b| {
            a.across(b)
                .then_with(|| {
                    self.fields[a.index]
                        .label()
                        .cmp(self.fields[b.index].label())
                })
                .then_with(|| a.index.cmp(&b.index))
        });
        hits
    }

    /// Order rows for a query.
    ///
    /// Favourites come first (at most five, by label). While searching the
    /// text match decides; launch frecency only orders rows whose match is
    /// equally good, then a shorter label. With an empty query and `recent`,
    /// the most recently launched rows (up to five) follow the favourites,
    /// then the rest alphabetically.
    pub fn rank(&self, query: &Query, usage: &Usage, recent: bool) -> Ranked {
        let mut favorites: Vec<usize> = (0..self.len()).filter(|&i| self.favorite[i]).collect();
        favorites.sort_by(|a, b| self.fields[*a].label().cmp(self.fields[*b].label()));
        favorites.truncate(FAVORITES);
        let pinned: HashSet<usize> = favorites.iter().copied().collect();
        let recent_rows: Vec<usize> = if recent && query.is_empty() && !usage.is_empty() {
            let mut used: Vec<(u64, usize)> = (0..self.len())
                .filter(|i| !pinned.contains(i))
                .filter_map(|i| usage.last(&self.keys[i]).map(|stamp| (stamp, i)))
                .collect();
            used.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            let mut seen = HashSet::new();
            used.into_iter()
                .filter(|(_, i)| seen.insert(self.keys[*i].as_str()))
                .map(|(_, i)| i)
                .take(RECENT_ROWS)
                .collect()
        } else {
            Vec::new()
        };
        let recent_set: HashSet<usize> = recent_rows.iter().copied().collect();
        let mut hits: Vec<(bool, u16, Reverse<u32>, usize, usize)> = (0..self.len())
            .filter(|i| !recent_set.contains(i))
            .filter_map(|i| {
                let score = self.fields[i].score(query)?;
                let (frecency, length) = if query.is_empty() {
                    (0, 0)
                } else {
                    (usage.score(&self.keys[i]), self.fields[i].label_len)
                };
                Some((!pinned.contains(&i), score, Reverse(frecency), length, i))
            })
            .collect();
        hits.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
                .then_with(|| a.3.cmp(&b.3))
                .then_with(|| self.fields[a.4].label().cmp(self.fields[b.4].label()))
                .then_with(|| a.4.cmp(&b.4))
        });
        let pinned_count = hits.iter().take_while(|hit| !hit.0).count();
        let mut order: Vec<usize> = hits.into_iter().map(|hit| hit.4).collect();
        let recent_range = pinned_count..pinned_count + recent_rows.len();
        order.splice(pinned_count..pinned_count, recent_rows);
        Ranked {
            order,
            recent: recent_range,
        }
    }
}

/// [`Index::rank`] for rows ranked once.
pub fn rank<T: Entry>(items: &[T], query: &str, usage: &Usage, recent: bool) -> Ranked {
    Index::new(items).rank(&Query::new(query), usage, recent)
}

/// What a row is, for the one order across kinds. Between equally good text
/// matches the earlier kind wins: an app before a window of it, a setting
/// before a manual heading that names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    App,
    Window,
    Setting,
    Action,
    Command,
    Key,
    Computer,
    Clip,
    Notification,
    Manual,
    File,
}

impl Kind {
    pub const ALL: [Kind; 11] = [
        Kind::App,
        Kind::Window,
        Kind::Setting,
        Kind::Action,
        Kind::Command,
        Kind::Key,
        Kind::Computer,
        Kind::Clip,
        Kind::Notification,
        Kind::Manual,
        Kind::File,
    ];

    /// The name used on command lines and in JSON (`setting`).
    pub fn name(self) -> &'static str {
        match self {
            Kind::App => "app",
            Kind::Window => "window",
            Kind::Setting => "setting",
            Kind::Action => "action",
            Kind::Command => "command",
            Kind::Key => "key",
            Kind::Computer => "computer",
            Kind::Clip => "clip",
            Kind::Notification => "notification",
            Kind::Manual => "manual",
            Kind::File => "file",
        }
    }

    pub fn from_name(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == name)
    }
}

/// One match in the one order across kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scored {
    pub kind: Kind,
    /// The row's place in its own list.
    pub index: usize,
    pub pinned: bool,
    /// The text score; lower is better.
    pub score: u16,
    pub frecency: u32,
    pub label_len: usize,
}

impl Scored {
    /// The order inside one kind: pinned, score, frecency, shorter label.
    fn within(&self, other: &Scored) -> std::cmp::Ordering {
        (!self.pinned)
            .cmp(&!other.pinned)
            .then_with(|| self.score.cmp(&other.score))
            .then_with(|| other.frecency.cmp(&self.frecency))
            .then_with(|| self.label_len.cmp(&other.label_len))
    }

    /// The order across kinds: pinned rows, the text score, frecency, the
    /// kind, then a shorter label.
    fn across(&self, other: &Scored) -> std::cmp::Ordering {
        (!self.pinned)
            .cmp(&!other.pinned)
            .then_with(|| self.score.cmp(&other.score))
            .then_with(|| other.frecency.cmp(&self.frecency))
            .then_with(|| self.kind.cmp(&other.kind))
            .then_with(|| self.label_len.cmp(&other.label_len))
    }
}

/// Merge the matches of several kinds (each list best first, as
/// [`Index::scored`] returns it) into the one order. The order inside each
/// kind is kept, so a kind's own list and the merged list never disagree.
pub fn best_of(lists: Vec<Vec<Scored>>) -> Vec<Scored> {
    let mut at = vec![0usize; lists.len()];
    let mut out = Vec::with_capacity(lists.iter().map(Vec::len).sum());
    loop {
        let mut best: Option<(usize, &Scored)> = None;
        for (k, list) in lists.iter().enumerate() {
            let Some(head) = list.get(at[k]) else {
                continue;
            };
            if best.is_none_or(|(_, b)| head.across(b).is_lt()) {
                best = Some((k, head));
            }
        }
        let Some((k, hit)) = best else { return out };
        out.push(*hit);
        at[k] += 1;
    }
}

// -------------------------------------------------------------- highlight

/// The part of a row a query matched, for drawing.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Highlight {
    /// Character positions in the label to underline.
    pub positions: Vec<usize>,
    /// A keyword or detail word, when the visible label did not match.
    pub keyword: Option<String>,
}

/// Where each query word matched a row: a substring of the label (exact,
/// then with diacritics folded, a word start preferred), else its letters in
/// order, else a word from the keywords or detail.
pub fn highlight(label: &str, keywords: &str, detail: &str, query: &str) -> Highlight {
    let lower: Vec<char> = label
        .chars()
        .map(|ch| ch.to_lowercase().next().unwrap_or(ch))
        .collect();
    let folded: Vec<char> = lower.iter().map(|&ch| fold_char(ch)).collect();
    let mut found = Highlight::default();
    for term in query.to_lowercase().split_whitespace() {
        let term: Vec<char> = term.chars().collect();
        let term_folded: Vec<char> = term.iter().map(|&ch| fold_char(ch)).collect();
        let at = |haystack: &[char], needle: &[char]| {
            (needle.len() <= haystack.len())
                .then(|| {
                    let starts: Vec<usize> = (0..=haystack.len() - needle.len())
                        .filter(|&start| haystack[start..start + needle.len()] == *needle)
                        .collect();
                    starts
                        .iter()
                        .copied()
                        .find(|&start| start == 0 || !haystack[start - 1].is_alphanumeric())
                        .or_else(|| starts.first().copied())
                })
                .flatten()
        };
        if let Some(start) = at(&lower, &term).or_else(|| at(&folded, &term_folded)) {
            found.positions.extend(start..start + term.len());
            continue;
        }
        if term.len() >= 3 {
            let mut positions = Vec::new();
            let mut wanted = term_folded.iter().peekable();
            for (index, ch) in folded.iter().enumerate() {
                if wanted.peek() == Some(&ch) {
                    positions.push(index);
                    wanted.next();
                }
            }
            if wanted.peek().is_none() {
                found.positions.extend(positions);
                continue;
            }
        }
        if found.keyword.is_none() {
            let wanted: String = term_folded.iter().collect();
            found.keyword = keywords
                .split_whitespace()
                .chain(detail.split_whitespace())
                .find(|word| fold(&word.to_lowercase()).contains(&wanted))
                .map(|word| {
                    word.trim_matches(|ch: char| !ch.is_alphanumeric())
                        .to_string()
                })
                .filter(|word| !word.is_empty());
        }
    }
    found.positions.sort_unstable();
    found.positions.dedup();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;

    struct Row {
        key: String,
        name: String,
        group: String,
        keywords: String,
        favorite: bool,
    }

    impl Entry for Row {
        fn key(&self) -> &str {
            &self.key
        }
        fn fields(&self) -> Fields {
            let label = format!("{} · {}", self.group, self.name);
            Fields::new(&self.name, &label, &self.group, "", &self.keywords)
        }
        fn favorite(&self) -> bool {
            self.favorite
        }
    }

    fn row(name: &str) -> Row {
        Row {
            key: format!("k:{name}"),
            name: name.into(),
            group: "Applications".into(),
            keywords: String::new(),
            favorite: false,
        }
    }

    fn names(items: &[Row], order: &[usize]) -> Vec<String> {
        order.iter().map(|&i| items[i].name.clone()).collect()
    }

    #[test]
    fn folding_keeps_positions() {
        assert_eq!(fold("écran skärm"), "ecran skarm");
        assert_eq!(fold("é").chars().count(), 1);
        assert_eq!(fold_char('Q'), 'Q');
    }

    #[test]
    fn match_kinds_are_ordered() {
        let r = |t: &str| {
            term_rank(
                t,
                "firefox",
                "applications · firefox",
                "applications",
                "",
                "web browser",
            )
        };
        assert_eq!(r("firefox"), Some(0));
        assert_eq!(r("fire"), Some(1));
        assert_eq!(r("refo"), Some(3));
        assert_eq!(r("browser"), Some(4));
        assert_eq!(r("ffx"), Some(5));
        assert_eq!(r("zz"), None);
    }

    #[test]
    fn exact_text_ranks_before_folded_text() {
        let items = vec![row("Écran"), row("Ecrin"), row("Café")];
        let usage = Usage::default();
        assert_eq!(
            names(&items, &rank(&items, "ecr", &usage, false).order),
            ["Ecrin", "Écran"]
        );
        assert_eq!(
            names(&items, &rank(&items, "écr", &usage, false).order),
            ["Écran", "Ecrin"]
        );
        assert_eq!(
            names(&items, &rank(&items, "cafe", &usage, false).order),
            ["Café"]
        );
    }

    #[test]
    fn frecency_only_breaks_ties() {
        let items = vec![row("Files"), row("Firefox"), row("Fish")];
        let now = 50 * DAY;
        let usage = Usage::from_rows([("k:Firefox", now - DAY), ("k:Fish", now - 40 * DAY)], now);
        assert_eq!(
            names(&items, &rank(&items, "fi", &usage, false).order),
            ["Firefox", "Fish", "Files"]
        );
        let items = vec![row("Code"), row("Codeblocks")];
        let rows: Vec<(&str, u64)> = (0..30).map(|h| ("k:Codeblocks", now - h * 3600)).collect();
        let usage = Usage::from_rows(rows, now);
        assert_eq!(
            names(&items, &rank(&items, "code", &usage, false).order)[0],
            "Code"
        );
    }

    #[test]
    fn favourites_then_recent_then_alphabetical() {
        let mut items: Vec<Row> = ["Alpha", "Beta", "Gamma", "Hotel"]
            .iter()
            .map(|n| row(n))
            .collect();
        items[3].favorite = true;
        let now = 10 * DAY;
        let usage = Usage::from_rows([("k:Gamma", now - 5), ("k:Beta", now - 9)], now);
        let ranked = rank(&items, "", &usage, true);
        assert_eq!(
            names(&items, &ranked.order),
            ["Hotel", "Gamma", "Beta", "Alpha"]
        );
        assert_eq!(ranked.recent, 1..3);
        assert!(rank(&items, "a", &usage, true).recent.is_empty());
    }

    #[test]
    fn every_word_must_match_in_any_order() {
        let mut ff = row("Firefox");
        ff.keywords = "web browser".into();
        let items = vec![ff, row("Files")];
        let usage = Usage::default();
        assert_eq!(rank(&items, "browser web", &usage, false).order, [0]);
        assert!(rank(&items, "web files", &usage, false).order.is_empty());
    }

    #[test]
    fn best_of_merges_kinds_and_keeps_each_kind_in_order() {
        let apps = vec![row("Terminal"), row("Settings")];
        let mut settings = vec![row("Terminal font"), row("Gap")];
        for s in &mut settings {
            s.group = "Settings".into();
        }
        let usage = Usage::default();
        let q = Query::new("term");
        let a = Index::new(&apps).scored(Kind::App, &q, &usage);
        let s = Index::new(&settings).scored(Kind::Setting, &q, &usage);
        let merged = best_of(vec![s.clone(), a.clone()]);
        assert_eq!(
            merged[0].kind,
            Kind::App,
            "an app wins a tie with a setting"
        );
        assert_eq!(merged.len(), a.len() + s.len());
        // An exact setting name beats a prefix app match.
        let q = Query::new("gap");
        let a = Index::new(&apps).scored(Kind::App, &q, &usage);
        let s = Index::new(&settings).scored(Kind::Setting, &q, &usage);
        assert!(a.is_empty());
        let merged = best_of(vec![a, s]);
        assert_eq!((merged[0].kind, merged[0].index), (Kind::Setting, 1));
        assert_eq!(Kind::from_name("setting"), Some(Kind::Setting));
        assert!(best_of(Vec::new()).is_empty());
    }

    #[test]
    fn scored_by_equals_best_of_over_kinds() {
        let items: Vec<Row> = ["Term", "Terminal", "Termite", "Teams", "Tempo"]
            .iter()
            .map(|n| row(n))
            .collect();
        let kinds = [
            Kind::Setting,
            Kind::App,
            Kind::Setting,
            Kind::App,
            Kind::Manual,
        ];
        let usage = Usage::default();
        let q = Query::new("te");
        let all = Index::new(&items).scored_by(|i| kinds[i], &q, &usage);
        let mut lists = Vec::new();
        for kind in [Kind::App, Kind::Setting, Kind::Manual] {
            let picked: Vec<usize> = (0..items.len()).filter(|&i| kinds[i] == kind).collect();
            let sub: Vec<Row> = picked.iter().map(|&i| row(&items[i].name)).collect();
            let mut scored = Index::new(&sub).scored(kind, &q, &usage);
            for s in &mut scored {
                s.index = picked[s.index];
            }
            lists.push(scored);
        }
        let merged = best_of(lists);
        let a: Vec<(Kind, usize)> = all.iter().map(|s| (s.kind, s.index)).collect();
        let b: Vec<(Kind, usize)> = merged.iter().map(|s| (s.kind, s.index)).collect();
        assert_eq!(a, b);
    }

    #[test]
    fn scored_and_rank_agree() {
        let items: Vec<Row> = ["Files", "Firefox", "Fish", "Find", "Fin"]
            .iter()
            .map(|n| row(n))
            .collect();
        let usage = Usage::from_rows([("k:Fish", 100)], 200);
        let index = Index::new(&items);
        let q = Query::new("fi");
        let a: Vec<usize> = index
            .scored(Kind::App, &q, &usage)
            .iter()
            .map(|s| s.index)
            .collect();
        assert_eq!(a, index.rank(&q, &usage, false).order);
    }

    #[test]
    fn highlight_marks_label_or_names_a_keyword() {
        let h = highlight("Applications · Firefox", "", "", "fire");
        assert_eq!(h.positions, vec![15, 16, 17, 18]);
        assert_eq!(
            highlight("Thunderbird", "", "", "tbd").positions,
            vec![0, 7, 10]
        );
        let h = highlight("Kitty", "terminal shell", "", "shell");
        assert!(h.positions.is_empty());
        assert_eq!(h.keyword.as_deref(), Some("shell"));
    }

    #[test]
    fn usage_file_round_trip() {
        let dir = std::env::temp_dir().join(format!("nk-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("usage.tsv");
        for i in 0..(MAX_USAGE_ROWS + 3) {
            record_usage(&file, "a", 1000 + i as u64);
        }
        record_usage(&file, "bad\nkey", 5);
        let rows = parse_usage(&std::fs::read_to_string(&file).unwrap());
        assert_eq!(rows.len(), MAX_USAGE_ROWS);
        let usage = load_usage(&file, 3000);
        assert_eq!(usage.last("a"), Some(1000 + MAX_USAGE_ROWS as u64 + 2));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
