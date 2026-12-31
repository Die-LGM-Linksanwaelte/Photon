use std::collections::{BTreeMap, HashMap};
use common::attribute_value::FunctionValue;
use common::dmx_plan::{PlannedChannel, PlannedValue, ValueLayer};
use common::feature_catalog::ChannelKey;
use common::fixture::{ChannelInUniverse, ChannelIndex, MAX_CHANNEL};
use crate::fixture::dmx_values::ResolvedValue;
use crate::fixture::fixture_type::{Channel, FixtureType, RelationKind};

impl FixtureType {
    /// Plans all channels of one fixture, in the same order as in the fixture type.
    ///
    /// # Arguments
    ///
    /// * `first_index`     - The index that the first channel of the fixture gets in the plan
    /// * `start_addresses` - The start address for each DMX break. Channels of missing breaks have no output
    /// * `set_values`      - The values that decide which mode is active, and therefore which defaults are used
    pub fn plan_channels(
        &self, first_index: usize, start_addresses: &BTreeMap<u32, ChannelInUniverse>,
        set_values: &HashMap<ChannelKey, FunctionValue>
    ) -> Vec<PlannedChannel> {
        self.resolve_values(set_values).into_iter().enumerate()
            .map(|(index, resolved)| PlannedChannel {
                addresses: self.channels[index].addresses(start_addresses),
                default: self.plan_value(first_index, index, resolved.default),
            })
            .collect()
    }

    /// Plans the values that were set on one fixture. Channels without a usable value are left out.
    ///
    /// # Arguments
    ///
    /// * `first_index` - The index of the first channel of the fixture in the plan
    /// * `set_values`  - The values of a single source, for example of the programmer of one user
    pub fn plan_values(&self, first_index: usize, set_values: &HashMap<ChannelKey, FunctionValue>) -> ValueLayer {
        self.channels.iter().enumerate()
            .filter_map(|(index, channel)| {
                let value = channel.set_value(set_values)?;
                Some((first_index + index, self.plan_value(first_index, index, value)))
            })
            .collect()
    }

    fn plan_value(&self, first_index: usize, channel: usize, resolved: ResolvedValue) -> PlannedValue {
        let function = resolved.function.map(|function| &self.channels[channel].functions[function]);

        PlannedValue {
            value: resolved.value,
            range: function.map_or(resolved.value..=resolved.value, |function| function.dmx_range.clone()),
            masters: self.relations.iter()
                .filter(|relation| relation.kind == RelationKind::Multiply)
                .filter(|relation| relation.follower == channel && Some(relation.follower_function) == resolved.function)
                .map(|relation| first_index + relation.master)
                .collect(),
        }
    }
}

impl Channel {
    /// The addresses of the channel from coarse to fine. Empty if it is virtual, or if its DMX break has no address.
    pub fn addresses(&self, start_addresses: &BTreeMap<u32, ChannelInUniverse>) -> Vec<ChannelInUniverse> {
        start_addresses.get(&self.dmx_break)
            .map(|start| self.offsets.iter().map(|offset| add_offset(*start, *offset)).collect())
            .unwrap_or_default()
    }
}

/// Continues in the next universe if the current one is full.
fn add_offset((channel, universe): ChannelInUniverse, offset: u32) -> ChannelInUniverse {
    let absolute = usize::from(channel) + offset as usize;
    let universe_size = usize::from(MAX_CHANNEL);

    ((absolute % universe_size) as ChannelIndex, universe + absolute / universe_size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::fixture_type::{Function, ModeCondition, Relation};
    use common::attribute_value::AttributeValue::Percent;
    use common::feature_catalog::FunctionKey;

    fn function(name: &str, dmx_range: std::ops::RangeInclusive<u32>, default: u32) -> Function {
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

    fn channel(name: &str, dmx_break: u32, offsets: Vec<u32>, functions: Vec<Function>) -> Channel {
        Channel {
            name: name.into(), geometry_path: vec!["Base".into()], dmx_break, offsets, functions, initial_function: Some(0)
        }
    }

    /// A 16 bit color with a virtual dimmer, and a macro function without dimmer
    fn color_type() -> FixtureType {
        let relation = |kind, follower_function| Relation { master: 1, follower: 0, follower_function, kind };

        FixtureType {
            name: "N".into(),
            manufacturer: "M".into(),
            mode: "Mode".into(),
            attributes: vec![],
            channels: vec![
                channel("Red", 1, vec![0, 1], vec![function("Red", 0..=999, 0), function("Macro", 1000..=65535, 1000)]),
                channel("Dimmer", 1, vec![], vec![function("Dimmer", 0..=u32::MAX, 7)]),
                channel("Fan", 2, vec![0], vec![function("Fan", 0..=255, 3)]),
            ],
            relations: vec![relation(RelationKind::Multiply, 0), relation(RelationKind::Override, 1)],
        }
    }

    fn set(channel: &str, function: &str, percent: f64) -> HashMap<ChannelKey, FunctionValue> {
        HashMap::from([(
            ChannelKey { geometry_path: vec!["Base".into()], name: channel.into() },
            FunctionValue {
                function: FunctionKey { logical_channel: "L".into(), name: function.into() }, value: Percent(percent)
            },
        )])
    }

    #[test]
    fn addresses_depend_on_the_break_and_continue_in_the_next_universe() {
        let starts = BTreeMap::from([(1, (511, 2)), (2, (9, 0))]);
        let addresses: Vec<_> = color_type().plan_channels(0, &starts, &HashMap::new()).into_iter()
            .map(|channel| channel.addresses)
            .collect();

        assert_eq!(addresses, [vec![(511, 2), (0, 3)], vec![], vec![(9, 0)]]);
    }

    #[test]
    fn channels_of_missing_breaks_have_no_output() {
        let channels = color_type().plan_channels(0, &BTreeMap::from([(1, (0, 0))]), &HashMap::new());

        assert!(channels[2].addresses.is_empty());
        assert_eq!(channels[2].default.value, 3);
    }

    #[test]
    fn defaults_and_masters_use_the_indices_of_the_plan() {
        let channels = color_type().plan_channels(10, &BTreeMap::new(), &HashMap::new());

        assert_eq!(channels[0].default, PlannedValue { value: 0, range: 0..=999, masters: vec![11] });
        assert_eq!(channels[1].default, PlannedValue { value: 7, range: 0..=u32::MAX, masters: vec![] });
    }

    #[test]
    fn defaults_stay_the_default_if_a_value_is_set() {
        let channels = color_type().plan_channels(0, &BTreeMap::new(), &set("Red", "Red", 100.0));

        assert_eq!(channels[0].default.value, 0);
    }

    #[test]
    fn defaults_depend_on_the_set_mode() {
        let mut fixture_type = color_type();
        let condition = |dmx_range| Some(ModeCondition { channel: 2, function: None, dmx_range });
        fixture_type.channels[0].functions[0].mode_condition = condition(0..=127);
        fixture_type.channels[0].functions[1].mode_condition = condition(128..=255);

        let channels = fixture_type.plan_channels(0, &BTreeMap::new(), &set("Fan", "Fan", 100.0));

        assert_eq!(channels[0].default, PlannedValue { value: 1000, range: 1000..=65535, masters: vec![] });
    }

    #[test]
    fn layers_only_contain_set_values() {
        let layer = color_type().plan_values(10, &set("Red", "Red", 100.0));

        assert_eq!(layer, HashMap::from([(10, PlannedValue { value: 999, range: 0..=999, masters: vec![11] })]));
        assert!(color_type().plan_values(10, &set("Red", "Unknown", 100.0)).is_empty());
    }

    #[test]
    fn override_relations_have_no_effect() {
        let layer = color_type().plan_values(0, &set("Red", "Macro", 0.0));

        assert_eq!(layer[&0], PlannedValue { value: 1000, range: 1000..=65535, masters: vec![] });
    }
}
