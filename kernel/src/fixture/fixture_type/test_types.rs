//! Short ways to create fixture types for tests. Everything that matters for a test can be changed afterwards.

use common::feature_catalog::FixturePart;
use common::physical_unit::PhysicalUnit;
use crate::fixture::fixture_type::{assign_subfixtures, Attribute, Channel, FixtureType, Function};

impl FixtureType {
    /// Creates a type and assigns its subfixtures.
    pub fn new_test(attributes: Vec<Attribute>, mut channels: Vec<Channel>) -> Self {
        Self {
            name: "N".into(),
            manufacturer: "M".into(),
            mode: "Mode".into(),
            attributes,
            subfixtures: assign_subfixtures(&mut channels),
            channels,
            relations: vec![],
            can_have_children: true,
        }
    }
}

impl Attribute {
    /// Creates an attribute without groups and unit.
    pub fn new_test(name: &str) -> Self {
        Self {
            name: name.into(),
            pretty_name: name.into(),
            feature_group: None,
            activation_group: None,
            unit: PhysicalUnit::None,
        }
    }
}

impl Channel {
    /// Creates a channel with 8 bits at the start address.
    ///
    /// # Arguments
    ///
    /// * `path`      - The geometries, for example `Base/Pixel 1`
    /// * `name`      - The name of the channel
    /// * `functions` - Its functions. The first one is the initial function
    pub fn new_test(path: &str, name: &str, functions: Vec<Function>) -> Self {
        Self {
            name: name.into(),
            geometry_path: path.split('/').map(String::from).collect(),
            part: FixturePart::Whole,
            dmx_break: 1,
            offsets: vec![0],
            initial_function: (!functions.is_empty()).then_some(0),
            functions,
        }
    }
}

impl Function {
    /// Creates a function that uses all values of an 8 bit channel and depends on nothing.
    pub fn new_test(name: &str, attribute: usize) -> Self {
        Self {
            name: name.into(),
            logical_channel: "L".into(),
            attribute: Some(attribute),
            dmx_range: 0..=255,
            default: 0,
            physical_from: 0.0,
            physical_to: 1.0,
            mode_condition: None,
            channel_sets: vec![],
        }
    }
}
