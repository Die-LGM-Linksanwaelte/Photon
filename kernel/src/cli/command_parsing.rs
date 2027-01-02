use common::attribute_value::ValueInput;
use common::cli_actions::CliAction;
use common::fixture::{
    ChannelDefinition, ChannelInUniverse, ChannelIndex, FixtureType, FixtureTypeSource, UniverseIndex, MAX_FINE_DEGREES
};
use common::logging::LogLevel;
use common::logging::LogLevel::*;
use crate::cli::cli_executing::execute_cli_action;
use crate::user::User;

/// A part of a command. Quoted parts can contain spaces.
#[derive(Debug, PartialEq)]
struct Word {
    text: String,
    is_quoted: bool,
}

/// Runs a command string by parsing it into a [`CliAction`] and executing it.
///
/// # Arguments
///
/// * `user`    - Who has entered the command
/// * `command` - The raw command string entered by the user
pub fn run_command(user: User, command: &str) -> (LogLevel, String) {
    match parse_cli_string(command) {
        Ok(action) => execute_cli_action(user, action),
        Err(e) => (UserError, e)
    }
}

/// Parses a raw command string into a structured [`CliAction`].
/// See '../help.txt' for a list of available commands.
///
/// # Arguments
///
/// * `command` - The raw string to parse
///
/// # Errors
///
/// Returns an error string if the command is unknown, arguments are missing, or the argument count/types are invalid.
fn parse_cli_string(command: &str) -> Result<CliAction, String> {
    let words = split_words(command)?;
    let texts: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();

    if let Some(action) = parse_patch_command(&texts)? {
        return Ok(action);
    }
    if let Some(action) = parse_programmer_command(&texts, &words)? {
        return Ok(action);
    }
    parse_general_command(&texts)
}

/// Parses the commands that change the fixtures themselves. Returns `None` for all others, and for wrong arguments.
fn parse_patch_command(texts: &[&str]) -> Result<Option<CliAction>, String> {
    Ok(Some(match texts {
        ["new", name, channels @ ..] if !channels.is_empty() && channels.len().is_multiple_of(2) => {
            parse_new_fixture_type(name, channels)?
        }
        ["add", name, fixture_type, address] => {
            new_add_action(name, FixtureTypeSource::Custom(fixture_type.to_string()), &[address])?
        }
        ["add", name, gdtf, mode, addresses @ ..] if !addresses.is_empty() => {
            let fixture_type = FixtureTypeSource::Gdtf { gdtf: gdtf.to_string(), mode: mode.to_string() };
            new_add_action(name, fixture_type, addresses)?
        }
        ["grouping", name] => new_add_action(name, FixtureTypeSource::Grouping, &[])?,
        ["move", name, addresses @ ..] if !addresses.is_empty() => {
            CliAction::FixtureMove { fixture_name: name.to_string(), new_addresses: parse_addresses(addresses)? }
        }
        ["remove", name] => CliAction::FixtureRemove { fixture_name: name.to_string() },
        ["attach", name, parent] => {
            CliAction::FixtureAttach { fixture_name: name.to_string(), parent_name: parent.to_string() }
        }
        ["detach", name] => CliAction::FixtureDetach { fixture_name: name.to_string() },
        ["type", name] => CliAction::FixtureGetType { fixture_name: name.to_string() },
        ["list_fixtures"] => CliAction::ListFixtures,

        _ => return Ok(None),
    }))
}

/// Parses the commands that change values. Returns `None` for all others, and for wrong arguments.
fn parse_programmer_command(texts: &[&str], words: &[Word]) -> Result<Option<CliAction>, String> {
    Ok(Some(match texts {
        ["set", name, attribute, _] => CliAction::FixtureSet {
            name: name.to_string(), attribute: attribute.to_string(), value: parse_value(&words[3])?
        },
        ["set", name, attribute, channel_set, position] if position.ends_with('%') => CliAction::FixtureSet {
            name: name.to_string(),
            attribute: attribute.to_string(),
            value: ValueInput::ChannelSet { name: channel_set.to_string(), position: Some(parse_percent(position)?) },
        },
        ["take", name] => CliAction::FixtureTake { name: name.to_string(), scope: None },
        ["take", name, scope] => CliAction::FixtureTake { name: name.to_string(), scope: Some(scope.to_string()) },
        ["clear"] => CliAction::ProgrammerClear,
        ["clear", name] => CliAction::FixtureClear { name: name.to_string(), scope: None },
        ["clear", name, scope] => CliAction::FixtureClear { name: name.to_string(), scope: Some(scope.to_string()) },
        ["blind"] => CliAction::ProgrammerBlind,
        ["live"] => CliAction::ProgrammerLive,
        ["adopt"] => CliAction::ProgrammerAdopt { user_name: None },
        ["adopt", user_name] => CliAction::ProgrammerAdopt { user_name: Some(user_name.to_string()) },
        ["programmer"] => CliAction::ProgrammerList,

        _ => return Ok(None),
    }))
}

/// Parses everything else, and explains wrong arguments of all commands.
fn parse_general_command(texts: &[&str]) -> Result<CliAction, String> {
    match texts {
        ["help", ..] => Ok(CliAction::Help),
        ["list_gdtfs"] => Ok(CliAction::ListGdtfs),

        // Paths can also contain spaces without quotes
        ["import", "gdtf", path @ ..] if !path.is_empty() => Ok(CliAction::ImportGdtf { rid_or_path: path.join(" ") }),
        ["import", other, _, ..] if *other != "gdtf" => {
            Err(format!("Error: \"{other}\" can't be imported. Use 'gdtf'."))
        }

        ["exit"] => Ok(CliAction::Exit { save_changes: None }),
        ["exit", "save"] => Ok(CliAction::Exit { save_changes: Some(true) }),
        ["exit", "discard"] => Ok(CliAction::Exit { save_changes: Some(false) }),
        ["exit", invalid] => {
            Err(format!("Error: Invalid argument '{invalid}' for exit. Use 'save' or 'discard'."))
        }

        [] => Err("Unknown command. Please enter help, to get a list of commands.".to_string()),
        [command, ..] => match expected_arguments(command) {
            Some(expected) => Err(format!("Error: \"{command}\" {expected}")),
            None => Ok(CliAction::OtherCommands { command: texts.join(" ") }),
        }
    }
}

/// Explains which arguments a command needs. Returns `None` if there is no such command.
fn expected_arguments(command: &str) -> Option<&'static str> {
    Some(match command {
        "new" => "needs a name for the new fixture type, and then a list of attributes with their channels.",
        "add" => "needs a name, a fixture type or a GDTF with its mode, and a start address ([universe].[channel]) as \
            arguments. Names with spaces need quotes.",
        "grouping" => "needs a name as argument. Names with spaces need quotes.",
        "move" => "needs a fixture and a start address ([universe].[channel]) as arguments",
        "remove" | "detach" | "type" => "needs a fixture as argument",
        "attach" => "needs a fixture, and the fixture or grouping it should be attached to, as arguments. Names with \
            spaces need quotes.",
        "set" => "needs a fixture, an attribute, and a value as arguments. Names with spaces need quotes.",
        "take" => "needs a fixture, and optionally an attribute or activation group as arguments. Names with spaces \
            need quotes.",
        "clear" => "needs nothing, a fixture, or a fixture and an attribute or activation group as arguments. Names \
            with spaces need quotes.",
        "adopt" => "accepts at most one user name. Names with spaces need quotes.",
        "blind" | "live" | "programmer" => "has no arguments",
        "import" => "needs a type (gdtf) and a revision ID or a path as arguments",
        "exit" => "accepts at most one optional argument ('save' or 'discard').",
        _ => return None,
    })
}

/// Splits a command at its spaces, except inside of quotes.
///
/// # Errors
///
/// Returns an error string if the last quote isn't closed.
fn split_words(command: &str) -> Result<Vec<Word>, String> {
    let mut words = Vec::new();
    let mut current: Option<Word> = None;
    let mut is_in_quotes = false;

    for character in command.chars() {
        if character == '"' {
            is_in_quotes = !is_in_quotes;
            current.get_or_insert(Word { text: String::new(), is_quoted: true }).is_quoted = true;
        } else if character.is_whitespace() && !is_in_quotes {
            words.extend(current.take());
        } else {
            current.get_or_insert(Word { text: String::new(), is_quoted: false }).text.push(character);
        }
    }

    if is_in_quotes {
        return Err("Error: A quote is not closed".to_string());
    }
    words.extend(current);
    Ok(words)
}

/// Parses pairs of attributes and channels. Fine channels have the suffix `_f`, `_f1`, `_f2` or `_f3`.
///
/// # Errors
///
/// Returns an error string if a channel is no number, or the channels of an attribute aren't in the right order.
fn parse_new_fixture_type(name: &str, arguments: &[&str]) -> Result<CliAction, String> {
    let mut channels: Vec<ChannelDefinition> = Vec::new();

    for [name, offset] in arguments.as_chunks().0 {
        let offset = parse_channel(offset)?;
        match split_fine_degree(name) {
            Some((attribute, fine_degree)) => add_fine_channel(&mut channels, attribute, fine_degree, offset)?,
            None => channels.push(ChannelDefinition { attribute: name.to_string(), offsets: vec![offset] }),
        }
    }

    Ok(CliAction::FixtureNew(FixtureType { name: name.to_string(), channels }))
}

/// Splits `pan_f2` into `pan` and 2. Returns `None` if the name has no such suffix.
fn split_fine_degree(name: &str) -> Option<(&str, usize)> {
    let (attribute, suffix) = name.rsplit_once("_f")?;
    let fine_degree = if suffix.is_empty() { 1 } else { suffix.parse().ok()? };

    Some((attribute, fine_degree))
}

fn add_fine_channel(
    channels: &mut [ChannelDefinition], attribute: &str, fine_degree: usize, offset: ChannelIndex
) -> Result<(), String> {
    let channel = channels.iter_mut().find(|channel| channel.attribute == attribute).ok_or_else(|| format!(
        "Error: Cannot add a fine channel for \"{attribute}\" because the coarse channel is missing! Add it first."
    ))?;

    if !(1..MAX_FINE_DEGREES).contains(&fine_degree) {
        Err(format!("Error: Fine degree {fine_degree} is not possible, only 1 to {}", MAX_FINE_DEGREES - 1))
    } else if fine_degree < channel.offsets.len() {
        Err(format!("Error: Fine degree {fine_degree} of \"{attribute}\" already exists"))
    } else if fine_degree > channel.offsets.len() {
        Err(format!("Error: Fine degree {fine_degree} of \"{attribute}\" is too high, add the lower ones first"))
    } else {
        channel.offsets.push(offset);
        Ok(())
    }
}

fn new_add_action(name: &str, fixture_type: FixtureTypeSource, addresses: &[&str]) -> Result<CliAction, String> {
    Ok(CliAction::FixtureAdd { name: name.to_string(), fixture_type, addresses: parse_addresses(addresses)? })
}

/// Parses percentages, numbers and names of channel sets. Quoted values are always names, because these can also be
/// numbers.
///
/// # Errors
///
/// Returns an error string if a percentage is invalid.
fn parse_value(word: &Word) -> Result<ValueInput, String> {
    let text = &word.text;
    let channel_set = ValueInput::ChannelSet { name: text.clone(), position: None };

    if word.is_quoted {
        return Ok(channel_set);
    }
    if text.strip_suffix('%').is_some_and(|percent| percent.parse::<f64>().is_ok()) {
        return parse_percent(text).map(ValueInput::Percent);
    }

    // Names like "inf" are also valid floats
    Ok(match text.parse::<f64>() {
        Ok(number) if number.is_finite() => ValueInput::Number(number),
        _ => channel_set,
    })
}

/// Parses a percentage with its `%`.
///
/// # Errors
///
/// Returns an error string if it is no number between 0 and 100.
fn parse_percent(text: &str) -> Result<f64, String> {
    text.trim_end_matches('%').parse().ok()
        .filter(|percent| (0.0..=100.0).contains(percent))
        .ok_or_else(|| format!("Error: \"{text}\" must be between 0% and 100%"))
}

/// Parses start addresses formatted as `[universe].[channel]`.
///
/// # Errors
///
/// Returns an error string if the format is missing a dot or if a part is no number.
fn parse_addresses(addresses: &[&str]) -> Result<Vec<ChannelInUniverse>, String> {
    addresses.iter().map(|address| {
        let (universe, channel) = address.split_once('.')
            .ok_or_else(|| format!("Error: Please specify the address \"{address}\" with [universe].[channel]"))?;
        let universe = universe.parse::<UniverseIndex>()
            .map_err(|_| format!("Error: \"{universe}\" is not a valid universe-number"))?;

        Ok((parse_channel(channel)?, universe))
    }).collect()
}

fn parse_channel(channel: &str) -> Result<ChannelIndex, String> {
    channel.parse().map_err(|_| format!("Error: \"{channel}\" is not a valid channel-number"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(command: &str) -> CliAction {
        parse_cli_string(command).unwrap()
    }

    fn assert_error(command: &str, expected: &str) {
        let error = parse_cli_string(command).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }

    #[test]
    fn quotes_keep_spaces() {
        let words: Vec<_> = split_words("  set  \"Spot 1\" Gobo1 \"\" ").unwrap().into_iter()
            .map(|word| (word.text, word.is_quoted))
            .collect();

        assert_eq!(words, [
            ("set".into(), false), ("Spot 1".into(), true), ("Gobo1".into(), false), (String::new(), true)
        ]);
        assert_error("set \"Spot", "not closed");
    }

    #[test]
    fn values_can_be_numbers_percentages_and_names() {
        let set = |name: &str, position| ValueInput::ChannelSet { name: name.into(), position };

        for (value, expected) in [
            ("-45.5", ValueInput::Number(-45.5)),
            ("50%", ValueInput::Percent(50.0)),
            ("Open", set("Open", None)),
            ("inf", set("inf", None)),
            ("\"Gobo 3\"", set("Gobo 3", None)),
            ("\"3\"", set("3", None)),
            ("\"Gobo 3\" 80%", set("Gobo 3", Some(80.0))),
        ] {
            assert_eq!(parse(&format!("set A Pan {value}")), CliAction::FixtureSet {
                name: "A".into(), attribute: "Pan".into(), value: expected
            });
        }
        assert_error("set A Pan 101%", "between 0% and 100%");
        assert_error("set A Gobo1 Open 101%", "between 0% and 100%");
        assert_error("set A Gobo1 Gobo 3", "need quotes");
    }

    #[test]
    fn fixtures_can_use_custom_types_and_gdtfs() {
        assert_eq!(parse("add A par 1.2"), CliAction::FixtureAdd {
            name: "A".into(), fixture_type: FixtureTypeSource::Custom("par".into()), addresses: vec![(2, 1)]
        });
        assert_eq!(parse("add A \"Robin Spot\" \"Mode 1\" 1.2 3.4"), CliAction::FixtureAdd {
            name: "A".into(),
            fixture_type: FixtureTypeSource::Gdtf { gdtf: "Robin Spot".into(), mode: "Mode 1".into() },
            addresses: vec![(2, 1), (4, 3)],
        });
        assert_error("add A par 12", "[universe].[channel]");
        assert_error("add A par", "needs a name");
    }

    #[test]
    fn new_types_can_have_fine_channels() {
        let channel = |attribute: &str, offsets: &[u16]| {
            ChannelDefinition { attribute: attribute.into(), offsets: offsets.to_vec() }
        };

        assert_eq!(parse("new head Pan 0 Pan_f 1 Pan_f2 4 my_fan 2"), CliAction::FixtureNew(FixtureType {
            name: "head".into(), channels: vec![channel("Pan", &[0, 1, 4]), channel("my_fan", &[2])]
        }));
        assert_error("new head Pan_f 0", "coarse channel is missing");
        assert_error("new head Pan 0 Pan_f2 1", "add the lower ones first");
        assert_error("new head Pan 0 Pan_f 1 Pan_f1 2", "already exists");
        assert_error("new head Pan 0 Pan_f4 1", "not possible");
        assert_error("new head Pan x", "not a valid channel-number");
        assert_error("new head Pan", "list of attributes");
    }

    #[test]
    fn import_paths_can_contain_spaces() {
        let expected = CliAction::ImportGdtf { rid_or_path: "/a b.gdtf".into() };

        assert_eq!(parse("import gdtf /a b.gdtf"), expected);
        assert_eq!(parse("import gdtf \"/a b.gdtf\""), expected);
        assert_error("import mvr a", "can't be imported");
        assert_error("import gdtf", "needs a type");
    }

    #[test]
    fn channels_can_be_taken_and_cleared_with_or_without_a_scope() {
                assert_eq!(parse("take A").to_string(), "take A");
        assert_eq!(parse("take A PanTilt").to_string(), "take A PanTilt");
        for command in ["clear", "clear A", "clear A Pan", "adopt", "adopt Anna"] {
            assert_eq!(parse(command).to_string(), command);
        }
        assert_error("adopt Default User", "need quotes");
        assert_error("take", "needs a fixture");
        assert_error("blind A", "no arguments");
    }

    #[test]
    fn fixtures_can_be_attached_to_groupings() {
        assert_eq!(parse("grouping \"Truss 1\""), CliAction::FixtureAdd {
            name: "Truss 1".into(), fixture_type: FixtureTypeSource::Grouping, addresses: vec![]
        });
        assert_eq!(parse("attach A \"Truss 1\""), CliAction::FixtureAttach {
            fixture_name: "A".into(), parent_name: "Truss 1".into()
        });
        assert_eq!(parse("detach A"), CliAction::FixtureDetach { fixture_name: "A".into() });
    }
}
