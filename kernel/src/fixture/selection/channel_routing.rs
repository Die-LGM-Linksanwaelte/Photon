use common::feature_catalog::FixturePart;
use crate::fixture::fixture_type::{Channel, FixtureType};

impl FixtureType {
    /// Finds the channels that are meant if the user chooses an attribute of a fixture or subfixture, like in grandMA3:
    /// 1. Its own channels. Subfixtures inside of it aren't changed then, for example if all pixels have a dimmer too.
    /// 2. The ones of the closest subfixtures inside of it.
    /// 3. The ones of the closest parent, for example the zoom of the whole fixture for a pixel.
    ///
    /// Returns no channels if none of them has the attribute.
    ///
    /// # Arguments
    ///
    /// * `part`       - The whole fixture or one of its subfixtures
    /// * `attribute`  - The index of the attribute
    pub fn channels_of(&self, part: FixturePart, attribute: usize) -> Vec<usize> {
        let has_attribute = |channel: &Channel| channel.functions.iter().any(|function| function.attribute == Some(attribute));
        let candidates: Vec<usize> = (0..self.channels.len())
            .filter(|channel| has_attribute(&self.channels[*channel]))
            .collect();

        let own = self.owned_by(part, &candidates);
        if !own.is_empty() {
            return own;
        }
        let inside = self.closest_inside(part, &candidates);
        if !inside.is_empty() {
            return inside;
        }
        self.parents_of(part)
            .map(|parent| self.owned_by(parent, &candidates))
            .find(|channels| !channels.is_empty())
            .unwrap_or_default()
    }

    /// Returns all channels of a subfixture, including the ones of other subfixtures inside of it.
    pub fn all_channels_of(&self, part: FixturePart) -> Vec<usize> {
        (0..self.channels.len())
            .filter(|channel| {
                let owner = self.channels[*channel].part;
                owner == part || self.parents_of(owner).any(|parent| parent == part)
            })
            .collect()
    }

    fn owned_by(&self, part: FixturePart, channels: &[usize]) -> Vec<usize> {
        channels.iter().copied().filter(|channel| self.channels[*channel].part == part).collect()
    }

    /// Returns the channels inside of a subfixture, except for the ones that are inside of another one of the channels.
    fn closest_inside(&self, part: FixturePart, channels: &[usize]) -> Vec<usize> {
        let owners: Vec<FixturePart> = channels.iter().map(|channel| self.channels[*channel].part).collect();

        channels.iter().copied()
            .filter(|channel| {
                self.parents_of(self.channels[*channel].part)
                    .find(|parent| *parent == part || owners.contains(parent))
                    .is_some_and(|parent| parent == part)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::fixture_type::{assign_subfixtures, Attribute, Function};
    use common::physical_unit::PhysicalUnit;

    const ATTRIBUTES: [&str; 4] = ["Dimmer", "Red", "Zoom", "Focus"];

    fn channel(path: &str, attribute: &str) -> Channel {
        let function = Function {
            name: attribute.into(),
            logical_channel: "L".into(),
            attribute: ATTRIBUTES.iter().position(|name| *name == attribute),
            dmx_range: 0..=255,
            default: 0,
            physical_from: 0.0,
            physical_to: 1.0,
            mode_condition: None,
            channel_sets: vec![],
        };

        Channel {
            name: format!("{path} {attribute}"),
            geometry_path: path.split('/').map(String::from).collect(),
            part: FixturePart::Whole,
            dmx_break: 1,
            offsets: vec![0],
            functions: vec![function],
            initial_function: Some(0),
        }
    }

    /// A bar with two pixels. Only the second one has a focus, and a part with its own dimmer.
    fn bar() -> FixtureType {
        let mut channels = vec![
            channel("B", "Dimmer"), channel("B", "Zoom"),
            channel("B/P1", "Dimmer"), channel("B/P1", "Red"),
            channel("B/P2", "Dimmer"), channel("B/P2/Led", "Red"), channel("B/P2/Led", "Dimmer"), channel("B/P2", "Focus"),
        ];
        let attribute = |name: &str| Attribute {
            name: name.into(),
            pretty_name: name.into(),
            feature_group: None,
            activation_group: None,
            unit: PhysicalUnit::None,
        };

        FixtureType {
            name: "Bar".into(),
            manufacturer: "M".into(),
            mode: "Mode".into(),
            attributes: ATTRIBUTES.map(attribute).into(),
            can_have_children: true,
            subfixtures: assign_subfixtures(&mut channels),
            channels,
            relations: vec![],
        }
    }

    fn route(subfixture: &str, attribute: &str) -> Vec<String> {
        let bar = bar();
        let attribute = ATTRIBUTES.iter().position(|name| *name == attribute).unwrap();
        bar.channels_of(bar.find_subfixture(subfixture).unwrap_or_default(), attribute).into_iter()
            .map(|channel| bar.channels[channel].name.clone())
            .collect()
    }

    #[test]
    fn own_channels_are_preferred() {
        assert_eq!(route("", "Dimmer"), ["B Dimmer"]);
        assert_eq!(route("P2", "Dimmer"), ["B/P2 Dimmer"]);
        assert_eq!(route("p2.led", "Dimmer"), ["B/P2/Led Dimmer"]);
    }

    #[test]
    fn missing_attributes_are_searched_inside() {
        assert_eq!(route("", "Red"), ["B/P1 Red", "B/P2/Led Red"]);
        assert_eq!(route("P2", "Red"), ["B/P2/Led Red"]);

        let mut bar = bar();
        bar.channels.remove(0);
        // The dimmer inside of the second pixel isn't the closest one
        assert_eq!(bar.channels_of(FixturePart::Whole, 0), [1, 3]);
    }

    #[test]
    fn missing_attributes_are_searched_in_the_parents() {
        assert_eq!(route("P2.Led", "Zoom"), ["B Zoom"]);
        assert_eq!(route("P2.Led", "Focus"), ["B/P2 Focus"]);
        // Only another pixel has it
        assert!(route("P1", "Focus").is_empty());
    }

    #[test]
    fn subfixtures_contain_all_channels_inside_of_them() {
        let bar = bar();
        assert_eq!(bar.all_channels_of(FixturePart::Whole).len(), 8);
        assert_eq!(bar.all_channels_of(bar.find_subfixture("P2").unwrap()), [4, 5, 6, 7]);
    }

    #[test]
    fn errors_only_contain_available_attributes() {
        let bar = bar();
        let error = bar.find_attribute(bar.find_subfixture("P1").unwrap(), "Focus").unwrap_err().to_string();
        assert_eq!(error, "There is no attribute \"Focus\". Available: Dimmer, Red, Zoom");
    }
}
