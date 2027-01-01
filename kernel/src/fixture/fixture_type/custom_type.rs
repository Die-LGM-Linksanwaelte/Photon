use std::collections::HashSet;
use common::feature_catalog::FixturePart;
use common::fixture::{ChannelDefinition, FixtureError, MAX_FINE_DEGREES};
use common::physical_unit::PhysicalUnit;
use crate::fixture::fixture_type::{Attribute, Channel, FixtureType, Function};

/// The name of the only geometry of types that are defined by commands
const GEOMETRY: &str = "Base";

impl TryFrom<&common::fixture::FixtureType> for FixtureType {
    type Error = FixtureError;

    fn try_from(definition: &common::fixture::FixtureType) -> Result<Self, Self::Error> {
        check_channels(&definition.channels)?;

        Ok(Self {
            name: definition.name.clone(),
            manufacturer: String::new(),
            mode: String::new(),
            attributes: definition.channels.iter().map(Attribute::from).collect(),
            // Every channel has its own attribute, so both have the same index
            channels: definition.channels.iter().enumerate().map(|(index, channel)| new_channel(channel, index)).collect(),
            relations: Vec::new(),
            can_have_children: true,
            subfixtures: Vec::new(),
        })
    }
}

impl From<&ChannelDefinition> for Attribute {
    fn from(definition: &ChannelDefinition) -> Self {
        Self {
            name: definition.attribute.clone(),
            pretty_name: definition.attribute.clone(),
            feature_group: None,
            activation_group: None,
            unit: PhysicalUnit::None,
        }
    }
}

/// A channel with a single function, which uses the whole DMX range.
fn new_channel(definition: &ChannelDefinition, attribute: usize) -> Channel {
    let mut channel = Channel {
        name: definition.attribute.clone(),
        geometry_path: vec![GEOMETRY.to_string()],
        part: FixturePart::Whole,
        dmx_break: 1,
        offsets: definition.offsets.iter().map(|offset| u32::from(*offset)).collect(),
        functions: Vec::new(),
        initial_function: Some(0),
    };

    channel.functions.push(Function {
        name: definition.attribute.clone(),
        logical_channel: definition.attribute.clone(),
        attribute: Some(attribute),
        dmx_range: 0..=u32::MAX >> (32 - 8 * channel.byte_count()),
        default: 0,
        physical_from: 0.0,
        physical_to: 0.0,
        mode_condition: None,
        channel_sets: Vec::new(),
    });

    channel
}

fn check_channels(channels: &[ChannelDefinition]) -> Result<(), FixtureError> {
    let mut attributes = HashSet::new();
    let mut offsets = HashSet::new();

    for channel in channels {
        let attribute = &channel.attribute;

        if !(1..=MAX_FINE_DEGREES).contains(&channel.offsets.len()) {
            return invalid(format!("\"{attribute}\" needs 1 to {MAX_FINE_DEGREES} channels"));
        }
        if !attributes.insert(attribute.to_lowercase()) {
            return invalid(format!("\"{attribute}\" is defined multiple times"));
        }
        if let Some(offset) = channel.offsets.iter().find(|offset| !offsets.insert(**offset)) {
            return invalid(format!("\"{attribute}\" uses channel {offset}, which is already used"));
        }
    }

    Ok(())
}

fn invalid(reason: String) -> Result<(), FixtureError> {
    Err(FixtureError::InvalidChannelDefinition(reason))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn translate(channels: &[(&str, &[u16])]) -> Result<FixtureType, FixtureError> {
        FixtureType::try_from(&common::fixture::FixtureType {
            name: "Head".into(),
            channels: channels.iter()
                .map(|(attribute, offsets)| ChannelDefinition { attribute: attribute.to_string(), offsets: offsets.to_vec() })
                .collect(),
        })
    }

    #[test]
    fn channels_use_their_whole_range() {
        let head = translate(&[("Pan", &[0, 1]), ("Dimmer", &[2]), ("Fine", &[3, 4, 5, 6])]).unwrap();
        let ranges: Vec<_> = head.channels.iter().map(|channel| channel.functions[0].dmx_range.clone()).collect();

        assert_eq!(ranges, [0..=0xFFFF, 0..=0xFF, 0..=u32::MAX]);
        assert_eq!(head.channels[0].offsets, [0, 1]);
        assert_eq!(head.attributes[head.channels[1].functions[0].attribute.unwrap()].name, "Dimmer");
    }

    #[test]
    fn invalid_definitions_are_rejected() {
        for (channels, reason) in [
            (vec![("Pan", &[0u16][..]), ("pan", &[1])], "multiple times"),
            (vec![("Pan", &[0]), ("Tilt", &[0])], "already used"),
            (vec![("Pan", &[])], "needs 1 to 4"),
            (vec![("Pan", &[0, 1, 2, 3, 4])], "needs 1 to 4"),
        ] {
            let error = translate(&channels).unwrap_err().to_string();
            assert!(error.contains(reason), "{error}");
        }
    }
}
