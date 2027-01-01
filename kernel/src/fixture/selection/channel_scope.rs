use common::feature_catalog::{ChannelKey, FixturePart};
use common::fixture::FixtureError;
use crate::fixture::fixture_type::{FixtureType, Function};
use crate::fixture::programmer::ChannelValues;

/// Channels of a fixture that belong together
#[derive(Debug, PartialEq)]
pub struct ChannelScope {
    /// The name of the activation group or attribute. `None` for the whole fixture or subfixture.
    pub name: Option<String>,
    pub channels: Vec<ChannelKey>,
    /// Mode masters that are needed by these channels, but aren't part of them
    pub mode_masters: Vec<ChannelKey>,
}

impl FixtureType {
    /// Finds all channels that belong to an attribute: the ones of its activation group, and the mode masters they need.
    ///
    /// # Arguments
    ///
    /// * `part`       - The whole fixture or one of its subfixtures
    /// * `name`       - The name of an attribute or activation group, or `None` for all channels
    ///
    /// # Errors
    ///
    /// * [`UnknownAttribute`](FixtureError::UnknownAttribute) – if there is neither an attribute nor a group with this name
    pub fn channel_scope(&self, part: FixturePart, name: Option<&str>) -> Result<ChannelScope, FixtureError> {
        let Some(name) = name else {
            let channels = self.all_channels_of(part);
            return Ok(self.new_scope(None, &channels, |_| true));
        };

        let (name, attributes) = self.related_attributes(part, name)?;
        let mut channels: Vec<usize> = attributes.iter()
            .flat_map(|attribute| self.channels_of(part, *attribute))
            .collect();
        channels.sort();
        channels.dedup();

        Ok(self.new_scope(Some(name), &channels, |attribute| attributes.contains(&attribute)))
    }

    /// # Arguments
    ///
    /// * `name`      - The name of the scope
    /// * `channels`  - The indices of its channels
    /// * `is_needed` - Whether the scope needs the mode masters for an attribute of its channels
    fn new_scope(&self, name: Option<String>, channels: &[usize], is_needed: impl Fn(usize) -> bool) -> ChannelScope {
        let functions = channels.iter().flat_map(|channel| &self.channels[*channel].functions)
            .filter(|function| function.attribute.is_some_and(&is_needed));
        let mode_masters: Vec<usize> = self.mode_masters(functions).into_iter()
            .filter(|master| !channels.contains(master))
            .collect();

        ChannelScope { name, channels: self.keys_of(channels), mode_masters: self.keys_of(&mode_masters) }
    }

    /// Returns the mode masters that are needed by the functions of the values.
    pub fn required_mode_masters(&self, values: &ChannelValues) -> Vec<ChannelKey> {
        let functions = self.channels.iter().filter_map(|channel| {
            channel.chosen_value(values)?.function.map(|function| &channel.functions[function])
        });

        self.keys_of(&self.mode_masters(functions))
    }

    fn keys_of(&self, channels: &[usize]) -> Vec<ChannelKey> {
        channels.iter().map(|channel| ChannelKey::from(&self.channels[*channel])).collect()
    }

    /// Returns the name of the group and the indices of its attributes, or only the attribute if it has no group.
    fn related_attributes(
        &self, part: FixturePart, name: &str
    ) -> Result<(String, Vec<usize>), FixtureError> {
        let attribute = self.find_attribute(part, name);
        let group = match &attribute {
            Ok(attribute) => self.attributes[*attribute].activation_group.as_ref(),
            Err(_) => (0..self.attributes.len())
                .filter(|attribute| !self.channels_of(part, *attribute).is_empty())
                .filter_map(|attribute| self.attributes[attribute].activation_group.as_ref())
                .find(|group| group.to_lowercase() == name.to_lowercase()),
        };

        match group {
            Some(group) => {
                let attributes = (0..self.attributes.len())
                    .filter(|attribute| self.attributes[*attribute].activation_group.as_ref() == Some(group))
                    .collect();
                Ok((group.clone(), attributes))
            }
            None => attribute.map(|attribute| (self.attributes[attribute].name.clone(), vec![attribute])),
        }
    }

    /// Returns the mode masters of the functions, and the masters of these masters.
    fn mode_masters<'a>(&'a self, functions: impl Iterator<Item = &'a Function>) -> Vec<usize> {
        let master_of = |function: &Function| {
            function.mode_condition.as_ref().map(|condition| (condition.channel, condition.function))
        };
        let mut remaining: Vec<(usize, Option<usize>)> = functions.filter_map(master_of).collect();
        let mut visited = Vec::new();
        let mut channels = Vec::new();

        while let Some(master) = remaining.pop() {
            if visited.contains(&master) {
                continue;
            }
            visited.push(master);

            let (channel, function) = master;
            if !channels.contains(&channel) {
                channels.push(channel);
            }
            remaining.extend(function.and_then(|function| master_of(&self.channels[channel].functions[function])));
        }
        channels
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::fixture_type::{Attribute, Channel, ModeCondition};
    use common::physical_unit::PhysicalUnit;

    fn attribute(name: &str, group: Option<&str>) -> Attribute {
        Attribute {
            name: name.into(),
            pretty_name: name.into(),
            feature_group: None,
            activation_group: group.map(String::from),
            unit: PhysicalUnit::None,
        }
    }

    /// A channel with a function for one attribute, which can depend on a function of another channel
    fn channel(name: &str, attribute: usize, master: Option<usize>) -> Channel {
        let function = Function {
            name: name.into(),
            logical_channel: "L".into(),
            attribute: Some(attribute),
            dmx_range: 0..=255,
            default: 0,
            physical_from: 0.0,
            physical_to: 1.0,
            mode_condition: master.map(|channel| ModeCondition { channel, function: Some(0), dmx_range: 0..=9 }),
            channel_sets: vec![],
        };

        Channel {
            name: name.into(),
            geometry_path: vec!["Base".into()],
            part: FixturePart::Whole,
            dmx_break: 1,
            offsets: vec![0],
            functions: vec![function],
            initial_function: Some(0),
        }
    }

    /// Returns the name of the scope and its channels
    fn scope(name: Option<&str>) -> Result<(String, Vec<String>), FixtureError> {
        let head = FixtureType {
            name: "N".into(),
            manufacturer: "M".into(),
            mode: "Mode".into(),
            attributes: vec![
                attribute("Pan", Some("PanTilt")), attribute("Tilt", Some("PanTilt")), attribute("Gobo1Pos", None),
                attribute("Control1", None), attribute("Control2", None),
            ],
            channels: vec![
                channel("Pan", 0, None), channel("Tilt", 1, None), channel("GoboPos", 2, Some(3)),
                channel("Mode", 3, Some(4)), channel("MainMode", 4, None),
            ],
            relations: vec![],
            can_have_children: true,
            subfixtures: vec![],
        };
        let scope = head.channel_scope(FixturePart::Whole, name)?;

        Ok((scope.name.unwrap_or_default(), scope.channels.into_iter().chain(scope.mode_masters).map(|channel| channel.name).collect()))
    }

    #[test]
    fn attributes_include_their_activation_group() {
        let expected = ("PanTilt".to_string(), vec!["Pan".to_string(), "Tilt".to_string()]);

        assert_eq!(scope(Some("pan")).unwrap(), expected);
        assert_eq!(scope(Some("pantilt")).unwrap(), expected);
    }

    #[test]
    fn attributes_include_their_mode_masters() {
        let (name, channels) = scope(Some("Gobo1Pos")).unwrap();
        assert_eq!((name.as_str(), channels), ("Gobo1Pos", vec!["GoboPos".into(), "Mode".into(), "MainMode".into()]));
    }

    #[test]
    fn the_whole_fixture_can_be_used() {
        assert_eq!(scope(None).unwrap().1.len(), 5);
        assert!(matches!(scope(Some("Zoom")), Err(FixtureError::UnknownAttribute { .. })));
    }
}
