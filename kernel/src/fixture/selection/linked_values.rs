use std::collections::BTreeSet;
use std::ops::RangeInclusive;
use common::attribute_value::{AttributeValue, FunctionValue, ValueInput};
use common::feature_catalog::{ChannelKey, FixturePart, FunctionKey};
use common::fixture::FixtureError;
use crate::fixture::dmx::{middle_of, ResolvedValue, ValueResolver};
use crate::fixture::fixture_type::{Channel, FixtureType, Function, ModeCondition};
use crate::fixture::programmer::ChannelValues;

impl FixtureType {
    /// Like [`FixtureType::select_values`], but with everything that belongs to the value:
    /// - The mode masters that are needed by the chosen functions. They keep their value if it already fits. Channels that
    ///   don't have the attribute in this mode are left out.
    /// - The current values of the other attributes in the activation group, for example `Tilt` if `Pan` is set.
    ///
    /// # Arguments
    ///
    /// * `part`       - The whole fixture or one of its subfixtures
    /// * `attribute`  - The name or pretty name of the attribute, regardless of upper and lower case
    /// * `input`      - The value that was entered by the user
    /// * `current`    - All values the fixture has at the moment
    ///
    /// # Errors
    ///
    /// The same as for [`FixtureType::select_values`].
    pub fn select_linked_values(
        &self, part: FixturePart, attribute: &str, input: &ValueInput, current: &ChannelValues
    ) -> Result<Vec<(ChannelKey, FunctionValue)>, FixtureError> {
        let mut links = ValueLinks { fixture_type: self, values: current.clone(), linked: vec![false; self.channels.len()] };

        // Decides the mode, because the same attribute can need another mode on each channel
        links.add_first(self.select_values(part, attribute, input, current)?);
        let selected = self.select_values(part, attribute, input, &links.values)?;
        links.add_available(selected);
        if let Some(group) = &self.attributes[self.find_attribute(part, attribute)?].activation_group {
            links.add_group(group);
        }

        Ok(links.into_linked_values())
    }

    /// Returns the channels with a value that doesn't fit to the mode which the other values result in.
    pub fn unavailable_channels(&self, values: &ChannelValues) -> Vec<ChannelKey> {
        let mut resolver = ValueResolver::new(self, values);

        self.channels.iter()
            .filter(|channel| channel.chosen_value(values).and_then(|value| value.function)
                .is_some_and(|function| !resolver.is_available(&channel.functions[function])))
            .map(ChannelKey::from)
            .collect()
    }

    /// The function and value that result in a DMX value. They still mean the same if the user switches to another mode.
    fn to_function_value(&self, channel: &Channel, value: ResolvedValue) -> Option<FunctionValue> {
        let function = &channel.functions[value.function?];

        Some(FunctionValue { function: FunctionKey::from(function), value: self.to_attribute_value(function, value.value) })
    }

    /// The opposite of [`Function::to_dmx`]. Prefers the value that is the easiest to understand.
    fn to_attribute_value(&self, function: &Function, value: u32) -> AttributeValue {
        let position = position_in(&function.dmx_range, value);
        let physical = function.physical_from + (function.physical_to - function.physical_from) * position;
        let set = function.channel_sets.iter().find(|set| set.dmx_range.contains(&value));

        let candidates = [
            set.map(|set| AttributeValue::ChannelSet { name: set.name.clone(), position: None }),
            self.has_physical_values(function).then_some(AttributeValue::Physical(physical)),
            set.map(|set| AttributeValue::ChannelSet {
                name: set.name.clone(), position: Some(position_in(&set.dmx_range, value) * 100.0)
            }),
        ];
        candidates.into_iter().flatten()
            .find(|candidate| function.to_dmx(candidate) == Some(value))
            .unwrap_or(AttributeValue::Percent(position * 100.0))
    }
}

/// Collects the values that are set together
struct ValueLinks<'a> {
    fixture_type: &'a FixtureType,
    /// All values the fixture will have
    values: ChannelValues,
    /// Whether the value of a channel is part of the result. It isn't changed anymore then.
    linked: Vec<bool>,
}

impl<'a> ValueLinks<'a> {
    /// Adds only one of the values with its modes, preferably one that already fits to the current mode.
    fn add_first(&mut self, mut selected: Vec<(ChannelKey, FunctionValue)>) {
        let mut all_values = self.values.clone();
        all_values.extend(selected.iter().cloned());
        let unavailable = self.fixture_type.unavailable_channels(&all_values);

        selected.sort_by_key(|(channel, _)| unavailable.contains(channel));
        selected.truncate(1);

        self.add_selected(selected);
    }

    /// Adds the values, except for functions that don't exist in the mode that was already decided.
    fn add_available(&mut self, mut selected: Vec<(ChannelKey, FunctionValue)>) {
        let decided = self.values.clone();
        selected.retain(|(channel, _)| !self.is_linked(channel));
        let added = self.add_selected(selected);

        let unavailable = self.fixture_type.unavailable_channels(&self.values);
        for index in added {
            let channel = ChannelKey::from(&self.fixture_type.channels[index]);
            if unavailable.contains(&channel) {
                self.linked[index] = false;
                match decided.get(&channel) {
                    Some(value) => self.values.insert(channel, value.clone()),
                    None => self.values.remove(&channel),
                };
            }
        }
    }

    /// Returns the indices of the channels.
    fn add_selected(&mut self, selected: Vec<(ChannelKey, FunctionValue)>) -> Vec<usize> {
        let channels: Vec<usize> = selected.iter().filter_map(|(key, _)| self.fixture_type.find_channel(key)).collect();
        self.values.extend(selected);

        for channel in &channels {
            self.linked[*channel] = true;
        }
        self.add_all_mode_masters(&channels);
        channels
    }

    fn is_linked(&self, key: &ChannelKey) -> bool {
        self.fixture_type.find_channel(key).is_some_and(|channel| self.linked[channel])
    }

    /// Adds the current values of all channels that do something for the activation group at the moment.
    fn add_group(&mut self, group: &str) {
        let fixture_type = self.fixture_type;
        // These would have another meaning than before
        for channel in fixture_type.unavailable_channels(&self.values) {
            self.values.remove(&channel);
        }

        let current = fixture_type.resolve_values(&self.values);
        let is_in_group = |channel: &usize| fixture_type.is_in_group(*channel, current[*channel].current(), group);
        // Not the mode masters, because they can belong to another subfixture
        let selected: Vec<usize> = self.linked_channels().into_iter().filter(is_in_group).collect();
        let members: Vec<usize> = fixture_type.group_channels(&selected, group).into_iter()
            .filter(|channel| !self.linked[*channel] && is_in_group(channel))
            .collect();

        for channel in &members {
            self.add_value(*channel, current[*channel].current());
        }
        self.add_all_mode_masters(&members);
    }

    /// Adds the mode masters that are needed by the current functions of the channels.
    fn add_all_mode_masters(&mut self, channels: &[usize]) {
        for channel in channels {
            let channel = &self.fixture_type.channels[*channel];
            let function = channel.chosen_value(&self.values).and_then(|value| value.function);

            if let Some(function) = function {
                self.add_mode_masters(&channel.functions[function]);
            }
        }
    }

    /// Adds the mode master of a function, and the master of this master if there is one.
    fn add_mode_masters(&mut self, function: &'a Function) {
        let mut next = function.mode_condition.as_ref();

        // Every channel is only added once, so this ends even if masters depend on each other
        while let Some(condition) = next.filter(|condition| !self.linked[condition.channel]) {
            let master = &self.fixture_type.channels[condition.channel];
            let current = ValueResolver::new(self.fixture_type, &self.values).resolve(condition.channel).current();
            let Some(value) = condition.fitting_value(master, current) else { return };

            self.add_value(condition.channel, value);
            next = value.function.and_then(|function| master.functions[function].mode_condition.as_ref());
        }
    }

    fn add_value(&mut self, index: usize, value: ResolvedValue) {
        let channel = &self.fixture_type.channels[index];
        // Keeps the value exactly like the user has entered it
        if channel.chosen_value(&self.values) != Some(value) {
            let Some(function_value) = self.fixture_type.to_function_value(channel, value) else { return };
            self.values.insert(ChannelKey::from(channel), function_value);
        }

        self.linked[index] = true;
    }

    fn linked_channels(&self) -> Vec<usize> {
        (0..self.linked.len()).filter(|channel| self.linked[*channel]).collect()
    }

    fn into_linked_values(mut self) -> Vec<(ChannelKey, FunctionValue)> {
        self.linked_channels().into_iter()
            .filter_map(|channel| self.values.remove_entry(&ChannelKey::from(&self.fixture_type.channels[channel])))
            .collect()
    }
}

impl FixtureType {
    fn is_in_group(&self, channel: usize, value: ResolvedValue, group: &str) -> bool {
        value.function
            .and_then(|function| self.channels[channel].functions[function].attribute)
            .is_some_and(|attribute| self.attributes[attribute].activation_group.as_deref() == Some(group))
    }

    /// Returns all channels that belong to the same activation group as the selected ones, from the perspective of their
    /// parts of the fixture. For example the other colors of the same pixel, or `Pan` of the whole fixture for `Tilt` of a head.
    fn group_channels(&self, selected: &[usize], group: &str) -> BTreeSet<usize> {
        let parts: BTreeSet<FixturePart> = selected.iter().map(|channel| self.channels[*channel].part).collect();
        let attributes: Vec<usize> = (0..self.attributes.len())
            .filter(|attribute| self.attributes[*attribute].activation_group.as_deref() == Some(group))
            .collect();

        parts.into_iter()
            .flat_map(|part| attributes.iter().flat_map(move |attribute| self.channels_of(part, *attribute)))
            .collect()
    }
}

impl ModeCondition {
    /// The value the mode master needs: the current one if it fits, or else the middle of the range, like in grandMA3.
    ///
    /// Returns `None` if the master can't have such a value.
    fn fitting_value(&self, master: &Channel, current: ResolvedValue) -> Option<ResolvedValue> {
        let range = self.function.map_or(self.dmx_range.clone(), |function| {
            intersection(&self.dmx_range, &master.functions[function].dmx_range)
        });
        if range.is_empty() {
            return None;
        }

        let value = if range.contains(&current.value) { current.value } else { middle_of(&range) };
        let function = self.function
            .or(current.function.filter(|_| value == current.value))
            .or_else(|| master.functions.iter().position(|function| function.dmx_range.contains(&value)))?;
        Some(ResolvedValue { value, function: Some(function) })
    }
}

fn intersection(left: &RangeInclusive<u32>, right: &RangeInclusive<u32>) -> RangeInclusive<u32> {
    *left.start().max(right.start())..=*left.end().min(right.end())
}

/// The position of a value between 0 (start of the range) and 1 (end of the range)
fn position_in(range: &RangeInclusive<u32>, value: u32) -> f64 {
    let (start, end) = (f64::from(*range.start()), f64::from(*range.end()));
    if start == end { 0.0 } else { (f64::from(value) - start) / (end - start) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::fixture_type::{assign_subfixtures, Attribute, ChannelSet};
    use common::physical_unit::PhysicalUnit;
    use ValueInput::Percent;

    fn attribute(name: &str, group: Option<&str>) -> Attribute {
        Attribute {
            name: name.into(),
            pretty_name: name.into(),
            feature_group: None,
            activation_group: group.map(String::from),
            unit: PhysicalUnit::None,
        }
    }

    fn function(name: &str, attribute: usize, dmx_range: RangeInclusive<u32>) -> Function {
        Function {
            name: name.into(),
            logical_channel: "L".into(),
            attribute: Some(attribute),
            default: *dmx_range.start(),
            dmx_range,
            physical_from: 0.0,
            physical_to: 1.0,
            mode_condition: None,
            channel_sets: vec![],
        }
    }

    /// A function that needs a function of another channel
    fn dependent(function: Function, channel: usize, master: usize, dmx_range: RangeInclusive<u32>) -> Function {
        Function { mode_condition: Some(ModeCondition { channel, function: Some(master), dmx_range }), ..function }
    }

    fn channel(path: &[&str], name: &str, functions: Vec<Function>) -> Channel {
        Channel {
            name: name.into(),
            geometry_path: path.iter().map(|name| name.to_string()).collect(),
            part: FixturePart::Whole,
            dmx_break: 1,
            offsets: vec![0],
            functions,
            initial_function: Some(0),
        }
    }

    fn fixture_type(attributes: Vec<Attribute>, mut channels: Vec<Channel>) -> FixtureType {
        FixtureType {
            name: "N".into(),
            manufacturer: "M".into(),
            mode: "Mode".into(),
            attributes,
            can_have_children: true,
            subfixtures: assign_subfixtures(&mut channels),
            channels,
            relations: vec![],
        }
    }

    /// A gobo position that is an index or a rotation, depending on a mode that depends on another channel
    fn gobo_type() -> FixtureType {
        let position = vec![
            dependent(function("Index", 0, 0..=255), 1, 0, 0..=127),
            dependent(function("Rotate", 1, 0..=255), 1, 1, 128..=255),
        ];
        let mode = vec![function("IndexMode", 2, 0..=127), dependent(function("RotateMode", 2, 128..=255), 2, 1, 200..=255)];
        let main = vec![function("Off", 3, 0..=199), function("On", 3, 200..=255)];

        fixture_type(
            vec![attribute("Index", None), attribute("Rotate", None), attribute("Mode", None), attribute("Main", None)],
            vec![channel(&["B"], "Pos", position), channel(&["B"], "Mode", mode), channel(&["B"], "Main", main)],
        )
    }

    /// The channels with their function and DMX value, for example `Pos Rotate 128`
    fn describe(fixture_type: &FixtureType, values: &[(ChannelKey, FunctionValue)]) -> Vec<String> {
        let values = values.iter().cloned().collect();

        fixture_type.channels.iter()
            .filter_map(|channel| Some((channel, channel.chosen_value(&values)?)))
            .map(|(channel, value)| {
                let path = channel.geometry_path[1..].iter().map(|name| format!("{name}.")).collect::<String>();
                format!("{path}{} {} {}", channel.name, channel.functions[value.function.unwrap()].name, value.value)
            })
            .collect()
    }

    #[test]
    fn modes_are_set_over_multiple_stages() {
        let gobo = gobo_type();
        let values = gobo.select_linked_values(FixturePart::Whole, "Rotate", &Percent(50.0), &ChannelValues::new()).unwrap();

        assert_eq!(describe(&gobo, &values), ["Pos Rotate 128", "Mode RotateMode 191", "Main On 227"]);
        assert!(gobo.unavailable_channels(&values.into_iter().collect()).is_empty());
    }

    #[test]
    fn fitting_modes_keep_their_value() {
        let gobo = gobo_type();
        let values = gobo.select_linked_values(FixturePart::Whole, "Index", &Percent(50.0), &ChannelValues::new()).unwrap();
        assert_eq!(describe(&gobo, &values), ["Pos Index 128", "Mode IndexMode 0"]);

        let current = gobo.select_linked_values(FixturePart::Whole, "Main", &Percent(100.0), &ChannelValues::new()).unwrap();
        // The first function of the attribute
        assert_eq!(describe(&gobo, &current), ["Main Off 199"]);
        let values = gobo.select_linked_values(FixturePart::Whole, "Rotate", &Percent(0.0), &current.into_iter().collect()).unwrap();
        assert_eq!(describe(&gobo, &values)[2], "Main On 227");
    }

    #[test]
    fn changed_modes_make_values_unavailable() {
        let gobo = gobo_type();
        let mut values: ChannelValues = gobo.select_linked_values(FixturePart::Whole, "Rotate", &Percent(50.0), &ChannelValues::new()).unwrap()
            .into_iter().collect();
        values.extend(gobo.select_values(FixturePart::Whole, "Main", &Percent(0.0), &ChannelValues::new()).unwrap());

        let names: Vec<_> = gobo.unavailable_channels(&values).into_iter().map(|channel| channel.name).collect();
        // Main is off, so neither the mode nor the rotation fit
        assert_eq!(names, ["Pos", "Mode"]);
    }

    #[test]
    fn channels_without_the_attribute_in_the_decided_mode_are_left_out() {
        // The effect is on the first channel in the one mode, and on the second channel in the other one
        let effects = fixture_type(vec![attribute("Effect", None), attribute("Mode", None)], vec![
            channel(&["B"], "First", vec![dependent(function("E1", 0, 0..=255), 2, 1, 128..=255)]),
            channel(&["B"], "Second", vec![dependent(function("E2", 0, 0..=255), 2, 0, 0..=127)]),
            channel(&["B"], "Mode", vec![function("M1", 1, 0..=127), function("M2", 1, 128..=255)]),
        ]);

        let values = effects.select_linked_values(FixturePart::Whole, "Effect", &Percent(100.0), &ChannelValues::new()).unwrap();
        assert_eq!(describe(&effects, &values), ["Second E2 255", "Mode M1 0"]);

        let key = ChannelKey::from(&effects.channels[2]);
        let mode = effects.to_function_value(&effects.channels[2], ResolvedValue { value: 200, function: Some(1) }).unwrap();
        let values = effects.select_linked_values(FixturePart::Whole, "Effect", &Percent(100.0), &[(key, mode)].into()).unwrap();
        assert_eq!(describe(&effects, &values), ["First E1 255", "Mode M2 200"]);
    }

    #[test]
    fn circular_modes_end() {
        let circular = fixture_type(vec![attribute("A", None), attribute("B", None)], vec![
            channel(&["B"], "A", vec![dependent(function("A", 0, 0..=255), 1, 0, 100..=200)]),
            channel(&["B"], "B", vec![dependent(function("B", 1, 0..=255), 0, 0, 100..=200)]),
        ]);

        let values = circular.select_linked_values(FixturePart::Whole, "A", &Percent(0.0), &ChannelValues::new()).unwrap();
        assert_eq!(describe(&circular, &values), ["A A 0", "B B 150"]);
    }

    #[test]
    fn single_attributes_of_a_group_belong_together_across_geometries() {
        let position = || Some("PanTilt");
        let head = fixture_type(
            vec![attribute("Pan", position()), attribute("Tilt", position()), attribute("Dimmer", None)],
            vec![
                channel(&["B", "Yoke"], "Pan", vec![function("Pan", 0, 0..=255)]),
                channel(&["B", "Yoke", "Head"], "Tilt", vec![function("Tilt", 1, 0..=255)]),
                channel(&["B", "Yoke", "Head"], "Dimmer", vec![function("Dimmer", 2, 0..=255)]),
            ]
        );
        let tilt = head.select_values(FixturePart::Whole, "Tilt", &Percent(20.0), &ChannelValues::new()).unwrap().into_iter().collect();

        let values = head.select_linked_values(FixturePart::Whole, "Pan", &Percent(100.0), &tilt).unwrap();
        assert_eq!(describe(&head, &values), ["Yoke.Pan Pan 255", "Yoke.Head.Tilt Tilt 51"]);
        let values = head.select_linked_values(FixturePart::Whole, "Dimmer", &Percent(100.0), &tilt).unwrap();
        assert_eq!(describe(&head, &values), ["Yoke.Head.Dimmer Dimmer 255"]);
    }

    #[test]
    fn groups_stay_inside_of_a_subfixture() {
        let color = || Some("ColorRGB");
        let mut channels = Vec::new();
        for pixel in ["P1", "P2"] {
            // Both colors need a mode of the whole fixture
            let color = |name, attribute| dependent(function(name, attribute, 0..=255), 4, 0, 128..=255);
            channels.push(channel(&["B", pixel, "R"], "Red", vec![color("Red", 0)]));
            channels.push(channel(&["B", pixel, "G"], "Green", vec![color("Green", 1)]));
        }
        channels.push(channel(&["B"], "Mode", vec![function("Mode", 2, 0..=255)]));
        let bar = fixture_type(vec![attribute("Red", color()), attribute("Green", color()), attribute("Mode", None)], channels);
        let select = |part| {
            let values = bar.select_linked_values(part, "Red", &Percent(100.0), &ChannelValues::new()).unwrap();
            describe(&bar, &values)
        };

        assert_eq!(select(bar.find_subfixture("P2").unwrap()), ["P2.R.Red Red 255", "P2.G.Green Green 0", "Mode Mode 191"]);
        assert_eq!(select(FixturePart::Whole).len(), 5);
    }

    #[test]
    fn groups_contain_attributes_of_parents_and_subfixtures() {
        let position = || Some("PanTilt");
        let heads = fixture_type(vec![attribute("Pan", position()), attribute("Tilt", position())], vec![
            channel(&["B"], "Pan", vec![function("Pan", 0, 0..=255)]),
            channel(&["B", "H1"], "Tilt", vec![function("Tilt", 1, 0..=255)]),
            channel(&["B", "H2"], "Tilt", vec![function("Tilt", 1, 0..=255)]),
        ]);
        let select = |part, attribute| {
            let values = heads.select_linked_values(part, attribute, &Percent(100.0), &ChannelValues::new()).unwrap();
            describe(&heads, &values)
        };

        assert_eq!(select(heads.find_subfixture("H2").unwrap(), "Tilt"), ["Pan Pan 0", "H2.Tilt Tilt 255"]);
        assert_eq!(select(FixturePart::Whole, "Pan"), ["Pan Pan 255", "H1.Tilt Tilt 0", "H2.Tilt Tilt 0"]);
    }

    #[test]
    fn dmx_values_become_understandable_values() {
        let mut gobo = gobo_type();
        let set = ChannelSet { name: "Star".into(), dmx_range: 10..=20, physical_from: 0.0, physical_to: 0.0 };
        gobo.channels[0].functions[0].channel_sets.push(set);
        let convert = |function: &Function, value| {
            let converted = gobo.to_attribute_value(function, value);
            assert_eq!(function.to_dmx(&converted), Some(value));
            converted.to_string()
        };

        let index = &gobo.channels[0].functions[0];
        assert_eq!(convert(index, 15), "\"Star\"");
        assert_eq!(convert(index, 10), "\"Star\" 0%");
        assert_eq!(convert(index, 0), "0%");
        let single_value = Function { dmx_range: 7..=7, ..index.clone() };
        assert_eq!(convert(&single_value, 7), "0%");
    }
}
