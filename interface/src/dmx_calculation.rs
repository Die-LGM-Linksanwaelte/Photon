use common::dmx_plan::{DmxPlan, OutputUpdate, PlannedValue, ValueLayer};
use common::fixture::{ChannelInUniverse, MAX_CHANNEL};

/// The DMX values of all channels of a universe
type Universe = [u8; MAX_CHANNEL as usize];

/// Everything the kernel has sent so far
#[derive(Default)]
pub struct OutputState {
    plan: DmxPlan,
    layers: Vec<ValueLayer>,
    universe_count: usize,
}

impl OutputState {
    pub fn apply(&mut self, update: OutputUpdate) {
        if let Some(plan) = update.plan {
            // Universes are never removed, because many Art-Net devices would keep their last values forever
            self.universe_count = self.universe_count.max(universe_count(&plan));
            self.plan = plan;
        }
        self.layers = update.layers;
    }

    /// Calculates the DMX output of all universes that have been used so far.
    pub fn calculate_universes(&self) -> Vec<Universe> {
        calculate_universes(&self.plan, &self.layers, self.universe_count)
    }
}

/// # Arguments
///
/// * `plan`           - All channels that exist
/// * `layers`         - The values of all sources. If multiple layers contain the same channel, the last one is used
/// * `universe_count` - The number of universes to calculate, at least as many as the plan uses
fn calculate_universes(plan: &DmxPlan, layers: &[ValueLayer], universe_count: usize) -> Vec<Universe> {
    let values = current_values(plan, layers);
    let mut universes = vec![[0; MAX_CHANNEL as usize]; universe_count];

    for (index, channel) in plan.channels.iter().enumerate() {
        write_value(&mut universes, &channel.addresses, multiplied(index, &values));
    }

    universes
}

fn universe_count(plan: &DmxPlan) -> usize {
    plan.channels.iter()
        .flat_map(|channel| &channel.addresses)
        .map(|(_, universe)| universe + 1)
        .max()
        .unwrap_or(0)
}

/// The values of all channels before they are multiplied, in the order of the plan
fn current_values<'a>(plan: &'a DmxPlan, layers: &'a [ValueLayer]) -> Vec<&'a PlannedValue> {
    plan.channels.iter().enumerate()
        .map(|(index, channel)| layers.iter().rev().find_map(|layer| layer.get(&index)).unwrap_or(&channel.default))
        .collect()
}

/// Multiplies a value with all of its masters, but only inside of the range of its function.
fn multiplied(index: usize, values: &[&PlannedValue]) -> u32 {
    let value = values[index];
    let factor: f64 = all_masters(index, values).into_iter().map(|master| position(values[master])).product();
    let start = *value.range.start();

    start + (f64::from(value.value.saturating_sub(start)) * factor).round() as u32
}

/// The indices of the masters of a channel, including the masters of its masters. Each of them is only contained once,
/// even if it can be reached in multiple ways, or if channels are masters of each other.
fn all_masters(index: usize, values: &[&PlannedValue]) -> Vec<usize> {
    let mut masters = Vec::new();
    let mut remaining: Vec<usize> = values[index].masters.clone();

    while let Some(master) = remaining.pop() {
        if master != index && master < values.len() && !masters.contains(&master) {
            masters.push(master);
            remaining.extend(&values[master].masters);
        }
    }

    masters
}

/// The position of a value in the range of its function, from 0 to 1. A range with a single value counts as 1.
fn position(value: &PlannedValue) -> f64 {
    let (start, end) = (*value.range.start(), *value.range.end());
    if end <= start {
        return 1.0;
    }

    (f64::from(value.value.saturating_sub(start)) / f64::from(end - start)).min(1.0)
}

/// Splits a value into one byte per address, from coarse to fine.
fn write_value(universes: &mut [Universe], addresses: &[ChannelInUniverse], value: u32) {
    for ((channel, universe), byte) in addresses.iter().rev().zip(value.to_le_bytes()) {
        universes[*universe][usize::from(*channel)] = byte;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::dmx_plan::PlannedChannel;
    use std::ops::RangeInclusive;

    fn value(value: u32, range: RangeInclusive<u32>, masters: Vec<usize>) -> PlannedValue {
        PlannedValue { value, range, masters }
    }

    fn channel(addresses: Vec<ChannelInUniverse>, default: PlannedValue) -> PlannedChannel {
        PlannedChannel { addresses, default }
    }

    fn calculate(plan: &DmxPlan, layers: &[ValueLayer]) -> Vec<Universe> {
        let mut state = OutputState::default();
        state.apply(OutputUpdate { plan: Some(plan.clone()), layers: layers.to_vec() });
        state.calculate_universes()
    }

    /// The output of a color on DMX 128 to 255 with a virtual dimmer
    fn dimmed_color(color: u32, dimmer: u32) -> u8 {
        let plan = DmxPlan { channels: vec![
            channel(vec![(0, 0)], value(color, 128..=255, vec![1])),
            channel(vec![], value(dimmer, 0..=u32::MAX, vec![])),
        ]};

        calculate(&plan, &[])[0][0]
    }

    #[test]
    fn values_are_split_into_bytes() {
        let plan = DmxPlan { channels: vec![
            channel(vec![(511, 0), (0, 1)], value(0x1234, 0..=0xFFFF, vec![])),
            channel(vec![(5, 1), (6, 1), (7, 1), (8, 1)], value(0x01020304, 0..=u32::MAX, vec![])),
        ]};
        let universes = calculate(&plan, &[]);

        assert_eq!(universes.len(), 2);
        assert_eq!((universes[0][511], universes[1][0]), (0x12, 0x34));
        assert_eq!(universes[1][5..9], [1, 2, 3, 4]);
    }

    #[test]
    fn multiplied_values_stay_in_the_range_of_their_function() {
        assert_eq!(dimmed_color(255, u32::MAX), 255);
        assert_eq!(dimmed_color(228, u32::MAX / 2), 178);
        assert_eq!(dimmed_color(255, 0), 128);
    }

    #[test]
    fn the_last_layer_is_used_for_each_channel() {
        let plan = DmxPlan {
            channels: (0..3).map(|index| channel(vec![(index, 0)], value(1, 0..=255, vec![]))).collect()
        };
        let layer = |values: &[(usize, u32)]| -> ValueLayer {
            values.iter().map(|(index, set)| (*index, value(*set, 0..=255, vec![]))).collect()
        };

        assert_eq!(calculate(&plan, &[layer(&[(0, 10), (1, 11)]), layer(&[(1, 20)])])[0][..3], [10, 20, 1]);
    }

    #[test]
    fn masters_can_be_set_in_another_layer() {
        let plan = DmxPlan { channels: vec![
            channel(vec![(0, 0)], value(0, 0..=255, vec![1])),
            channel(vec![], value(0, 0..=100, vec![])),
        ]};
        let color = ValueLayer::from([(0, value(200, 0..=255, vec![1]))]);
        let dimmer = ValueLayer::from([(1, value(50, 0..=100, vec![]))]);

        assert_eq!(calculate(&plan, &[color, dimmer])[0][0], 100);
    }

    /// The output of channels with the given values and masters, which all use DMX 0 to 200
    fn output(channels: &[(u32, &[usize])]) -> Vec<u8> {
        let plan = DmxPlan {
            channels: channels.iter().enumerate()
                .map(|(index, (set, masters))| channel(vec![(index as u16, 0)], value(*set, 0..=200, masters.to_vec())))
                .collect()
        };

        calculate(&plan, &[])[0][..channels.len()].to_vec()
    }

    #[test]
    fn masters_of_masters_are_included() {
        assert_eq!(output(&[(200, &[1]), (100, &[2]), (100, &[])]), [50, 50, 100]);
    }

    #[test]
    fn masters_that_are_reached_twice_count_once() {
        assert_eq!(output(&[(200, &[1, 2]), (200, &[2]), (100, &[])]), [100, 100, 100]);
    }

    #[test]
    fn circular_masters_count_once() {
        assert_eq!(output(&[(100, &[1]), (100, &[0]), (100, &[2])]), [50, 50, 100]);
    }

    #[test]
    fn an_empty_plan_has_no_universes() {
        assert!(calculate(&DmxPlan::default(), &[]).is_empty());
    }

    #[test]
    fn unused_universes_are_still_sent_with_zeros() {
        let plan = DmxPlan { channels: vec![channel(vec![(0, 1)], value(9, 0..=255, vec![]))] };
        let mut state = OutputState::default();
        state.apply(OutputUpdate { plan: Some(plan), layers: vec![] });
        assert_eq!(state.calculate_universes()[1][0], 9);

        state.apply(OutputUpdate { plan: Some(DmxPlan::default()), layers: vec![] });
        assert_eq!(state.calculate_universes(), [[0; MAX_CHANNEL as usize]; 2]);
    }

    #[test]
    fn updates_without_plan_keep_the_old_one() {
        let plan = DmxPlan { channels: vec![channel(vec![(0, 0)], value(9, 0..=255, vec![]))] };
        let mut state = OutputState::default();
        state.apply(OutputUpdate { plan: Some(plan), layers: vec![] });
        state.apply(OutputUpdate { plan: None, layers: vec![ValueLayer::from([(0, value(5, 0..=255, vec![]))])] });

        assert_eq!(state.calculate_universes()[0][0], 5);
    }
}
