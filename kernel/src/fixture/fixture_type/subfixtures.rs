use std::collections::{HashMap, HashSet};
use common::feature_catalog::{FixturePart, Subfixture};
use crate::fixture::fixture_type::{Channel, FixtureType};

/// Finds the parts of a fixture type that can be used on their own, and assigns every channel to the innermost one. Like
/// in grandMA3, they only exist if an attribute exists multiple times:
/// - In multiple branches of a geometry, for example pixels: Each of these branches is a subfixture.
/// - In a geometry and in a part of it, for example a dimmer for everything and one on the beam: The part is a subfixture.
///
/// Attributes that exist multiple times on the same geometry can't be separated.
pub fn assign_subfixtures(channels: &mut [Channel]) -> Vec<Subfixture> {
    let mut paths = repeated_branches(channels);
    add_repeated_parts(channels, &mut paths);

    let mut subfixtures = Vec::new();
    let mut indices = HashMap::new();
    for channel in channels {
        // Parents first
        for length in 1..=channel.geometry_path.len() {
            let path = &channel.geometry_path[..length];
            if !paths.contains(path) {
                continue;
            }

            let index = *indices.entry(path.to_vec()).or_insert_with(|| {
                // The names are added as soon as all subfixtures are known
                subfixtures.push(Subfixture { name: String::new(), geometry_path: path.to_vec(), parent: channel.part });
                subfixtures.len() - 1
            });
            channel.part = FixturePart::Subfixture(index);
        }
    }

    add_names(&mut subfixtures);
    subfixtures
}

/// Returns the paths of all geometries that share an attribute with another geometry on the same parent.
fn repeated_branches(channels: &[Channel]) -> HashSet<Vec<String>> {
    let mut branches: HashMap<(&[String], usize), HashSet<&[String]>> = HashMap::new();

    for channel in channels {
        let path = &channel.geometry_path;
        for attribute in channel.attributes() {
            for length in 1..path.len() {
                branches.entry((&path[..length], attribute)).or_default().insert(&path[..=length]);
            }
        }
    }

    branches.into_values()
        .filter(|branches| branches.len() > 1)
        .flatten()
        .map(<[String]>::to_vec)
        .collect()
}

/// Adds the geometries that share an attribute with a geometry above them in the same subfixture.
fn add_repeated_parts(channels: &[Channel], paths: &mut HashSet<Vec<String>>) {
    let used: HashSet<(&[String], usize)> = channels.iter()
        .flat_map(|channel| channel.attributes().into_iter().map(|attribute| (&channel.geometry_path[..], attribute)))
        .collect();
    // From top to bottom, because every new subfixture has an effect on the geometries below it
    let mut sorted: Vec<&Channel> = channels.iter().collect();
    sorted.sort_by_key(|channel| channel.geometry_path.len());

    for channel in sorted {
        let path = &channel.geometry_path;
        let start = (1..=path.len()).rev().find(|length| paths.contains(&path[..*length])).unwrap_or(1);
        let is_repeated = channel.attributes().into_iter()
            .any(|attribute| (start..path.len()).any(|length| used.contains(&(&path[..length], attribute))));

        if is_repeated {
            paths.insert(path.clone());
        }
    }
}

/// Uses the names of the geometries, and also the ones between a subfixture and its parent if they are necessary to
/// distinguish it from others.
fn add_names(subfixtures: &mut [Subfixture]) {
    let mut counts: HashMap<(FixturePart, String), usize> = HashMap::new();
    for subfixture in subfixtures.iter() {
        *counts.entry(short_name(subfixture)).or_default() += 1;
    }

    // Parents come first, so their names already exist
    for index in 0..subfixtures.len() {
        let subfixture = &subfixtures[index];
        let parent = match subfixture.parent {
            FixturePart::Whole => None,
            FixturePart::Subfixture(parent) => Some(&subfixtures[parent]),
        };
        let parent_length = parent.map_or(1, |parent| parent.geometry_path.len());
        let is_unique = counts[&short_name(subfixture)] == 1;
        let start = if is_unique { subfixture.geometry_path.len() - 1 } else { parent_length };

        let names = parent.map(|parent| &parent.name).into_iter().chain(&subfixture.geometry_path[start..]);
        subfixtures[index].name = names.cloned().collect::<Vec<_>>().join(".");
    }
}

/// The parent and the last geometry, regardless of upper and lower case
fn short_name(subfixture: &Subfixture) -> (FixturePart, String) {
    (subfixture.parent, subfixture.geometry_path.last().map(|name| name.to_lowercase()).unwrap_or_default())
}

impl FixtureType {
    /// Prefers exact names, like [`FixtureType::find_attribute`].
    pub fn find_subfixture(&self, name: &str) -> Option<FixturePart> {
        let position = |matches: &dyn Fn(&str) -> bool| {
            self.subfixtures.iter().position(|subfixture| matches(&subfixture.name))
        };

        position(&|subfixture| subfixture == name)
            .or_else(|| position(&|subfixture| subfixture.to_lowercase() == name.to_lowercase()))
            .map(FixturePart::Subfixture)
    }

    /// Returns `None` for the whole fixture.
    pub fn subfixture(&self, part: FixturePart) -> Option<&Subfixture> {
        match part {
            FixturePart::Whole => None,
            FixturePart::Subfixture(index) => Some(&self.subfixtures[index]),
        }
    }

    /// Returns everything that contains a part, from the inside to the whole fixture.
    pub fn parents_of(&self, part: FixturePart) -> impl Iterator<Item = FixturePart> {
        std::iter::successors(Some(part), |current| self.subfixture(*current).map(|subfixture| subfixture.parent)).skip(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::fixture_type::Function;

    /// A channel with a function for each attribute
    fn channel(path: &str, attributes: &[usize]) -> Channel {
        let function = |attribute: &usize| Function {
            name: attribute.to_string(),
            logical_channel: "L".into(),
            attribute: Some(*attribute),
            dmx_range: 0..=255,
            default: 0,
            physical_from: 0.0,
            physical_to: 1.0,
            mode_condition: None,
            channel_sets: vec![],
        };

        Channel {
            name: path.into(),
            geometry_path: path.split('/').map(String::from).collect(),
            part: FixturePart::Whole,
            dmx_break: 1,
            offsets: vec![0],
            functions: attributes.iter().map(function).collect(),
            initial_function: Some(0),
        }
    }

    /// Returns the name of the subfixture of each channel. It is empty for the fixture itself.
    fn assign(channels: &[(&str, &[usize])]) -> Vec<String> {
        let mut channels: Vec<_> = channels.iter().map(|(path, attributes)| channel(path, attributes)).collect();
        let subfixtures = assign_subfixtures(&mut channels);

        channels.iter()
            .map(|channel| match channel.part {
                FixturePart::Whole => String::new(),
                FixturePart::Subfixture(index) => subfixtures[index].name.clone(),
            })
            .collect()
    }

    const PAN: &[usize] = &[0];
    const TILT: &[usize] = &[1];
    const DIMMER: &[usize] = &[2];
    const ZOOM: &[usize] = &[3];

    #[test]
    fn single_attributes_result_in_no_subfixtures() {
        assert_eq!(assign(&[("B/Yoke", PAN), ("B/Yoke/Head", TILT), ("B/Yoke/Head/Beam", DIMMER)]), ["", "", ""]);
        // Two heads without the same attribute, and an attribute that can't be separated
        assert_eq!(assign(&[("B/Yoke1", PAN), ("B/Yoke2", TILT), ("B", ZOOM), ("B", ZOOM)]), ["", "", "", ""]);
    }

    #[test]
    fn subfixtures_start_at_the_topmost_geometry_of_a_branch() {
        let heads: [(&str, &[usize]); 5] = [
            ("B/Yoke1", PAN), ("B/Yoke1/Head/Beam", DIMMER), ("B/Yoke1/Head", ZOOM), ("B/Yoke2", PAN), ("B/Yoke2/Head/Beam", DIMMER)
        ];
        assert_eq!(assign(&heads), ["Yoke1", "Yoke1", "Yoke1", "Yoke2", "Yoke2"]);
    }

    #[test]
    fn shared_attributes_stay_on_the_fixture() {
        let beams = [("B/Yoke", PAN), ("B/Yoke/Head", TILT), ("B/Yoke/Head/P1/Led", DIMMER), ("B/Yoke/Head/P2/Led", DIMMER)];
        assert_eq!(assign(&beams), ["", "", "P1", "P2"]);
    }

    #[test]
    fn parts_with_an_attribute_of_the_whole_fixture_are_subfixtures() {
        let head = [("B", DIMMER), ("B/Yoke", PAN), ("B/Yoke/Head/Beam", ZOOM), ("B/Yoke/Head/Beam", DIMMER)];
        assert_eq!(assign(&head), ["", "", "Beam", "Beam"]);

        let bar = [("B", DIMMER), ("B/P1", DIMMER), ("B/P2", DIMMER), ("B/P2/Led", DIMMER)];
        assert_eq!(assign(&bar), ["", "P1", "P2", "P2.Led"]);
    }

    #[test]
    fn subfixtures_can_contain_others() {
        let nested = [("B/H1/P1", DIMMER), ("B/H1/P2", DIMMER), ("B/H2/P1", DIMMER), ("B/H2", ZOOM)];
        assert_eq!(assign(&nested), ["H1.P1", "H1.P2", "H2", "H2"]);
    }

    #[test]
    fn equal_names_contain_more_geometries() {
        let parts = [("B", &[2, 3][..]), ("B/Left/Led", DIMMER), ("B/Right/Led", ZOOM)];
        assert_eq!(assign(&parts), ["", "Left.Led", "Right.Led"]);
    }
}
