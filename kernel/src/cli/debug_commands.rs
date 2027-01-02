use common::attribute_value::ValueInput;
use common::cli_actions::CliAction;
use common::fixture::{ChannelDefinition, FixtureType, FixtureTypeSource};
use common::logging::LogLevel;
use common::logging::LogLevel::{Info, UserError, UserSuccess};
use crate::cli::cli_executing::execute_cli_action;
use crate::user::User;

/// These commands only exist in debug builds.
const IS_AVAILABLE: bool = cfg!(all(debug_assertions, not(test)));

/// The type of all debug-fixtures
const TYPE_NAME: &str = "rgb";
const FIXTURE_COUNT: u16 = 50;

/// Checks if the given string is a valid debug command and executes it.
/// Returns a tuple containing the resulting [`LogLevel`] and a message string.
///
/// # Arguments
///
/// * `user`    - Who has sent the command
/// * `command` - The raw debug command string
pub(super) fn execute_debug_command(user: User, command: &str) -> (LogLevel, String) {
    let words: Vec<&str> = command.split_ascii_whitespace().collect();

    match words.as_slice() {
        ["create_debug", ..] if IS_AVAILABLE => create_debug_fixtures(user),
        ["set_all", attribute, value] if IS_AVAILABLE => set_debug_fixtures(user, attribute, value),
        ["break", ..] if IS_AVAILABLE => {
            (Info, "Add a breakpoint at this point in the code to check the datastructures".to_string())
        }
        [name, ..] => (UserError, format!("Unknown command \"{name}\". Please enter help, to get a list of commands.")),
        [] => (UserError, "Unknown command. Please enter help, to get a list of commands.".to_string()),
    }
}

fn create_debug_fixtures(user: User) -> (LogLevel, String) {
    let channels = ["red", "green", "blue"].into_iter().zip(0..)
        .map(|(attribute, offset)| ChannelDefinition { attribute: attribute.to_string(), offsets: vec![offset] })
        .collect();
    let define_type = CliAction::FixtureNew(FixtureType { name: TYPE_NAME.to_string(), channels });
    let add_fixtures = (0..FIXTURE_COUNT).map(|index| CliAction::FixtureAdd {
        name: index.to_string(),
        fixture_type: FixtureTypeSource::Custom(TYPE_NAME.to_string()),
        addresses: vec![(index * 3, 0)],
    });

    execute_all(user, std::iter::once(define_type).chain(add_fixtures))
        .unwrap_or((UserSuccess, "Created the debug-fixtures".to_string()))
}

fn set_debug_fixtures(user: User, attribute: &str, value: &str) -> (LogLevel, String) {
    let Ok(percent) = value.trim_end_matches('%').parse() else {
        return (UserError, format!("Error: \"{value}\" is not a valid percentage"));
    };
    let set_values = (0..FIXTURE_COUNT).map(|index| CliAction::FixtureSet {
        name: index.to_string(),
        attribute: attribute.to_string(),
        value: ValueInput::Percent(percent),
    });

    execute_all(user, set_values)
        .unwrap_or_else(|| (UserSuccess, format!("Set {attribute} to {percent}% in all debug-fixtures")))
}

/// Stops at the first action that isn't completely successful and returns its message.
fn execute_all(user: User, mut actions: impl Iterator<Item = CliAction>) -> Option<(LogLevel, String)> {
    actions.find_map(|action| {
        let (level, text) = execute_cli_action(user, action);
        (level != UserSuccess).then_some((level, text))
    })
}
