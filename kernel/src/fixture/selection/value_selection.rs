use std::collections::HashMap;
use common::attribute_value::{AttributeValue, FunctionValue, ValueInput};
use common::feature_catalog::{ChannelKey, FixturePart, FunctionKey};
use common::fixture::FixtureError;
use common::physical_unit::PhysicalUnit;
use crate::fixture::dmx::ValueResolver;
use crate::fixture::fixture_type::{Channel, FixtureType, Function};

/// GDTFs that don't define a physical range get this one
const UNDEFINED_PHYSICAL_RANGE: (f64, f64) = (0.0, 1.0);

impl FixtureType {
    /// Finds out which channels and functions have to be set, so an attribute gets a value. See
    /// [`FixtureType::channels_of`] if multiple channels have the attribute, for example because of pixels.
    ///
    /// # Arguments
    ///
    /// * `part`          - The whole fixture or one of its subfixtures
    /// * `attribute`     - The name or pretty name of the attribute, regardless of upper and lower case
    /// * `input`         - The value that was entered by the user
    /// * `chosen_values` - The current values of the programmer. Channels keep their function if it supports the new value
    ///
    /// # Errors
    ///
    /// * [`UnknownAttribute`](FixtureError::UnknownAttribute) – if the fixture or subfixture doesn't have the attribute
    /// * [`UnknownChannelSet`](FixtureError::UnknownChannelSet) – if no function of the attribute has the channel set
    /// * [`InvalidNumber`](FixtureError::InvalidNumber) – if the value is infinite or not a number
    pub fn select_values(
        &self, part: FixturePart, attribute: &str, input: &ValueInput,
        chosen_values: &HashMap<ChannelKey, FunctionValue>
    ) -> Result<Vec<(ChannelKey, FunctionValue)>, FixtureError> {
        if number_of(input).is_some_and(|number| !number.is_finite()) {
            return Err(FixtureError::InvalidNumber);
        }

        let index = self.find_attribute(part, attribute)?;
        let channels = self.channels_of(part, index);
        let mut resolver = ValueResolver::new(self, chosen_values);
        let values: Vec<_> = channels.iter()
            .filter_map(|channel| self.select_value(&self.channels[*channel], index, input, &mut resolver))
            .collect();

        match input {
            ValueInput::ChannelSet { name, .. } if values.is_empty() => {
                Err(FixtureError::UnknownChannelSet { name: name.clone(), available: self.channel_sets_of(&channels, index) })
            }
            _ => Ok(values),
        }
    }

    /// Returns the index of an attribute that can be used on a fixture or subfixture, see [`FixtureType::channels_of`].
    ///
    /// Prefers exact names, because GDTFs can contain names that only differ in upper and lower case.
    pub fn find_attribute(&self, part: FixturePart, name: &str) -> Result<usize, FixtureError> {
        let is_usable = |index: usize| !self.channels_of(part, index).is_empty();
        let position = |matches: &dyn Fn(&str, &str) -> bool| {
            (0..self.attributes.len()).find(|index| {
                let attribute = &self.attributes[*index];
                matches(&attribute.name, &attribute.pretty_name) && is_usable(*index)
            })
        };

        position(&|attribute, _| attribute == name)
            .or_else(|| position(&|attribute, _| is_same(attribute, name)))
            .or_else(|| position(&|_, pretty_name| is_same(pretty_name, name)))
            .ok_or_else(|| FixtureError::UnknownAttribute {
                attribute: name.to_string(),
                available: (0..self.attributes.len())
                    .filter(|index| is_usable(*index))
                    .map(|index| self.attributes[index].name.clone())
                    .collect(),
            })
    }

    /// Prefers the current function, and then the ones that don't need another mode.
    ///
    /// Returns `None` if the channel doesn't have the attribute, or not the channel set.
    fn select_value(
        &self, channel: &Channel, attribute: usize, input: &ValueInput, resolver: &mut ValueResolver
    ) -> Option<(ChannelKey, FunctionValue)> {
        let current = resolver.chosen_function(channel);
        let mut candidates: Vec<(usize, &Function, AttributeValue)> = channel.functions.iter().enumerate()
            .filter(|(_, function)| function.attribute == Some(attribute))
            .filter_map(|(index, function)| Some((index, function, self.interpret(function, input)?)))
            .collect();
        // Functions with the same priority stay in the order of the GDTF
        candidates.sort_by_cached_key(|(index, function, _)| (Some(*index) != current, !resolver.is_available(function)));

        let (_, function, value) = candidates.into_iter().next()?;
        Some((ChannelKey::from(channel), FunctionValue { function: FunctionKey::from(function), value }))
    }

    /// Returns `None` if the function doesn't have the channel set.
    fn interpret(&self, function: &Function, input: &ValueInput) -> Option<AttributeValue> {
        match input {
            ValueInput::Number(number) if self.has_physical_values(function) => Some(AttributeValue::Physical(*number)),
            ValueInput::Number(number) | ValueInput::Percent(number) => Some(AttributeValue::Percent(*number)),
            ValueInput::ChannelSet { name, position } => {
                let sets = &function.channel_sets;
                sets.iter().find(|set| set.name == *name)
                    .or_else(|| sets.iter().find(|set| is_same(&set.name, name)))
                    .map(|set| AttributeValue::ChannelSet { name: set.name.clone(), position: *position })
            }
        }
    }

    /// Whether a number without `%` can be in the unit of the attribute
    pub fn has_physical_values(&self, function: &Function) -> bool {
        let unit = function.attribute.map_or(PhysicalUnit::None, |attribute| self.attributes[attribute].unit);
        let range = (function.physical_from, function.physical_to);

        unit != PhysicalUnit::None && range.0 != range.1 && range != UNDEFINED_PHYSICAL_RANGE
    }

    /// The names of all channel sets that the channels have for an attribute, each of them only once
    fn channel_sets_of(&self, channels: &[usize], attribute: usize) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let functions = channels.iter().flat_map(|channel| &self.channels[*channel].functions)
            .filter(|function| function.attribute == Some(attribute));

        for set in functions.flat_map(|function| &function.channel_sets) {
            if !names.contains(&set.name) {
                names.push(set.name.clone());
            }
        }

        names
    }
}

fn number_of(input: &ValueInput) -> Option<f64> {
    match input {
        ValueInput::Number(number) | ValueInput::Percent(number) => Some(*number),
        ValueInput::ChannelSet { position, .. } => *position,
    }
}

fn is_same(left: &str, right: &str) -> bool {
    left.to_lowercase() == right.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::fixture_type::{Attribute, ChannelSet, ModeCondition};
    use AttributeValue::{Percent, Physical};

    fn attribute(name: &str, pretty_name: &str, unit: PhysicalUnit) -> Attribute {
        Attribute { name: name.into(), pretty_name: pretty_name.into(), feature_group: None, activation_group: None, unit }
    }

    fn function(name: &str, attribute: usize, physical: (f64, f64), sets: &[&str]) -> Function {
        Function {
            name: name.into(),
            logical_channel: "L".into(),
            attribute: Some(attribute),
            dmx_range: 0..=255,
            default: 0,
            physical_from: physical.0,
            physical_to: physical.1,
            mode_condition: None,
            channel_sets: sets.iter()
                .map(|name| ChannelSet { name: name.to_string(), dmx_range: 0..=9, physical_from: 0.0, physical_to: 0.0 })
                .collect(),
        }
    }

    fn channel(geometry: &str, name: &str, functions: Vec<Function>) -> Channel {
        Channel {
            name: name.into(),
            geometry_path: vec![geometry.into()],
            part: FixturePart::Whole,
            dmx_break: 1,
            offsets: vec![0],
            functions,
            initial_function: Some(0),
        }
    }

    fn set(name: &str) -> ValueInput {
        ValueInput::ChannelSet { name: name.into(), position: None }
    }

    /// A head with a gobo wheel and two pixels
    fn head() -> FixtureType {
        let pixel = |name| channel(name, "Red", vec![function("Red", 2, (0.0, 1.0), &[])]);

        FixtureType {
            name: "N".into(),
            manufacturer: "M".into(),
            mode: "Mode".into(),
            attributes: vec![
                attribute("Pan", "P", PhysicalUnit::Angle),
                attribute("Gobo1", "G1", PhysicalUnit::None),
                attribute("ColorAdd_R", "R", PhysicalUnit::ColorComponent),
            ],
            channels: vec![
                channel("Yoke", "Pan", vec![function("Pan", 0, (-270.0, 270.0), &[])]),
                channel("Head", "Gobo", vec![
                    function("Select", 1, (0.0, 1.0), &["Open", "Star"]), function("Shake", 1, (0.0, 1.0), &["Star", "Moon"]),
                ]),
                pixel("Pixel 1"),
                pixel("Pixel 2"),
            ],
            relations: vec![],
            can_have_children: true,
            subfixtures: vec![],
        }
    }

    /// The selected values as geometry, function and value
    fn select(
        attribute: &str, input: ValueInput, chosen_values: &HashMap<ChannelKey, FunctionValue>
    ) -> Result<Vec<(String, String, AttributeValue)>, FixtureError> {
        Ok(head().select_values(FixturePart::Whole, attribute, &input, chosen_values)?.into_iter()
            .map(|(key, value)| (key.geometry_path.join("."), value.function.name, value.value))
            .collect())
    }

    fn select_new(attribute: &str, input: ValueInput) -> Result<Vec<(String, String, AttributeValue)>, FixtureError> {
        select(attribute, input, &HashMap::new())
    }

    #[test]
    fn numbers_are_physical_if_the_attribute_has_a_unit() {
        assert_eq!(select_new("Pan", ValueInput::Number(45.0)).unwrap(), [("Yoke".into(), "Pan".into(), Physical(45.0))]);
        assert_eq!(select_new("Pan", ValueInput::Percent(45.0)).unwrap(), [("Yoke".into(), "Pan".into(), Percent(45.0))]);
        assert_eq!(select_new("Gobo1", ValueInput::Number(45.0)).unwrap()[0].2, Percent(45.0));
    }

    #[test]
    fn numbers_are_percent_if_the_physical_range_is_undefined() {
        assert_eq!(select_new("ColorAdd_R", ValueInput::Number(50.0)).unwrap()[0].2, Percent(50.0));
    }

    #[test]
    fn all_channels_of_an_attribute_are_set() {
        let geometries: Vec<_> = select_new("ColorAdd_R", ValueInput::Percent(1.0)).unwrap().into_iter()
            .map(|(geometry, ..)| geometry)
            .collect();

        assert_eq!(geometries, ["Pixel 1", "Pixel 2"]);
    }

    #[test]
    fn names_ignore_case_and_can_be_pretty_names() {
        assert!(select_new("pan", ValueInput::Percent(1.0)).is_ok());
        assert!(select_new("g1", ValueInput::Percent(1.0)).is_ok());

        let error = select_new("Tilt", ValueInput::Percent(1.0)).unwrap_err().to_string();
        assert_eq!(error, "There is no attribute \"Tilt\". Available: Pan, Gobo1, ColorAdd_R");
    }

    #[test]
    fn channel_sets_decide_the_function() {
        let selected = |input| {
            let (_, function, value) = select_new("Gobo1", input).unwrap().remove(0);
            (function, value)
        };
        let value = |name: &str, position| AttributeValue::ChannelSet { name: name.into(), position };

        assert_eq!(selected(set("star")), ("Select".into(), value("Star", None)));
        assert_eq!(
            selected(ValueInput::ChannelSet { name: "Moon".into(), position: Some(80.0) }),
            ("Shake".into(), value("Moon", Some(80.0)))
        );
        assert_eq!(
            select_new("Gobo1", set("Sun")).unwrap_err().to_string(),
            "There is no value named \"Sun\". Available: Open, Star, Moon"
        );
    }

    #[test]
    fn functions_that_fit_to_the_mode_are_preferred() {
        let mut head = head();
        // Only available while Pan is in its upper half, which isn't the default
        head.channels[1].functions[0].mode_condition = Some(ModeCondition { channel: 0, function: None, dmx_range: 128..=255 });
        let function = |input| head.select_values(FixturePart::Whole, "Gobo1", &input, &HashMap::new()).unwrap().remove(0).1.function.name;

        assert_eq!(function(ValueInput::Percent(50.0)), "Shake");
        assert_eq!(function(set("Open")), "Select");
    }

    #[test]
    fn channels_keep_their_function_if_possible() {
        let shake = HashMap::from(
            [head().select_values(FixturePart::Whole, "Gobo1", &set("Moon"), &HashMap::new()).unwrap().remove(0)]
        );
        let function = |input| select("Gobo1", input, &shake).unwrap().remove(0).1;

        assert_eq!(function(ValueInput::Percent(50.0)), "Shake");
        assert_eq!(function(set("Star")), "Shake");
        assert_eq!(function(set("Open")), "Select");
    }

    #[test]
    fn invalid_numbers_are_rejected() {
        assert_eq!(select_new("Pan", ValueInput::Number(f64::NAN)), Err(FixtureError::InvalidNumber));
        assert_eq!(select_new("Pan", ValueInput::Percent(f64::INFINITY)), Err(FixtureError::InvalidNumber));

        let position = Some(f64::NAN);
        let input = ValueInput::ChannelSet { name: "Star".into(), position };
        assert_eq!(select_new("Gobo1", input), Err(FixtureError::InvalidNumber));
    }
}
