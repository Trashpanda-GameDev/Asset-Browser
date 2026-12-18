//! The orders the browsed assets can be put in.

use std::cmp::Ordering;

use super::Library;
use crate::asset::AssetKind;
use crate::facts::{FactTable, Measure};

/// An order for the assets: what they're sorted by, and which way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Order {
    pub by: SortBy,
    pub descending: bool,
}

impl Order {
    /// Sorted by `by`, the way that starts out (`SortBy::starts_descending`).
    pub fn starting(by: SortBy) -> Self {
        Self { by, descending: by.starts_descending() }
    }
}

/// The order of the browsed assets. `Folder` is the library's own order: by path, so each
/// folder's files stay together. `Added` is the order assets went into a collection or category
/// (see `groups`); in a folder it's the same as `Folder`. The orders by what's measured of a file
/// (`Dimensions`, `Length`, `Format`, `Triangles`) put the files it isn't known of yet, or that
/// aren't that kind, last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortBy {
    Added,
    Folder,
    Name,
    Type,
    Size,
    Modified,
    /// A picture's pixels (width times height), then its width.
    Dimensions,
    /// A sound's length.
    Length,
    /// A sound's sample rate, then its channels.
    Format,
    /// A model's triangles, then its vertices.
    Triangles,
}

impl SortBy {
    /// The orders a folder offers, whatever is browsed.
    pub const ALL: [SortBy; 5] = [Self::Folder, Self::Name, Self::Type, Self::Size, Self::Modified];
    /// The orders a collection or category offers, whatever is browsed.
    pub const IN_GROUPS: [SortBy; 6] = [Self::Added, Self::Folder, Self::Name, Self::Type, Self::Size, Self::Modified];
    /// Every order, as saved.
    const EVERY: [SortBy; 10] = [
        Self::Added,
        Self::Folder,
        Self::Name,
        Self::Type,
        Self::Size,
        Self::Modified,
        Self::Dimensions,
        Self::Length,
        Self::Format,
        Self::Triangles,
    ];

    /// The orders by what's measured of one kind of asset, offered when only that kind is browsed.
    pub fn measured(kind: AssetKind) -> &'static [SortBy] {
        match kind {
            AssetKind::Image => &[Self::Dimensions],
            AssetKind::Audio => &[Self::Length, Self::Format],
            AssetKind::Model => &[Self::Triangles],
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Added => "Added",
            Self::Folder => "Folder",
            Self::Name => "Name",
            Self::Type => "Type",
            Self::Size => "Size",
            Self::Modified => "Modified",
            Self::Dimensions => "Dimensions",
            Self::Length => "Length",
            Self::Format => "Format",
            Self::Triangles => "Triangles",
        }
    }

    /// Its name in the settings: saved, so it never changes.
    pub fn key(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Folder => "folder",
            Self::Name => "name",
            Self::Type => "type",
            Self::Size => "size",
            Self::Modified => "modified",
            Self::Dimensions => "dimensions",
            Self::Length => "length",
            Self::Format => "format",
            Self::Triangles => "triangles",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::EVERY.into_iter().find(|sort| sort.key() == key)
    }

    /// Biggest, newest and most recently added first is what people look for; sounds, shortest
    /// first.
    pub fn starts_descending(self) -> bool {
        matches!(self, Self::Size | Self::Modified | Self::Added | Self::Dimensions | Self::Triangles)
    }

    /// What's measured of a file to order by, and what breaks ties; `None` for the orders that
    /// need nothing but the file itself.
    pub fn measures(self) -> Option<(Measure, Measure)> {
        match self {
            Self::Dimensions => Some((Measure::Area, Measure::Width)),
            Self::Length => Some((Measure::Length, Measure::Length)),
            Self::Format => Some((Measure::SampleRate, Measure::Channels)),
            Self::Triangles => Some((Measure::Triangles, Measure::Vertices)),
            Self::Added | Self::Folder | Self::Name | Self::Type | Self::Size | Self::Modified => None,
        }
    }
}

impl Library {
    /// Puts `view` (indices into `entries`, in library order) in the given order, with what's
    /// measured of the files in `facts`. Ties keep the library order, whichever the direction.
    pub fn sort(&self, view: &mut [u32], by: SortBy, descending: bool, facts: &FactTable) {
        if let Some(measures) = by.measures() {
            self.sort_measured(view, measures, descending, facts);
            return;
        }
        let entry = |index: &u32| &self.entries[*index as usize];
        view.sort_unstable_by(|a, b| {
            let (x, y) = (entry(a), entry(b));
            let order = match by {
                SortBy::Name => x.lower_name().cmp(y.lower_name()),
                SortBy::Type => {
                    x.lower_extension().cmp(y.lower_extension()).then_with(|| x.lower_name().cmp(y.lower_name()))
                }
                SortBy::Size => x.size.cmp(&y.size),
                SortBy::Modified => x.mtime.cmp(&y.mtime),
                _ => Ordering::Equal,
            };
            let order = if descending { order.reverse() } else { order };
            // Library order breaks ties (and is the whole order for `Folder`).
            let whole = matches!(by, SortBy::Folder | SortBy::Added);
            order.then(if whole && descending { b.cmp(a) } else { a.cmp(b) })
        });
    }

    /// By two measures, looked up once per file rather than at every comparison. Files without the
    /// first go last either way.
    fn sort_measured(&self, view: &mut [u32], (first, then): (Measure, Measure), descending: bool, facts: &FactTable) {
        let mut keyed: Vec<(Option<(f64, f64)>, u32)> = view
            .iter()
            .map(|&index| {
                let entry = &self.entries[index as usize];
                let value = |measure| facts.measure(entry.key, entry.kind, measure);
                (value(first).map(|value_first| (value_first, value(then).unwrap_or(0.0))), index)
            })
            .collect();
        keyed.sort_unstable_by(|(x, a), (y, b)| {
            let order = match (x, y) {
                (Some(x), Some(y)) => {
                    let order = x.0.total_cmp(&y.0).then(x.1.total_cmp(&y.1));
                    if descending { order.reverse() } else { order }
                }
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            };
            order.then(a.cmp(b))
        });
        for (slot, (_, index)) in view.iter_mut().zip(keyed) {
            *slot = index;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_are_saved_under_names_that_never_change() {
        let keys: Vec<&str> = SortBy::EVERY.iter().map(|sort| sort.key()).collect();
        assert_eq!(
            keys,
            ["added", "folder", "name", "type", "size", "modified", "dimensions", "length", "format", "triangles"]
        );
        for sort in SortBy::EVERY {
            assert_eq!(SortBy::from_key(sort.key()), Some(sort));
        }
    }
}
