use std::ops::RangeInclusive;
use common::feature_catalog::FixturePart;
use common::physical_unit::PhysicalUnit;
use gdtf_parser::{ChannelInstance, data_types};
use gdtf_parser::data_types::{DMXRelationType, DmxValue, InitAtVerification, ModeMasterNodePath};
use gdtf_parser::gdtf_xml_scheme::FixtureType as GdtfFixtureType;
use gdtf_parser::gdtf_xml_scheme::dmx_modes::{ChannelFunction, DMXMode, DMXRelation};
use crate::fixture::fixture_type::{
    assign_subfixtures, Attribute, Channel, ChannelSet, FixtureType as PhotonFixtureType, Function, ModeCondition, Relation,
    RelationKind
};

/// Functions with this attribute do nothing
const NO_FEATURE: &str = "NoFeature";

/// Translates a DMX mode of a GDTF into the own model of the kernel.
///
/// # Arguments
///
/// * `gdtf`      - The fixture type of the GDTF file
/// * `mode_name` - The name of the DMX mode
///
/// # Errors
///
/// Returns a message for the user if the mode doesn't exist. All other errors would be a bug in the `gdtf-parser` crate,
/// because it already checks the references inside the GDTF.
pub fn translate_mode(gdtf: &GdtfFixtureType, mode_name: &str) -> Result<PhotonFixtureType, String> {
    let mode = gdtf.mode(mode_name).ok_or_else(|| unknown_mode(gdtf, mode_name))?;
    let mut translator = ModeTranslator { gdtf, instances: gdtf.channels(mode), attributes: Vec::new() };

    let mut channels = translator.translate_channels()?;
    translator.add_mode_conditions(&mut channels)?;
    let subfixtures = assign_subfixtures(&mut channels);

    Ok(PhotonFixtureType {
        name: gdtf.name.clone(),
        manufacturer: gdtf.manufacturer.clone(),
        mode: mode_name.to_string(),
        relations: translator.translate_relations(mode, &channels)?,
        attributes: translator.attributes,
        channels,
        can_have_children: gdtf.can_have_children,
        subfixtures,
    })
}

fn unknown_mode(gdtf: &GdtfFixtureType, mode_name: &str) -> String {
    let modes: Vec<_> = gdtf.dmx_modes.modes.iter().map(|mode| mode.name.to_string()).collect();
    format!("{} has no DMX mode \"{mode_name}\". Available: {}", gdtf.name, modes.join(", "))
}

struct ModeTranslator<'a> {
    gdtf: &'a GdtfFixtureType,
    /// In the same order as the translated channels
    instances: Vec<ChannelInstance<'a>>,
    /// All attributes that were used so far
    attributes: Vec<Attribute>,
}

impl<'a> ModeTranslator<'a> {
    fn translate_channels(&mut self) -> Result<Vec<Channel>, String> {
        let instances = self.instances.clone();
        instances.iter().map(|instance| self.translate_channel(instance)).collect()
    }

    fn translate_channel(&mut self, instance: &ChannelInstance) -> Result<Channel, String> {
        let mut channel = Channel {
            name: instance.channel.name(),
            geometry_path: instance.path.iter().map(|geometry| geometry.name()).collect(),
            part: FixturePart::Whole,
            dmx_break: instance.dmx_break,
            // GDTF starts to count at 1
            offsets: instance.addresses.iter().map(|address| address.saturating_sub(1)).collect(),
            functions: Vec::new(),
            initial_function: None,
        };

        for logical_channel in &instance.channel.logical_channels {
            let name = logical_channel.attribute.to_string();
            for function in &logical_channel.channel_functions {
                channel.functions.push(self.translate_function(function, &name, instance.channel.byte_count())?);
            }
        }

        channel.initial_function = instance.channel.initial_function.value()
            .map(|path| find_function(&channel, &path.names))
            .transpose()?;

        Ok(channel)
    }

    fn translate_function(
        &mut self, function: &ChannelFunction, logical_channel: &str, byte_count: u8
    ) -> Result<Function, String> {
        Ok(Function {
            name: function.name.to_string(),
            logical_channel: logical_channel.to_string(),
            attribute: self.translate_attribute(function),
            dmx_range: dmx_range(&function.dmx_from, &function.dmx_to, byte_count)?,
            default: verified(&function.default)?.to_resolution(byte_count)?,
            physical_from: function.physical_from,
            physical_to: function.physical_to,
            mode_condition: None, // Needs the functions of all channels, see add_mode_conditions
            channel_sets: translate_channel_sets(function, byte_count)?,
        })
    }

    /// Returns the index of the attribute, and adds it if it wasn't used before.
    fn translate_attribute(&mut self, function: &ChannelFunction) -> Option<usize> {
        let attribute = function.attribute.resolve(self.gdtf)?;
        let name = attribute.name.as_str();
        if name == NO_FEATURE {
            return None;
        }

        let known = self.attributes.iter().position(|known| known.name == name);
        Some(known.unwrap_or_else(|| {
            self.attributes.push(Attribute {
                name: name.to_string(),
                pretty_name: attribute.pretty.clone(),
                feature_group: attribute.feature.0.as_ref().and_then(|path| path.names.first().cloned()),
                activation_group: attribute.activation_group.resolve(self.gdtf).map(|group| group.name.to_string()),
                unit: translate_unit(attribute.physical_unit),
            });
            self.attributes.len() - 1
        }))
    }

    fn add_mode_conditions(&self, channels: &mut [Channel]) -> Result<(), String> {
        for (index, instance) in self.instances.iter().enumerate() {
            let functions = instance.channel.logical_channels.iter()
                .flat_map(|logical_channel| &logical_channel.channel_functions);

            for (function_index, function) in functions.enumerate() {
                let condition = self.translate_mode_condition(function, instance, channels)?;
                channels[index].functions[function_index].mode_condition = condition;
            }
        }

        Ok(())
    }

    fn translate_mode_condition(
        &self, function: &ChannelFunction, instance: &ChannelInstance, channels: &[Channel]
    ) -> Result<Option<ModeCondition>, String> {
        let Some(master_name) = function.mode_master.channel_name() else {
            return Ok(None);
        };

        let channel = self.find_master(instance, master_name)?;
        let master_function = match &function.mode_master {
            ModeMasterNodePath::ToChannelFunction(path) => Some(find_function(&channels[channel], &path.names)?),
            _ => None,
        };
        let byte_count = self.instances[channel].channel.byte_count();

        Ok(Some(ModeCondition {
            channel,
            function: master_function,
            dmx_range: dmx_range(verified(&function.mode_from)?, &function.mode_to, byte_count)?,
        }))
    }

    fn translate_relations(&self, mode: &DMXMode, channels: &[Channel]) -> Result<Vec<Relation>, String> {
        let relations = mode.relations.iter().flat_map(|relations| &relations.dmx_channels);
        let mut translated = Vec::new();

        for relation in relations {
            self.translate_relation(relation, channels, &mut translated)?;
        }

        Ok(translated)
    }

    /// Adds one relation for each channel that is affected, for example for all pixels.
    fn translate_relation(
        &self, relation: &DMXRelation, channels: &[Channel], translated: &mut Vec<Relation>
    ) -> Result<(), String> {
        let master_name = relation.master.names.first().ok_or("Relation without master")?;
        let follower_name = relation.follower.names.first().ok_or("Relation without follower")?;

        for (follower, channel) in channels.iter().enumerate().filter(|(_, channel)| channel.name == *follower_name) {
            translated.push(Relation {
                master: self.find_master(&self.instances[follower], master_name)?,
                follower,
                follower_function: find_function(channel, &relation.follower.names)?,
                kind: (&relation.relation_type).into(),
            });
        }

        Ok(())
    }

    /// Returns the index of the channel that the given channel means with this name.
    fn find_master(&self, instance: &ChannelInstance, name: &str) -> Result<usize, String> {
        instance.find_master(name, &self.instances)
            .and_then(|master| self.instances.iter().position(|instance| std::ptr::eq(instance, master)))
            .ok_or_else(|| format!("Master channel \"{name}\" not found"))
    }
}

impl From<&DMXRelationType> for RelationKind {
    fn from(relation_type: &DMXRelationType) -> Self {
        match relation_type {
            DMXRelationType::Multiply => Self::Multiply,
            DMXRelationType::Override => Self::Override,
        }
    }
}

/// Finds a function by its path in the GDTF: channel, logical channel, function
fn find_function(channel: &Channel, path: &[String]) -> Result<usize, String> {
    let index = match path {
        [_, logical_channel, function] => channel.find_function(logical_channel, function),
        _ => None,
    };

    index.ok_or_else(|| format!("Channel function \"{}\" not found", path.join(".")))
}

/// Sets without a name only mark the end of the previous set, so they are left out.
fn translate_channel_sets(function: &ChannelFunction, byte_count: u8) -> Result<Vec<ChannelSet>, String> {
    let named_sets: Vec<_> = function.channel_sets.iter()
        .filter_map(|set| set.name.as_ref().map(|name| (name.to_string(), set)))
        .collect();
    let names = unique_names(named_sets.iter().map(|(name, _)| name.as_str()).collect());

    names.into_iter().zip(named_sets)
        .map(|(name, (_, set))| Ok(ChannelSet {
            name,
            dmx_range: dmx_range(&set.dmx_from, &set.dmx_to, byte_count)?,
            physical_from: *verified(&set.physical_from)?,
            physical_to: *verified(&set.physical_to)?,
        }))
        .collect()
}

/// Numbers repeated names, because the user chooses channel sets by their name: `Open`, `Open (2)`, `Open (3)`
fn unique_names(names: Vec<&str>) -> Vec<String> {
    let mut unique: Vec<String> = Vec::new();

    for (index, name) in names.iter().enumerate() {
        let is_repeated = names[..index].contains(name);
        // Skips numbers that the device already uses itself
        let numbered = (2..).map(|number| format!("{name} ({number})"))
            .find(|numbered| !names.contains(&numbered.as_str()) && !unique.contains(numbered));

        unique.push(numbered.filter(|_| is_repeated).unwrap_or_else(|| name.to_string()));
    }

    unique
}

fn dmx_range(
    from: &DmxValue, to: &InitAtVerification<DmxValue>, byte_count: u8
) -> Result<RangeInclusive<u32>, String> {
    Ok(from.to_resolution(byte_count)?..=verified(to)?.to_resolution(byte_count)?)
}

fn verified<T>(value: &InitAtVerification<T>) -> Result<&T, String> {
    value.value().ok_or_else(|| "A value was not set by the verification".to_string())
}

fn translate_unit(unit: data_types::PhysicalUnit) -> PhysicalUnit {
    use data_types::PhysicalUnit as Gdtf;

    match unit {
        Gdtf::None => PhysicalUnit::None,
        Gdtf::Percent => PhysicalUnit::Percent,
        Gdtf::Length => PhysicalUnit::Length,
        Gdtf::Mass => PhysicalUnit::Mass,
        Gdtf::Time => PhysicalUnit::Time,
        Gdtf::Temperature => PhysicalUnit::Temperature,
        Gdtf::LuminousIntensity => PhysicalUnit::LuminousIntensity,
        Gdtf::Angle => PhysicalUnit::Angle,
        Gdtf::Force => PhysicalUnit::Force,
        Gdtf::Frequency => PhysicalUnit::Frequency,
        Gdtf::Current => PhysicalUnit::Current,
        Gdtf::Voltage => PhysicalUnit::Voltage,
        Gdtf::Power => PhysicalUnit::Power,
        Gdtf::Energy => PhysicalUnit::Energy,
        Gdtf::Area => PhysicalUnit::Area,
        Gdtf::Volume => PhysicalUnit::Volume,
        Gdtf::Speed => PhysicalUnit::Speed,
        Gdtf::Acceleration => PhysicalUnit::Acceleration,
        Gdtf::AngularSpeed => PhysicalUnit::AngularSpeed,
        Gdtf::AngularAccc => PhysicalUnit::AngularAcceleration,
        Gdtf::WaveLength => PhysicalUnit::WaveLength,
        Gdtf::ColorComponent => PhysicalUnit::ColorComponent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gdtf::test_gdtf_from;
    use gdtf_parser::GdtfFile;

    /// Two pixels with a color and a virtual dimmer for both, and a gobo channel that depends on a mode channel
    const DESCRIPTION: &str = r#"<GDTF DataVersion="1.2"><FixtureType Name="Bar" Manufacturer="M" FixtureTypeID="id">
        <AttributeDefinitions>
            <ActivationGroups><ActivationGroup Name="Gobo1Pos"/></ActivationGroups>
            <FeatureGroups>
                <FeatureGroup Name="Gobo" Pretty="Gobo"><Feature Name="Gobo"/></FeatureGroup>
                <FeatureGroup Name="Color" Pretty="Color"><Feature Name="RGB"/></FeatureGroup>
                <FeatureGroup Name="Control" Pretty="Control"><Feature Name="Control"/></FeatureGroup>
            </FeatureGroups>
            <Attributes>
                <Attribute Name="NoFeature" Pretty="NoFeature" Feature="Control.Control"/>
                <Attribute Name="Dimmer" Pretty="Dim" Feature="Control.Control" PhysicalUnit="LuminousIntensity"/>
                <Attribute Name="ColorAdd_R" Pretty="R" Feature="Color.RGB" PhysicalUnit="ColorComponent"/>
                <Attribute Name="Gobo1" Pretty="G1" Feature="Gobo.Gobo"/>
                <Attribute Name="Gobo1Pos" Pretty="G1 Pos" Feature="Gobo.Gobo" PhysicalUnit="Angle"
                    ActivationGroup="Gobo1Pos"/>
                <Attribute Name="Control1" Pretty="Ctrl1" Feature="Control.Control"/>
            </Attributes>
        </AttributeDefinitions>
        <Geometries>
            <Geometry Name="Base">
                <GeometryReference Name="Pixel 1" Geometry="Pixel"><Break DMXBreak="1" DMXOffset="4"/></GeometryReference>
                <GeometryReference Name="Pixel 2" Geometry="Pixel"><Break DMXBreak="1" DMXOffset="5"/></GeometryReference>
            </Geometry>
            <Geometry Name="Pixel"/>
        </Geometries>
        <DMXModes><DMXMode Name="Standard" Geometry="Base">
            <DMXChannels>
                <DMXChannel DMXBreak="1" Offset="1,2" Geometry="Base" InitialFunction="Base_Gobo1.Gobo1.Select">
                    <LogicalChannel Attribute="Gobo1">
                        <ChannelFunction Name="Select" Attribute="Gobo1" DMXFrom="0/1" Default="0/1"
                            ModeMaster="Base_Control1" ModeFrom="0/1" ModeTo="127/1">
                            <ChannelSet Name="Open" DMXFrom="0/1"/>
                            <ChannelSet Name="Star" DMXFrom="10/1"/>
                            <ChannelSet Name="" DMXFrom="20/1"/>
                        </ChannelFunction>
                        <ChannelFunction Name="Rotate" Attribute="Gobo1Pos" DMXFrom="0/1" Default="128/1"
                            PhysicalFrom="90" PhysicalTo="-90"
                            ModeMaster="Base_Control1.Control1.Rotation" ModeFrom="128/1" ModeTo="255/1"/>
                    </LogicalChannel>
                </DMXChannel>
                <DMXChannel DMXBreak="1" Offset="3" Geometry="Base">
                    <LogicalChannel Attribute="Control1">
                        <ChannelFunction Name="Selection" Attribute="NoFeature" DMXFrom="0/1" Default="0/1"/>
                        <ChannelFunction Name="Rotation" Attribute="Control1" DMXFrom="128/1" Default="128/1"/>
                    </LogicalChannel>
                </DMXChannel>
                <DMXChannel DMXBreak="1" Offset="" Geometry="Base">
                    <LogicalChannel Attribute="Dimmer">
                        <ChannelFunction Name="Dimmer" Attribute="Dimmer" DMXFrom="0/1" Default="255/1"/>
                    </LogicalChannel>
                </DMXChannel>
                <DMXChannel DMXBreak="1" Offset="1" Geometry="Pixel">
                    <LogicalChannel Attribute="ColorAdd_R">
                        <ChannelFunction Name="Red" Attribute="ColorAdd_R" DMXFrom="0/1" Default="0/1"/>
                    </LogicalChannel>
                </DMXChannel>
            </DMXChannels>
            <Relations>
                <Relation Name="Dim" Master="Base_Dimmer" Follower="Pixel_ColorAdd_R.ColorAdd_R.Red" Type="Multiply"/>
            </Relations>
        </DMXMode></DMXModes>
    </FixtureType></GDTF>"#;

    fn translate(mode: &str) -> Result<PhotonFixtureType, String> {
        let gdtf = GdtfFile::from_bytes(test_gdtf_from(DESCRIPTION)).unwrap();
        translate_mode(gdtf.fixture_type(), mode)
    }

    fn translated() -> PhotonFixtureType {
        translate("Standard").unwrap()
    }

    #[test]
    fn channels_contain_all_pixels_with_addresses_from_0() {
        let channels: Vec<_> = translated().channels.into_iter()
            .map(|channel| (channel.name, channel.geometry_path.join("."), channel.offsets))
            .collect();

        assert_eq!(channels, [
            ("Base_Gobo1".into(), "Base".into(), vec![0, 1]),
            ("Base_Control1".into(), "Base".into(), vec![2]),
            ("Base_Dimmer".into(), "Base".into(), vec![]),
            ("Pixel_ColorAdd_R".into(), "Base.Pixel 1.Pixel".into(), vec![3]),
            ("Pixel_ColorAdd_R".into(), "Base.Pixel 2.Pixel".into(), vec![4]),
        ]);
    }

    #[test]
    fn functions_use_the_resolution_of_their_channel() {
        let channels = translated().channels;
        let rotate = &channels[0].functions[1];

        assert_eq!((rotate.dmx_range.clone(), rotate.default), (0..=65535, 0x8080));
        assert_eq!((rotate.physical_from, rotate.physical_to), (90.0, -90.0));
        assert_eq!(channels[1].functions[0].dmx_range, 0..=127);
        assert_eq!(channels[2].functions[0].default, u32::MAX);
        assert_eq!(channels[0].initial_function, Some(0));
    }

    #[test]
    fn mode_conditions_refer_to_the_channel_or_its_function() {
        let functions = &translated().channels[0].functions;

        assert_eq!(functions[0].mode_condition, Some(ModeCondition { channel: 1, function: None, dmx_range: 0..=127 }));
        assert_eq!(
            functions[1].mode_condition, Some(ModeCondition { channel: 1, function: Some(1), dmx_range: 128..=255 })
        );
    }

    #[test]
    fn attributes_are_shared_and_no_feature_is_left_out() {
        let fixture_type = translated();
        let names: Vec<_> = fixture_type.attributes.iter().map(|attribute| attribute.name.as_str()).collect();

        assert_eq!(names, ["Gobo1", "Gobo1Pos", "Control1", "Dimmer", "ColorAdd_R"]);
        assert_eq!(fixture_type.attributes[1], Attribute {
            name: "Gobo1Pos".into(),
            pretty_name: "G1 Pos".into(),
            feature_group: Some("Gobo".into()),
            activation_group: Some("Gobo1Pos".into()),
            unit: PhysicalUnit::Angle,
        });
        assert_eq!(fixture_type.channels[1].functions[0].attribute, None);
        assert_eq!(fixture_type.channels[3].functions[0].attribute, Some(4));
        assert_eq!(fixture_type.channels[4].functions[0].attribute, Some(4));
    }

    #[test]
    fn channel_sets_without_name_only_end_the_previous_set() {
        let sets: Vec<_> = translated().channels[0].functions[0].channel_sets.iter()
            .map(|set| (set.name.clone(), set.dmx_range.clone()))
            .collect();

        assert_eq!(sets, [("Open".into(), 0..=0x0A09), ("Star".into(), 0x0A0A..=0x1413)]);
    }

    #[test]
    fn repeated_channel_set_names_are_numbered() {
        assert_eq!(unique_names(vec!["Open", "Star", "Open", "Open"]), ["Open", "Star", "Open (2)", "Open (3)"]);
        assert_eq!(unique_names(vec!["Open", "Open", "Open (2)"]), ["Open", "Open (3)", "Open (2)"]);
    }

    #[test]
    fn relations_exist_for_every_pixel() {
        let relation = |follower| Relation {
            master: 2, follower, follower_function: 0, kind: RelationKind::Multiply
        };

        assert_eq!(translated().relations, [relation(3), relation(4)]);
    }

    #[test]
    fn unknown_modes_cause_an_error() {
        assert_eq!(translate("Extended").unwrap_err(), "Bar has no DMX mode \"Extended\". Available: Standard");
    }

    #[test]
    fn pixels_are_subfixtures() {
        let fixture_type = translated();
        let names: Vec<_> = fixture_type.subfixtures.iter().map(|subfixture| subfixture.name.as_str()).collect();

        assert_eq!(names, ["Pixel 1", "Pixel 2"]);
        assert_eq!(fixture_type.channels[0].part, FixturePart::Whole);
    }
}
