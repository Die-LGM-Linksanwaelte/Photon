//! # Feature Catalog Module
//!
//! Describes for clients what a fixture type can do, without any DMX. It is grouped like the programmer of a lighting
//! console: feature groups like `Position` contain attributes like `Pan`, which contain functions.

use serde::{Deserialize, Serialize};
use crate::physical_unit::PhysicalUnit;

/// Everything the user can control on a fixture type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureCatalog {
    pub name: String,
    pub manufacturer: String,
    pub mode: String,
    /// Parts of the fixture that can be used on their own. Parents come before their children.
    pub subfixtures: Vec<Subfixture>,
    /// In the order in which they should be displayed.
    pub feature_groups: Vec<FeatureGroup>,
}

/// A part of a fixture that has the same attributes as another part, for example a pixel or one of multiple heads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Subfixture {
    /// Includes the names of its parents, for example `Head 1.Pixel 7`. Unique inside of the fixture type.
    pub name: String,
    /// All geometries from the whole device to the topmost one of this part.
    pub geometry_path: Vec<String>,
    /// What contains this subfixture: another one, or directly the whole fixture.
    pub parent: FixturePart,
}

/// Refers to a whole fixture or one of its subfixtures.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum FixturePart {
    #[default]
    Whole,
    /// Index in the subfixtures of the fixture type.
    Subfixture(usize),
}

/// A group of related attributes, for example `Position`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureGroup {
    pub name: String,
    pub attributes: Vec<CatalogAttribute>,
}

/// An attribute of a single channel. If multiple channels have the same attribute, for example the red color of every
/// pixel, each of them has its own entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogAttribute {
    pub name: String,
    /// The name that should be displayed.
    pub pretty_name: String,
    pub unit: PhysicalUnit,
    pub channel: ChannelKey,
    /// The innermost part of the fixture that contains the channel.
    pub part: FixturePart,
    pub functions: Vec<CatalogFunction>,
}

/// One of the things a channel can do with the attribute, for example `Gobo 1 Shake`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogFunction {
    pub key: FunctionKey,
    /// `None` if the device doesn't define a useful range. The value should be displayed in percent then.
    pub physical_range: Option<PhysicalRange>,
    /// Named parts of the function, for example all gobos.
    pub channel_sets: Vec<CatalogChannelSet>,
}

/// A named part of a function, for example `Gobo 3`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogChannelSet {
    pub name: String,
    /// `None` if the whole set has the same physical value.
    pub physical_range: Option<PhysicalRange>,
}

/// The physical values at both ends of a function or channel set. `to` can be smaller than `from`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PhysicalRange {
    pub from: f64,
    pub to: f64,
}

impl PhysicalRange {
    /// Returns `None` if both values are the same, because no value can be chosen then.
    pub fn new(from: f64, to: f64) -> Option<Self> {
        (from != to).then_some(Self { from, to })
    }
}

/// Identifies a channel of a fixture type. It only consists of names, so it often stays the same in another DMX mode.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChannelKey {
    /// All geometries from the whole device to the controlled part, for example `Base`, `Pixel 7`, `Led`.
    pub geometry_path: Vec<String>,
    /// The name of the channel, for example `Led_ColorAdd_R`.
    pub name: String,
}

/// Identifies a function inside of a channel.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FunctionKey {
    pub logical_channel: String,
    pub name: String,
}
