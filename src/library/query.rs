//! What's typed in the search box: words to find in a file's path (or its categories), and
//! filters on what's known of it, such as `length<4s`, `tris:1k..5k`, `dim<=512x512` or
//! `ext:png,jpg`.
//!
//! A filter is a field, a comparison and a value: `<`, `<=`, `>`, `>=`, `=`, or `:` for "is" or a
//! range (`a..b`, either end left open; `a-b` too). `:` can also come before a comparison
//! (`length:<4s`). Anything that doesn't read as a filter is a word.

use crate::facts::{FactTable, Measure};

use super::Entry;

/// A parsed search.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    /// Lowercase.
    words: Vec<String>,
    filters: Vec<Filter>,
}

#[derive(Clone, Debug, PartialEq)]
enum Filter {
    /// One of these extensions, lowercase, without the dot.
    Extension(Vec<String>),
    /// The file's size in bytes.
    FileSize(Bound),
    Measured(Measure, Bound),
}

/// Where a value has to be: above `low` and below `high`, each end included or not.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Bound {
    low: Option<End>,
    high: Option<End>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct End {
    value: f64,
    included: Inclusion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Inclusion {
    Included,
    Excluded,
}

impl Bound {
    fn contains(self, value: f64) -> bool {
        let above = self.low.is_none_or(|end| match end.included {
            Inclusion::Included => value >= end.value,
            Inclusion::Excluded => value > end.value,
        });
        let below = self.high.is_none_or(|end| match end.included {
            Inclusion::Included => value <= end.value,
            Inclusion::Excluded => value < end.value,
        });
        above && below
    }
}

/// What a field's values are, and so how they're read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    /// A count: pixels, vertices, channels. `1.5k` is 1,500.
    Count,
    /// `4s`, `500ms`, `2m`, `1:30`; plain numbers are seconds.
    Seconds,
    /// `44100`, `44.1k`, `48khz`.
    Hertz,
    /// `200kb`, `1.5mb`, `2g`; plain numbers are bytes. A kilobyte is 1,024 bytes, as shown.
    Bytes,
}

/// The fields a filter can be on, by every name it goes by.
enum Field {
    Extension,
    FileSize,
    /// Width and height at once: `dim<=512x512`, or `dim<=512` for both.
    Dimensions,
    Measured(Measure),
}

impl Field {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "ext" | "extension" | "type" => Self::Extension,
            "size" | "filesize" => Self::FileSize,
            "dim" | "dims" | "dimensions" | "res" | "resolution" => Self::Dimensions,
            "width" => Self::Measured(Measure::Width),
            "height" => Self::Measured(Measure::Height),
            "length" | "len" | "duration" => Self::Measured(Measure::Length),
            "rate" | "samplerate" => Self::Measured(Measure::SampleRate),
            "channels" => Self::Measured(Measure::Channels),
            "vertices" | "verts" | "vertex" => Self::Measured(Measure::Vertices),
            "triangles" | "tris" | "tri" | "polys" | "poly" | "faces" => Self::Measured(Measure::Triangles),
            _ => return None,
        })
    }
}

fn unit_of(measure: Measure) -> Unit {
    match measure {
        Measure::Length => Unit::Seconds,
        Measure::SampleRate => Unit::Hertz,
        Measure::Width
        | Measure::Height
        | Measure::Area
        | Measure::Channels
        | Measure::Vertices
        | Measure::Triangles => Unit::Count,
    }
}

/// How a filter compares, and the value it compares with, still as typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Comparison {
    Less,
    AtMost,
    More,
    AtLeast,
    /// `:` or `=`: equal to the value, or within a range.
    Is,
}

impl Query {
    pub fn parse(text: &str) -> Self {
        let mut query = Self::default();
        for token in text.split_whitespace() {
            let lower = token.to_lowercase();
            match parse_filter(&lower) {
                Some(filters) => query.filters.extend(filters),
                None => query.words.push(lower),
            }
        }
        query
    }

    /// The words to find in a file's path or categories, lowercase.
    pub fn words(&self) -> impl Iterator<Item = &str> {
        self.words.iter().map(String::as_str)
    }

    /// The measures the filters need to know of a file before it can be shown.
    pub fn measures(&self) -> impl Iterator<Item = Measure> + '_ {
        self.filters.iter().filter_map(|filter| match filter {
            Filter::Measured(measure, _) => Some(*measure),
            Filter::Extension(_) | Filter::FileSize(_) => None,
        })
    }

    /// Whether the query has filters at all.
    pub fn has_filters(&self) -> bool {
        !self.filters.is_empty()
    }

    /// Whether the file passes every filter. A measure the file's kind doesn't have, or that isn't
    /// known of it yet, doesn't pass.
    pub fn accepts(&self, entry: &Entry, facts: &FactTable) -> bool {
        self.filters.iter().all(|filter| match filter {
            Filter::Extension(extensions) => extensions.iter().any(|ext| ext == entry.lower_extension()),
            Filter::FileSize(bound) => bound.contains(entry.size as f64),
            Filter::Measured(measure, bound) => {
                facts.measure(entry.key, entry.kind, *measure).is_some_and(|value| bound.contains(value))
            }
        })
    }

    /// Whether the file could pass the filters once it's measured: it passes those on the file
    /// itself, and the others are on its kind's measures.
    pub fn might_accept(&self, entry: &Entry) -> bool {
        self.filters.iter().all(|filter| match filter {
            Filter::Extension(extensions) => extensions.iter().any(|ext| ext == entry.lower_extension()),
            Filter::FileSize(bound) => bound.contains(entry.size as f64),
            Filter::Measured(measure, _) => measure.kind() == entry.kind,
        })
    }
}

/// The filters in a token, if it is one; `dim` gives two.
fn parse_filter(token: &str) -> Option<Vec<Filter>> {
    let at = token.find(['<', '>', '=', ':'])?;
    let field = Field::named(&token[..at])?;
    let (comparison, value) = comparison(&token[at..])?;
    if value.is_empty() {
        return None;
    }
    match field {
        Field::Extension => {
            if comparison != Comparison::Is {
                return None;
            }
            let extensions: Vec<String> = value
                .split(',')
                .map(|ext| ext.trim_start_matches('.').to_owned())
                .filter(|ext| !ext.is_empty())
                .collect();
            (!extensions.is_empty()).then(|| vec![Filter::Extension(extensions)])
        }
        Field::FileSize => Some(vec![Filter::FileSize(bound(comparison, value, Unit::Bytes)?)]),
        Field::Measured(measure) => Some(vec![Filter::Measured(measure, bound(comparison, value, unit_of(measure))?)]),
        Field::Dimensions => {
            let (width, height) = value.split_once('x').unwrap_or((value, value));
            Some(vec![
                Filter::Measured(Measure::Width, bound(comparison, width, Unit::Count)?),
                Filter::Measured(Measure::Height, bound(comparison, height, Unit::Count)?),
            ])
        }
    }
}

/// The comparison at the start of `text`, and the value after it.
fn comparison(text: &str) -> Option<(Comparison, &str)> {
    let text = match text.strip_prefix(':') {
        // `length:<4s`
        Some(rest) if rest.starts_with(['<', '>', '=']) => rest,
        Some(rest) => return Some((Comparison::Is, rest)),
        None => text,
    };
    for (sign, comparison) in [
        ("<=", Comparison::AtMost),
        (">=", Comparison::AtLeast),
        ("<", Comparison::Less),
        (">", Comparison::More),
        ("=", Comparison::Is),
    ] {
        if let Some(rest) = text.strip_prefix(sign) {
            return Some((comparison, rest));
        }
    }
    None
}

fn bound(comparison: Comparison, value: &str, unit: Unit) -> Option<Bound> {
    let end = |value: f64, included: Inclusion| Some(End { value, included });
    let bound = match comparison {
        Comparison::Less => Bound { low: None, high: end(amount(value, unit)?, Inclusion::Excluded) },
        Comparison::AtMost => Bound { low: None, high: end(amount(value, unit)?, Inclusion::Included) },
        Comparison::More => Bound { low: end(amount(value, unit)?, Inclusion::Excluded), high: None },
        Comparison::AtLeast => Bound { low: end(amount(value, unit)?, Inclusion::Included), high: None },
        Comparison::Is => return range(value, unit),
    };
    Some(bound)
}

/// `a..b`, `a-b`, `a..` or `..b`, both ends included; or one value. A single value of a
/// measure with fractions (a length, a size) means the range it rounds to, as typed: `length:4s`
/// is anything from 3.5 to 4.5 seconds.
fn range(value: &str, unit: Unit) -> Option<Bound> {
    let ends = value.split_once("..").or_else(|| value.split_once('-').filter(|(low, _)| !low.is_empty()));
    let Some((low, high)) = ends else {
        let exact = amount(value, unit)?;
        let slack = match unit {
            Unit::Count => 0.0,
            Unit::Seconds | Unit::Hertz | Unit::Bytes => last_digit(value, unit),
        };
        // A count is that number exactly; a rounded value, up to the next one's start.
        let high = if slack > 0.0 { Inclusion::Excluded } else { Inclusion::Included };
        return Some(Bound {
            low: Some(End { value: exact - slack, included: Inclusion::Included }),
            high: Some(End { value: exact + slack, included: high }),
        });
    };
    let end = |text: &str| -> Option<Option<End>> {
        if text.is_empty() {
            return Some(None);
        }
        Some(Some(End { value: amount(text, unit)?, included: Inclusion::Included }))
    };
    let bound = Bound { low: end(low)?, high: end(high)? };
    (bound.low.is_some() || bound.high.is_some()).then_some(bound)
}

/// Half of what the last digit typed is worth: `4s` → 0.5 s, `1.5mb` → 0.05 MB.
fn last_digit(value: &str, unit: Unit) -> f64 {
    let number: String = value.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let decimals = number.split_once('.').map_or(0, |(_, fraction)| fraction.len());
    let suffix = &value[number.len()..];
    let one =
        format!("{}{suffix}", if decimals == 0 { "1".to_owned() } else { format!("0.{}1", "0".repeat(decimals - 1)) });
    // `1:30` is to the second.
    let step = if value.contains(':') { 1.0 } else { amount(&one, unit).unwrap_or(0.0) };
    step / 2.0
}

/// A value as typed, in the unit's base: seconds, hertz, bytes or a count.
fn amount(text: &str, unit: Unit) -> Option<f64> {
    if unit == Unit::Seconds
        && let Some((minutes, seconds)) = text.split_once(':')
    {
        return Some(number(minutes)? * 60.0 + number(seconds)?);
    }
    let split = text.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(text.len());
    let (digits, suffix) = text.split_at(split);
    let scale = match (unit, suffix) {
        (_, "") | (Unit::Count, "px") | (Unit::Seconds, "s" | "sec") | (Unit::Hertz, "hz") | (Unit::Bytes, "b") => 1.0,
        (Unit::Count | Unit::Hertz, "k") | (Unit::Hertz, "khz") => 1e3,
        (Unit::Count, "m") => 1e6,
        (Unit::Seconds, "ms") => 1e-3,
        (Unit::Seconds, "m" | "min") => 60.0,
        (Unit::Bytes, "k" | "kb") => 1024.0,
        (Unit::Bytes, "m" | "mb") => 1024.0 * 1024.0,
        (Unit::Bytes, "g" | "gb") => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some(number(digits)? * scale)
}

fn number(text: &str) -> Option<f64> {
    if text.is_empty() || !text.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    text.parse().ok().filter(|value: &f64| value.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::AssetKind;
    use crate::facts::{Facts, ModelFacts, SoundFacts};

    fn entry(rel: &str, kind: AssetKind, key: i64, size: u64) -> Entry {
        Entry { root: 0, rel: rel.to_owned(), lower: rel.to_lowercase(), kind, size, mtime: 0, dir: 0, key }
    }

    fn table() -> FactTable {
        let mut facts = FactTable::default();
        facts.insert(1, Facts { dimensions: Some([512, 256]), ..Facts::default() });
        facts.insert(2, Facts { dimensions: Some([1024, 1024]), ..Facts::default() });
        let sound = |duration| SoundFacts { duration, sample_rate: 44_100, channels: 2 };
        facts.insert(3, Facts { sound: Some(sound(3.2)), ..Facts::default() });
        facts.insert(4, Facts { sound: Some(sound(4.0)), ..Facts::default() });
        facts.insert(5, Facts { model: Some(ModelFacts { vertices: 900, triangles: 1_500 }), ..Facts::default() });
        facts
    }

    fn passes(query: &str, entry: &Entry) -> bool {
        Query::parse(query).accepts(entry, &table())
    }

    #[test]
    fn words_and_filters_are_told_apart() {
        let query = Query::parse("Hero  length<4s walk size:large");
        assert_eq!(query.words().collect::<Vec<_>>(), ["hero", "walk", "size:large"], "an unreadable value is a word");
        assert_eq!(query.measures().collect::<Vec<_>>(), [Measure::Length]);
        assert!(!Query::parse("hero").has_filters());
        assert!(Query::parse("ext:png").has_filters());
    }

    #[test]
    fn sounds_shorter_than_four_seconds() {
        let (short, four) = (entry("a.wav", AssetKind::Audio, 3, 10), entry("b.wav", AssetKind::Audio, 4, 10));
        assert!(passes("length<4s", &short));
        assert!(!passes("length<4s", &four));
        assert!(passes("len<=4", &four));
        assert!(passes("duration:<4000ms", &short));
        assert!(passes("length:4s", &four), "a single value is the range it rounds to");
        assert!(!passes("length:4s", &short));
        assert!(passes("length:0:03..0:04", &short));
        assert!(passes("rate:44.1k channels=2", &short));
        let unknown = entry("c.wav", AssetKind::Audio, 99, 10);
        assert!(!passes("length<4s", &unknown), "not measured yet");
        assert!(!passes("length<4s", &entry("a.png", AssetKind::Image, 1, 10)), "pictures have no length");
    }

    #[test]
    fn pictures_no_bigger_than_512() {
        let (small, big) = (entry("a.png", AssetKind::Image, 1, 10), entry("b.png", AssetKind::Image, 2, 10));
        assert!(passes("dim<=512x512", &small));
        assert!(!passes("dim<=512x512", &big));
        assert!(passes("dim<=512", &small));
        assert!(passes("width>=1k height:1024", &big));
        assert!(!passes("dim:512x512", &small), "exactly that size");
        assert!(passes("dim:512x256", &small));
        assert!(passes("width:500..600", &small));
        assert!(passes("width:..512", &small));
        assert!(!passes("width:600-", &small));
    }

    #[test]
    fn models_within_a_count() {
        let model = entry("rock.fbx", AssetKind::Model, 5, 10);
        assert!(passes("tris:1k..2k", &model));
        assert!(passes("polys:1000-2000", &model));
        assert!(!passes("tris>2k", &model));
        assert!(passes("verts<1k", &model));
        assert!(passes("tris:1.5k", &model));
    }

    #[test]
    fn extensions_and_file_sizes() {
        let picture = entry("ui/Icon.PNG", AssetKind::Image, 1, 300 * 1024);
        assert!(passes("ext:png", &picture));
        assert!(passes("ext:jpg,.png", &picture));
        assert!(passes("type=png", &picture));
        assert!(!passes("ext:jpg", &picture));
        assert!(passes("size<1mb", &picture));
        assert!(passes("size:200kb..400kb", &picture));
        assert!(!passes("size>1m", &picture));
        assert!(passes("size:300kb", &picture));
    }

    #[test]
    fn only_files_that_pass_the_rest_are_worth_measuring() {
        let query = Query::parse("length<4s ext:wav");
        assert!(query.might_accept(&entry("new.wav", AssetKind::Audio, 99, 1)));
        assert!(!query.might_accept(&entry("new.ogg", AssetKind::Audio, 99, 1)), "not a .wav");
        assert!(!query.might_accept(&entry("a.wav", AssetKind::Image, 99, 1)), "pictures have no length");
    }

    #[test]
    fn whatever_is_typed_reads_without_panicking() {
        for text in ["<", "length", "length<", "length:..", "dim:x", "size:-", "tris:1..2..3", "ext:,", ":::", "w<>4"] {
            let query = Query::parse(text);
            let _ = query.accepts(&entry("a.wav", AssetKind::Audio, 3, 1), &table());
        }
        assert!(Query::parse("length:..").words().count() == 1);
    }
}
