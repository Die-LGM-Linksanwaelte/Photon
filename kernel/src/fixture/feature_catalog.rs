use common::feature_catalog::{
    CatalogAttribute, CatalogChannelSet, CatalogFunction, ChannelKey, FeatureCatalog, FeatureGroup, FunctionKey,
    PhysicalRange
};
use crate::fixture::fixture_type::{Channel, ChannelSet, FixtureType, Function};

/// The usual order of the feature groups on lighting consoles. Unknown groups are displayed after them.
const GROUP_ORDER: [&str; 9] = [
    "Dimmer", "Position", "Gobo", "Color", "Beam", "Focus", "Control", "Shapers", "Video"
];

/// Group for all attributes for which the device doesn't define one.
const NO_GROUP: &str = "Other";

impl From<&FixtureType> for FeatureCatalog {
    /// Describes for clients what the user can control. Functions that do nothing are left out.
    fn from(fixture_type: &FixtureType) -> Self {
        Self {
            name: fixture_type.name.clone(),
            manufacturer: fixture_type.manufacturer.clone(),
            mode: fixture_type.mode.clone(),
            feature_groups: fixture_type.describe_feature_groups(),
        }
    }
}

impl From<&Channel> for ChannelKey {
    fn from(channel: &Channel) -> Self {
        Self { geometry_path: channel.geometry_path.clone(), name: channel.name.clone() }
    }
}

impl From<&Function> for FunctionKey {
    fn from(function: &Function) -> Self {
        Self { logical_channel: function.logical_channel.clone(), name: function.name.clone() }
    }
}

impl From<&Function> for CatalogFunction {
    fn from(function: &Function) -> Self {
        Self {
            key: function.into(),
            physical_range: PhysicalRange::new(function.physical_from, function.physical_to),
            channel_sets: function.channel_sets.iter().map(CatalogChannelSet::from).collect(),
        }
    }
}

impl From<&ChannelSet> for CatalogChannelSet {
    fn from(set: &ChannelSet) -> Self {
        Self {
            name: set.name.clone(),
            physical_range: PhysicalRange::new(set.physical_from, set.physical_to),
        }
    }
}

impl FixtureType {
    fn describe_feature_groups(&self) -> Vec<FeatureGroup> {
        let mut feature_groups = Vec::new();

        for channel in &self.channels {
            for attribute in attributes_of(channel) {
                let group = self.attributes[attribute].feature_group.as_deref().unwrap_or(NO_GROUP);
                find_or_add_group(&mut feature_groups, group).attributes.push(self.describe_attribute(channel, attribute));
            }
        }
        // Keeps the order of the device for all groups with the same position
        feature_groups.sort_by_key(|group| group_position(&group.name));

        feature_groups
    }

    fn describe_attribute(&self, channel: &Channel, index: usize) -> CatalogAttribute {
        let attribute = &self.attributes[index];

        CatalogAttribute {
            name: attribute.name.clone(),
            pretty_name: attribute.pretty_name.clone(),
            unit: attribute.unit,
            channel: channel.into(),
            functions: channel.functions.iter()
                .filter(|function| function.attribute == Some(index))
                .map(CatalogFunction::from)
                .collect(),
        }
    }
}

/// The indices of all attributes of a channel, each of them only once.
fn attributes_of(channel: &Channel) -> Vec<usize> {
    let mut attributes = Vec::new();

    for attribute in channel.functions.iter().filter_map(|function| function.attribute) {
        if !attributes.contains(&attribute) {
            attributes.push(attribute);
        }
    }

    attributes
}

fn find_or_add_group<'a>(groups: &'a mut Vec<FeatureGroup>, name: &str) -> &'a mut FeatureGroup {
    let index = groups.iter().position(|group| group.name == name).unwrap_or_else(|| {
        groups.push(FeatureGroup { name: name.to_string(), attributes: Vec::new() });
        groups.len() - 1
    });

    &mut groups[index]
}

fn group_position(name: &str) -> usize {
    GROUP_ORDER.iter().position(|known| *known == name).unwrap_or(GROUP_ORDER.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::fixture_type::{Attribute, ChannelSet};
    use common::physical_unit::PhysicalUnit;

    fn attribute(name: &str, feature_group: Option<&str>) -> Attribute {
        Attribute {
            name: name.into(),
            pretty_name: format!("Pretty {name}"),
            feature_group: feature_group.map(String::from),
            activation_group: None,
            unit: PhysicalUnit::None,
        }
    }

    fn function(name: &str, attribute: Option<usize>, physical_to: f64) -> Function {
        Function {
            name: name.into(),
            logical_channel: "L".into(),
            attribute,
            dmx_range: 0..=255,
            default: 0,
            physical_from: 0.0,
            physical_to,
            mode_condition: None,
            channel_sets: vec![ChannelSet {
                name: "Set".into(), dmx_range: 0..=9, physical_from: 0.0, physical_to: 0.0
            }],
        }
    }

    fn channel(geometry: &str, name: &str, functions: Vec<Function>) -> Channel {
        Channel {
            name: name.into(),
            geometry_path: vec!["Base".into(), geometry.into()],
            dmx_break: 1,
            offsets: vec![0],
            functions,
            initial_function: Some(0),
        }
    }

    fn catalog(attributes: Vec<Attribute>, channels: Vec<Channel>) -> FeatureCatalog {
        FeatureCatalog::from(&FixtureType {
            name: "N".into(), manufacturer: "M".into(), mode: "Mode".into(), attributes, channels, relations: vec![]
        })
    }

    /// All groups as "group: attribute (geometry) functions"
    fn overview(catalog: &FeatureCatalog) -> Vec<String> {
        catalog.feature_groups.iter()
            .flat_map(|group| group.attributes.iter().map(|attribute| {
                let functions: Vec<_> = attribute.functions.iter().map(|function| function.key.name.as_str()).collect();
                format!(
                    "{}: {} ({}) {}", group.name, attribute.name, attribute.channel.geometry_path.join("."),
                    functions.join(", ")
                )
            }))
            .collect()
    }

    #[test]
    fn groups_are_sorted_and_unknown_ones_come_last() {
        let attributes = vec![
            attribute("A", Some("Lasers")), attribute("B", None), attribute("C", Some("Color")),
            attribute("D", Some("Dimmer")),
        ];
        let functions = (0..4).map(|index| function("F", Some(index), 1.0)).collect();

        assert_eq!(overview(&catalog(attributes, vec![channel("G", "C", functions)])), [
            "Dimmer: D (Base.G) F", "Color: C (Base.G) F", "Lasers: A (Base.G) F", "Other: B (Base.G) F",
        ]);
    }

    #[test]
    fn channels_are_split_into_their_attributes() {
        let attributes = vec![attribute("Gobo1", Some("Gobo")), attribute("Control1", Some("Control"))];
        let functions = vec![
            function("Select", Some(0), 1.0), function("Nothing", None, 1.0), function("Reset", Some(1), 1.0),
            function("Shake", Some(0), 1.0),
        ];

        assert_eq!(overview(&catalog(attributes, vec![channel("Head", "C", functions)])), [
            "Gobo: Gobo1 (Base.Head) Select, Shake", "Control: Control1 (Base.Head) Reset",
        ]);
    }

    #[test]
    fn every_pixel_has_its_own_attribute() {
        let pixel = |name| channel(name, "Red", vec![function("Red", Some(0), 1.0)]);

        assert_eq!(overview(&catalog(vec![attribute("Red", Some("Color"))], vec![pixel("Pixel 1"), pixel("Pixel 2")])), [
            "Color: Red (Base.Pixel 1) Red", "Color: Red (Base.Pixel 2) Red",
        ]);
    }

    #[test]
    fn physical_ranges_without_difference_are_left_out() {
        let functions = vec![function("Pan", Some(0), 540.0), function("Reset", Some(0), 0.0)];
        let catalog = catalog(vec![attribute("A", None)], vec![channel("G", "C", functions)]);
        let functions = &catalog.feature_groups[0].attributes[0].functions;

        assert_eq!(functions[0].physical_range, Some(PhysicalRange { from: 0.0, to: 540.0 }));
        assert_eq!(functions[1].physical_range, None);
        assert_eq!(functions[0].channel_sets, [CatalogChannelSet { name: "Set".into(), physical_range: None }]);
    }
}
