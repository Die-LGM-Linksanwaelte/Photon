//! The model of a device in one of its DMX modes.
//!
//! - [`custom_type`]: Creates types that are defined by a command.
//! - [`feature_catalog`]: What clients need to know about a type.
//! - [`known_types`]: Stores each type only once and gives it an ID.
//! - [`subfixtures`]: Finds the parts of a type that can be used on their own, for example pixels.
mod custom_type;
mod feature_catalog;
mod known_types;
mod subfixtures;
#[cfg(test)]
mod test_types;

pub use known_types::KnownTypes;
pub use subfixtures::assign_subfixtures;

use std::fmt;
use std::fmt::{Display, Formatter};
use std::ops::RangeInclusive;
use common::feature_catalog::{ChannelKey, FixturePart, FunctionKey, Subfixture};
use common::helpers::without_duplicates;
use common::physical_unit::PhysicalUnit;

/// Everything the kernel needs to know about a device in one of its DMX modes. It doesn't depend on where the type
/// comes from, and never changes after its creation.
///
/// Because of that, references inside a type are indices into its lists. Everything outside of it has to use names,
/// which stay the same if the user switches to another mode.
#[derive(Debug, Clone, PartialEq)]
pub struct FixtureType {
    pub name: String,
    pub manufacturer: String,
    /// Empty if the type was defined by a command, because it has no modes then.
    pub mode: String,
    /// All attributes that are used by at least one function.
    pub attributes: Vec<Attribute>,
    /// All channels the device really has, so every pixel has its own ones.
    pub channels: Vec<Channel>,
    pub relations: Vec<Relation>,
    /// Whether other fixtures can be attached to the device.
    pub can_have_children: bool,
    /// See [`assign_subfixtures`]. Empty if no attribute exists multiple times.
    pub subfixtures: Vec<Subfixture>,
}

/// Something the user can control, for example `Pan` or `Gobo1`.
#[derive(Debug, Clone, PartialEq)]
pub struct Attribute {
    pub name: String,
    /// The name that is shown to the user.
    pub pretty_name: String,
    /// Used to group the attributes, for example `Position`. `None` if the device doesn't define it.
    pub feature_group: Option<String>,
    /// Attributes with the same group belong together, for example `Pan` and `Tilt`. If one of them is set, the current
    /// values of the others should be saved too.
    pub activation_group: Option<String>,
    pub unit: PhysicalUnit,
}

/// A single DMX channel with up to 4 bytes, or a virtual channel, which only has an effect on other channels.
#[derive(Debug, Clone, PartialEq)]
pub struct Channel {
    /// Only unique together with the geometry path.
    pub name: String,
    /// The names of all geometries from the whole device to the part that is controlled by this channel, including the
    /// references between them, for example `Base`, `Pixel 7`, `Led`.
    pub geometry_path: Vec<String>,
    /// The innermost part of the fixture that contains the channel.
    pub part: FixturePart,
    /// Devices with multiple DMX breaks have a start address for each of them. Not relevant for virtual channels.
    pub dmx_break: u32,
    /// Distances to the start address from coarse to fine, so 0 is the start address itself. Empty for virtual
    /// channels.
    pub offsets: Vec<u32>,
    pub functions: Vec<Function>,
    /// The function that is active as long as nothing is set. `None` if there are no functions.
    pub initial_function: Option<usize>,
}

/// What a channel does in a part of its DMX range, for example selecting or rotating a gobo.
#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    /// Only unique together with the logical channel.
    pub name: String,
    pub logical_channel: String,
    /// Index of the controlled attribute. `None` if the function does nothing, so the user can't choose it.
    pub attribute: Option<usize>,
    /// In the resolution of the channel, like all DMX values of the function.
    pub dmx_range: RangeInclusive<u32>,
    pub default: u32,
    /// The physical value at the start of the DMX range.
    pub physical_from: f64,
    /// The physical value at the end of the DMX range. It can be smaller than `physical_from`.
    pub physical_to: f64,
    /// The function is only active while this is fulfilled. `None` if it doesn't depend on another channel.
    pub mode_condition: Option<ModeCondition>,
    pub channel_sets: Vec<ChannelSet>,
}

/// Requires that another channel, the mode master, has a certain value.
#[derive(Debug, Clone, PartialEq)]
pub struct ModeCondition {
    /// Index of the mode master.
    pub channel: usize,
    /// Index of the function of the mode master that has to be active too. `None` if only its value matters.
    pub function: Option<usize>,
    /// In the resolution of the mode master.
    pub dmx_range: RangeInclusive<u32>,
}

/// A named part of a function, for example `Gobo 3`.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelSet {
    pub name: String,
    pub dmx_range: RangeInclusive<u32>,
    pub physical_from: f64,
    pub physical_to: f64,
}

/// A channel that has an effect on a function of another channel, for example a dimmer on the red color.
#[derive(Debug, Clone, PartialEq)]
pub struct Relation {
    /// Index of the channel that has the effect.
    pub master: usize,
    /// Index of the affected channel.
    pub follower: usize,
    /// Index of the affected function of the follower. The relation only has an effect while it is active.
    pub follower_function: usize,
    pub kind: RelationKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelationKind {
    Multiply,
    /// Has no effect, like in grandMA3. The GDTF standard doesn't explain it.
    Override,
}

/// The name for the user, for example `Robin Spot (Mode 1)`
impl Display for FixtureType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if self.mode.is_empty() { f.write_str(&self.name) } else { write!(f, "{} ({})", self.name, self.mode) }
    }
}

impl FixtureType {
    /// The type of fixtures that only contain other fixtures, for example a truss.
    pub fn new_grouping() -> Self {
        Self {
            name: "Grouping".to_string(),
            manufacturer: String::new(),
            mode: String::new(),
            attributes: Vec::new(),
            channels: Vec::new(),
            relations: Vec::new(),
            can_have_children: true,
            subfixtures: Vec::new(),
        }
    }

    /// Returns the index of a channel.
    pub fn find_channel(&self, key: &ChannelKey) -> Option<usize> {
        self.channels.iter()
            .position(|channel| channel.name == key.name && channel.geometry_path == key.geometry_path)
    }

    /// Returns the indices of all attributes in an activation group.
    pub fn attributes_in_group(&self, group: &str) -> Vec<usize> {
        (0..self.attributes.len()).filter(|attribute| self.attributes[*attribute].is_in_group(group)).collect()
    }

    /// Returns the name of the attribute that is controlled by a function.
    pub fn attribute_name(&self, channel: &ChannelKey, function: &FunctionKey) -> Option<&str> {
        let channel = &self.channels[self.find_channel(channel)?];
        let function = channel.find_function(&function.logical_channel, &function.name)?;

        channel.functions[function].attribute.map(|attribute| self.attributes[attribute].name.as_str())
    }
}

impl Attribute {
    /// Whether the attribute belongs to the activation group with this name.
    pub fn is_in_group(&self, group: &str) -> bool {
        self.activation_group.as_deref() == Some(group)
    }
}

impl Channel {
    /// Resolution of the channel. Virtual channels always use 4 bytes, like in the GDTF standard.
    pub fn byte_count(&self) -> usize {
        if self.is_virtual() { 4 } else { self.offsets.len() }
    }

    /// The indices of all attributes of the channel, each of them only once.
    pub fn attributes(&self) -> Vec<usize> {
        without_duplicates(self.functions.iter().filter_map(|function| function.attribute))
    }

    pub fn is_virtual(&self) -> bool {
        self.offsets.is_empty()
    }

    /// Returns the index of a function.
    ///
    /// # Arguments
    ///
    /// * `logical_channel` - The name of the logical channel that contains the function
    /// * `name`            - The name of the function
    pub fn find_function(&self, logical_channel: &str, name: &str) -> Option<usize> {
        self.functions.iter()
            .position(|function| function.logical_channel == logical_channel && function.name == name)
    }
}
