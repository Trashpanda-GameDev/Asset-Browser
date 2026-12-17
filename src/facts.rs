//! What's been measured of each file: a picture's size, a sound's length and format, a model's
//! vertices and triangles. They're known once the file's preview has been made (or read back from
//! the cache), and kept here by cache key, for the whole library, so the browsed assets can be
//! sorted and filtered by them.

use std::collections::HashMap;

use crate::asset::AssetKind;

/// A sound's length and format.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundFacts {
    /// In seconds.
    pub duration: f32,
    pub sample_rate: u32,
    pub channels: u16,
}

/// What's in a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelFacts {
    pub vertices: u64,
    pub triangles: u64,
}

/// What's known of one file. A preview gives only its own kind's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Facts {
    /// The picture's own size, in pixels.
    pub dimensions: Option<[u32; 2]>,
    pub sound: Option<SoundFacts>,
    pub model: Option<ModelFacts>,
}

/// Something measured of a file, to order or filter by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    Width,
    Height,
    /// Width times height.
    Area,
    /// A sound's length, in seconds.
    Length,
    SampleRate,
    Channels,
    Vertices,
    Triangles,
}

impl Measure {
    /// The kind of asset it's measured of: the others don't have it.
    pub fn kind(self) -> AssetKind {
        match self {
            Self::Width | Self::Height | Self::Area => AssetKind::Image,
            Self::Length | Self::SampleRate | Self::Channels => AssetKind::Audio,
            Self::Vertices | Self::Triangles => AssetKind::Model,
        }
    }

    /// Its value in `facts`, for a file of `kind`; `None` when that kind doesn't have it or it
    /// isn't known.
    pub fn of(self, kind: AssetKind, facts: &Facts) -> Option<f64> {
        if kind != self.kind() {
            return None;
        }
        let size = |pick: fn([u32; 2]) -> f64| facts.dimensions.map(pick);
        let sound = |pick: fn(&SoundFacts) -> f64| facts.sound.as_ref().map(pick);
        let model = |pick: fn(&ModelFacts) -> f64| facts.model.as_ref().map(pick);
        match self {
            Self::Width => size(|[w, _]| f64::from(w)),
            Self::Height => size(|[_, h]| f64::from(h)),
            Self::Area => size(|[w, h]| f64::from(w) * f64::from(h)),
            Self::Length => sound(|sound| f64::from(sound.duration)),
            Self::SampleRate => sound(|sound| f64::from(sound.sample_rate)),
            Self::Channels => sound(|sound| f64::from(sound.channels)),
            Self::Vertices => model(|model| model.vertices as f64),
            Self::Triangles => model(|model| model.triangles as f64),
        }
    }
}

/// The facts of every file measured so far, by cache key.
#[derive(Default)]
pub struct FactTable {
    by_key: HashMap<i64, Facts>,
}

impl FactTable {
    pub fn get(&self, key: i64) -> Option<&Facts> {
        self.by_key.get(&key)
    }

    /// Adds what a preview found out about the file `key`.
    pub fn insert(&mut self, key: i64, facts: Facts) {
        let known = self.by_key.entry(key).or_default();
        known.dimensions = facts.dimensions.or(known.dimensions);
        known.sound = facts.sound.or(known.sound);
        known.model = facts.model.or(known.model);
    }

    /// `measure` of the file `key`, a `kind` of asset, if it's known.
    pub fn measure(&self, key: i64, kind: AssetKind, measure: Measure) -> Option<f64> {
        self.get(key).and_then(|facts| measure.of(kind, facts))
    }

    /// Forgets the facts of one kind of preview, when that part of the cache is cleared.
    pub fn forget(&mut self, kind: AssetKind) {
        for facts in self.by_key.values_mut() {
            match kind {
                AssetKind::Image => facts.dimensions = None,
                AssetKind::Audio => facts.sound = None,
                AssetKind::Model => facts.model = None,
            }
        }
    }

    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_measure_belongs_to_one_kind() {
        let facts = Facts {
            dimensions: Some([64, 32]),
            sound: Some(SoundFacts { duration: 1.5, sample_rate: 44_100, channels: 2 }),
            model: Some(ModelFacts { vertices: 30, triangles: 12 }),
        };
        assert_eq!(Measure::Area.of(AssetKind::Image, &facts), Some(2048.0));
        assert_eq!(Measure::Height.of(AssetKind::Image, &facts), Some(32.0));
        assert_eq!(Measure::Length.of(AssetKind::Audio, &facts), Some(1.5));
        assert_eq!(Measure::Triangles.of(AssetKind::Model, &facts), Some(12.0));
        // A .blend's saved preview has a size, but a model isn't measured as a picture.
        assert_eq!(Measure::Width.of(AssetKind::Model, &facts), None);
        assert_eq!(Measure::Length.of(AssetKind::Image, &facts), None);
        assert_eq!(Measure::Vertices.of(AssetKind::Model, &Facts::default()), None, "not known yet");
    }

    #[test]
    fn facts_add_up_and_can_be_forgotten_by_kind() {
        let mut table = FactTable::default();
        table.insert(1, Facts { dimensions: Some([8, 8]), ..Facts::default() });
        table.insert(1, Facts { model: Some(ModelFacts { vertices: 3, triangles: 1 }), ..Facts::default() });
        assert_eq!(table.measure(1, AssetKind::Image, Measure::Width), Some(8.0));
        assert_eq!(table.measure(1, AssetKind::Model, Measure::Triangles), Some(1.0));
        table.forget(AssetKind::Image);
        assert_eq!(table.measure(1, AssetKind::Image, Measure::Width), None);
        assert_eq!(table.measure(1, AssetKind::Model, Measure::Triangles), Some(1.0));
        assert_eq!(table.len(), 1);
    }
}
