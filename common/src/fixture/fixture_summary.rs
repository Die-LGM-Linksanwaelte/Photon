use serde::{Deserialize, Serialize};
use crate::fixture::ChannelInUniverse;

/// Identifies a fixture type. All fixtures with the same type have the same ID, so clients only need its
/// [`FeatureCatalog`](crate::feature_catalog::FeatureCatalog) once. It is only valid until the kernel is restarted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FixtureTypeId(pub usize);

/// The basic data of a fixture
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FixtureSummary {
    pub name: String,
    /// The name that should be displayed. Different types can have the same one.
    pub fixture_type: String,
    pub type_id: FixtureTypeId,
    /// The start addresses of all DMX breaks
    pub addresses: Vec<ChannelInUniverse>,
    /// The name of the fixture it is attached to
    pub parent: Option<String>,
}
