use std::collections::HashMap;
use std::ops::RangeInclusive;
use common::attribute_value::{AttributeValue, FunctionValue};
use common::feature_catalog::ChannelKey;
use crate::fixture::fixture_type::{Channel, FixtureType, Function};

/// The value of a channel together with the function it belongs to
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedValue {
    pub value: u32,
    /// Index of the function. `None` if the channel has no functions.
    pub function: Option<usize>,
}

/// All values of a channel
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedChannel {
    /// The default that is valid in the current mode
    pub default: ResolvedValue,
    /// The value that was chosen by the user, if it is usable
    pub chosen: Option<ResolvedValue>,
}

impl ResolvedChannel {
    /// The value the channel has at the moment
    pub fn current(&self) -> ResolvedValue {
        self.chosen.unwrap_or(self.default)
    }
}

impl FixtureType {
    #[allow(dead_code)] //TODO Remove as soon as clients can see the current values
    /// Calculates the DMX values of all channels, in the same order and in the resolution of each channel. Relations are
    /// not included.
    ///
    /// Channels without a usable value have the default that is valid in the current mode. A value isn't usable if its
    /// function or channel set doesn't exist, for example because the DMX mode was switched.
    ///
    /// # Arguments
    ///
    /// * `chosen_values` - The values that were chosen by the user
    pub fn dmx_values(&self, chosen_values: &HashMap<ChannelKey, FunctionValue>) -> Vec<u32> {
        self.resolve_values(chosen_values).iter().map(|channel| channel.current().value).collect()
    }

    /// Like [`FixtureType::dmx_values`], but with the functions, and with the defaults of channels with a chosen value.
    pub fn resolve_values(&self, chosen_values: &HashMap<ChannelKey, FunctionValue>) -> Vec<ResolvedChannel> {
        let mut resolver = ValueResolver::new(self, chosen_values);

        (0..self.channels.len()).map(|channel| resolver.resolve(channel)).collect()
    }

    #[allow(dead_code)] //TODO Remove as soon as clients can see the current values
    /// Returns the index of the function that is active on a channel. `None` if the channel is in a gap between functions.
    ///
    /// # Arguments
    ///
    /// * `channel` - The index of the channel
    /// * `values`  - The DMX values of all channels, see [`FixtureType::dmx_values`]
    pub fn active_function(&self, channel: usize, values: &[u32]) -> Option<usize> {
        (0..self.channels[channel].functions.len()).find(|function| self.is_active(channel, *function, values))
    }

    fn is_active(&self, channel: usize, function: usize, values: &[u32]) -> bool {
        let function = &self.channels[channel].functions[function];

        function.dmx_range.contains(&values[channel]) && function.mode_condition.as_ref().is_none_or(|condition| {
            condition.dmx_range.contains(&values[condition.channel])
                && condition.function.is_none_or(|master| self.is_active(condition.channel, master, values))
        })
    }
}

/// Calculates the values in the necessary order, because the default of a channel can depend on its mode master.
pub struct ValueResolver<'a> {
    fixture_type: &'a FixtureType,
    chosen_values: &'a HashMap<ChannelKey, FunctionValue>,
    /// `None` if the channel isn't calculated yet
    channels: Vec<Option<ResolvedChannel>>,
}

impl<'a> ValueResolver<'a> {
    pub fn new(fixture_type: &'a FixtureType, chosen_values: &'a HashMap<ChannelKey, FunctionValue>) -> Self {
        Self { fixture_type, chosen_values, channels: vec![None; fixture_type.channels.len()] }
    }

    /// # Arguments
    ///
    /// * `index` - The index of the channel
    pub fn resolve(&mut self, index: usize) -> ResolvedChannel {
        if let Some(resolved) = self.channels[index] {
            return resolved;
        }

        let channel = &self.fixture_type.channels[index];
        // Stops the recursion if channels depend on each other
        let chosen = channel.chosen_value(self.chosen_values);
        self.channels[index] = Some(ResolvedChannel { default: channel.initial_value(), chosen });

        let resolved = ResolvedChannel { default: self.default_value(channel), chosen };
        self.channels[index] = Some(resolved);
        resolved
    }

    /// The function of the value that was chosen by the user
    pub fn chosen_function(&self, channel: &Channel) -> Option<usize> {
        let function = &self.chosen_values.get(&ChannelKey::from(channel))?.function;
        channel.find_function(&function.logical_channel, &function.name)
    }

    /// The default of the initial function, or of the first other one if that isn't available in the current mode.
    fn default_value(&mut self, channel: &Channel) -> ResolvedValue {
        channel.initial_function.into_iter()
            .chain(0..channel.functions.len())
            .find(|function| self.is_available(&channel.functions[*function]))
            .map_or(channel.initial_value(), |function| channel.default_of(function))
    }

    /// Whether the mode masters allow the function, regardless of the value of its own channel
    pub fn is_available(&mut self, function: &Function) -> bool {
        let Some(condition) = &function.mode_condition else { return true };

        let master = &self.fixture_type.channels[condition.channel];
        condition.dmx_range.contains(&self.resolve(condition.channel).current().value)
            && condition.function.is_none_or(|function| self.is_available(&master.functions[function]))
    }
}

impl Channel {
    /// The value that was chosen by the user. `None` if there is none, or if it isn't usable.
    pub fn chosen_value(&self, chosen_values: &HashMap<ChannelKey, FunctionValue>) -> Option<ResolvedValue> {
        // Most fixtures have no values, and creating the key is much slower than this check
        if chosen_values.is_empty() {
            return None;
        }

        let chosen_value = chosen_values.get(&ChannelKey::from(self))?;
        let function = self.find_function(&chosen_value.function.logical_channel, &chosen_value.function.name)?;
        let value = self.functions[function].to_dmx(&chosen_value.value)?;

        Some(ResolvedValue { value, function: Some(function) })
    }

    /// The value before anything is set, regardless of the current mode.
    fn initial_value(&self) -> ResolvedValue {
        self.initial_function.map_or(ResolvedValue { value: 0, function: None }, |function| self.default_of(function))
    }

    fn default_of(&self, function: usize) -> ResolvedValue {
        ResolvedValue { value: self.functions[function].default, function: Some(function) }
    }
}

impl Function {
    /// Converts a value to DMX, in the resolution of the channel. Values outside of the function are limited to its range.
    ///
    /// Returns `None` if the function has no such value: The channel set doesn't exist, or the function has no physical
    /// range.
    pub fn to_dmx(&self, value: &AttributeValue) -> Option<u32> {
        match value {
            AttributeValue::Physical(value) => {
                let position = (value - self.physical_from) / (self.physical_to - self.physical_from);
                dmx_at(&self.dmx_range, position)
            }
            AttributeValue::Percent(percent) => dmx_at(&self.dmx_range, percent / 100.0),
            AttributeValue::ChannelSet { name, position } => {
                let set = self.channel_sets.iter().find(|set| set.name == *name)?;
                position.map_or(Some(middle_of(&set.dmx_range)), |percent| dmx_at(&set.dmx_range, percent / 100.0))
            }
        }
    }
}

/// The DMX value at a position between 0 (start of the range) and 1 (end of the range).
fn dmx_at(range: &RangeInclusive<u32>, position: f64) -> Option<u32> {
    if !position.is_finite() {
        return None;
    }

    let (start, end) = (*range.start(), *range.end());
    Some(start + (f64::from(end - start) * position.clamp(0.0, 1.0)).round() as u32)
}

/// Channel sets and modes use the middle of their range, like in grandMA3.
pub fn middle_of(range: &RangeInclusive<u32>) -> u32 {
    range.start() + (range.end() - range.start()) / 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::feature_catalog::FixturePart;
    use crate::fixture::fixture_type::{ChannelSet, ModeCondition};
    use common::feature_catalog::FunctionKey;
    use AttributeValue::{Percent, Physical};

    fn function(name: &str, dmx_range: RangeInclusive<u32>, default: u32) -> Function {
        Function {
            name: name.into(),
            logical_channel: "L".into(),
            attribute: Some(0),
            dmx_range,
            default,
            physical_from: 0.0,
            physical_to: 1.0,
            mode_condition: None,
            channel_sets: vec![],
        }
    }

    /// A function that needs the given value range, and optionally a function, of the channel
    fn dependent(function: Function, channel: usize, master: Option<usize>, dmx_range: RangeInclusive<u32>) -> Function {
        Function { mode_condition: Some(ModeCondition { channel, function: master, dmx_range }), ..function }
    }

    fn channel(name: &str, functions: Vec<Function>) -> Channel {
        Channel {
            name: name.into(),
            geometry_path: vec!["Base".into()],
            part: FixturePart::Whole,
            dmx_break: 1,
            offsets: vec![0],
            initial_function: (!functions.is_empty()).then_some(0),
            functions,
        }
    }

    fn fixture_type(channels: Vec<Channel>) -> FixtureType {
        FixtureType {
            name: "N".into(), manufacturer: "M".into(), mode: "Mode".into(), attributes: vec![], channels, relations: vec![],
            can_have_children: true,
            subfixtures: vec![]
        }
    }

    /// A gobo channel, which gets switched from selection (0-127) to rotation (128-255) by the mode channel
    fn gobo_type() -> FixtureType {
        fixture_type(vec![
            channel("Gobo", vec![
                dependent(function("Select", 0..=255, 5), 1, None, 0..=127),
                dependent(function("Rotate", 0..=255, 100), 1, Some(1), 128..=255),
            ]),
            channel("Mode", vec![function("Selection", 0..=127, 0), function("Rotation", 128..=255, 128)]),
        ])
    }

    fn set(values: &[(&str, &str, AttributeValue)]) -> HashMap<ChannelKey, FunctionValue> {
        values.iter().map(|(channel, function, value)| (
            ChannelKey { geometry_path: vec!["Base".into()], name: channel.to_string() },
            FunctionValue {
                function: FunctionKey { logical_channel: "L".into(), name: function.to_string() }, value: value.clone()
            },
        )).collect()
    }

    #[test]
    fn physical_values_are_converted_and_limited() {
        let pan = Function { physical_from: 270.0, physical_to: -270.0, ..function("Pan", 0..=65535, 0) };

        for (value, expected) in [(270.0, 0), (0.0, 32768), (-270.0, 65535), (500.0, 0), (-500.0, 65535)] {
            assert_eq!(pan.to_dmx(&Physical(value)), Some(expected), "{value}");
        }
        assert_eq!(pan.to_dmx(&Physical(f64::NAN)), None);
    }

    #[test]
    fn functions_without_physical_range_only_support_percent() {
        let shutter = Function { physical_to: 0.0, ..function("Shutter", 100..=200, 100) };

        assert_eq!(shutter.to_dmx(&Percent(50.0)), Some(150));
        assert_eq!(shutter.to_dmx(&Percent(120.0)), Some(200));
        assert_eq!(shutter.to_dmx(&Physical(0.0)), None);
        assert_eq!(shutter.to_dmx(&Physical(1.0)), None);
    }

    #[test]
    fn full_resolution_can_be_reached() {
        assert_eq!(function("Dimmer", 0..=u32::MAX, 0).to_dmx(&Percent(100.0)), Some(u32::MAX));
    }

    #[test]
    fn channel_sets_use_their_middle_or_a_position() {
        let set = ChannelSet { name: "Star".into(), dmx_range: 128..=255, physical_from: 0.0, physical_to: 0.0 };
        let gobo = Function { channel_sets: vec![set], ..function("Gobo", 0..=255, 0) };

        let to_dmx = |name: &str, position| gobo.to_dmx(&AttributeValue::ChannelSet { name: name.into(), position });

        assert_eq!(to_dmx("Star", None), Some(191));
        assert_eq!(to_dmx("Moon", None), None);
        for (position, expected) in [(0.0, 128), (25.0, 160), (100.0, 255), (150.0, 255)] {
            assert_eq!(to_dmx("Star", Some(position)), Some(expected), "{position}");
        }
    }

    #[test]
    fn defaults_depend_on_the_mode() {
        let gobo_type = gobo_type();

        assert_eq!(gobo_type.dmx_values(&set(&[])), [5, 0]);
        assert_eq!(gobo_type.dmx_values(&set(&[("Mode", "Rotation", Percent(0.0))])), [100, 128]);
    }

    #[test]
    fn unusable_values_are_replaced_by_the_default() {
        let values = [("Gobo", "Unknown", Percent(50.0)), ("Unknown", "Select", Percent(50.0))];

        assert_eq!(gobo_type().dmx_values(&set(&values)), [5, 0]);
    }

    #[test]
    fn active_function_depends_on_value_and_mode() {
        let gobo_type = gobo_type();

        assert_eq!(gobo_type.active_function(0, &[50, 0]), Some(0));
        assert_eq!(gobo_type.active_function(0, &[50, 200]), Some(1));
        assert_eq!(gobo_type.active_function(1, &[50, 200]), Some(1));
    }

    #[test]
    fn mode_masters_can_depend_on_other_mode_masters() {
        let nested = fixture_type(vec![
            channel("A", vec![dependent(function("F", 0..=255, 7), 1, Some(0), 0..=255)]),
            channel("B", vec![dependent(function("F", 0..=255, 0), 2, None, 1..=255)]),
            channel("C", vec![function("F", 0..=255, 0)]),
        ]);

        assert_eq!(nested.active_function(0, &[0, 0, 0]), None);
        assert_eq!(nested.active_function(0, &[0, 0, 1]), Some(0));
    }

    #[test]
    fn channels_that_depend_on_each_other_use_their_initial_value() {
        let circular = fixture_type(vec![
            channel("A", vec![dependent(function("F", 0..=255, 1), 1, None, 9..=9)]),
            channel("B", vec![dependent(function("F", 0..=255, 2), 0, None, 9..=9)]),
            channel("Empty", vec![]),
        ]);

        assert_eq!(circular.dmx_values(&set(&[])), [1, 2, 0]);
    }
}
