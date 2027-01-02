use std::fmt::{Display, Formatter};
use serde::{Deserialize, Serialize};
use crate::attribute_value::ValueInput;
use crate::fixture::{ChannelInUniverse, FixtureError, FixtureType, FixtureTypeSource};

/// Represents the available command-line interface (CLI) actions that can be dispatched.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum CliAction {
    /// Displays help information.
    Help,

    /// Defines a new fixture type for devices without a GDTF.
    FixtureNew(FixtureType),

    /// Creates a fixture.
    FixtureAdd {
        /// Unique name for the fixture.
        name: String,
        fixture_type: FixtureTypeSource,
        /// One start address for each DMX break, in ascending order of the breaks.
        addresses: Vec<ChannelInUniverse>,
    },

    /// Moves an existing fixture to other addresses.
    FixtureMove {
        /// Name of the fixture to move.
        fixture_name: String,
        /// One start address for each DMX break, in ascending order of the breaks.
        new_addresses: Vec<ChannelInUniverse>,
    },

    /// Removes an existing fixture instance.
    FixtureRemove {
        /// Name of the fixture instance to remove.
        fixture_name: String,
    },

    /// Attaches a fixture to another one, for example to a truss. Replaces its previous parent.
    FixtureAttach {
        /// Name of the fixture to attach.
        fixture_name: String,
        /// Name of the fixture that should contain it.
        parent_name: String,
    },

    /// Detaches a fixture from its parent.
    FixtureDetach {
        /// Name of the fixture to detach.
        fixture_name: String,
    },

    /// Sets an attribute of a fixture in the programmer of the user.
    FixtureSet {
        /// Name of the fixture or one of its subfixtures, for example `LedBar1.Pixel 5`.
        name: String,
        /// Name of the attribute, regardless of upper and lower case.
        attribute: String,
        value: ValueInput,
    },

    /// Makes channels live in the programmer of the user, even if somebody else has them live.
    FixtureTake {
        /// Name of the fixture or one of its subfixtures, for example `LedBar1.Pixel 5`.
        name: String,
        /// Name of an attribute or activation group, or `None` for everything.
        scope: Option<String>,
    },

    /// Removes the values of a fixture from the programmer of the user.
    FixtureClear {
        /// Name of the fixture or one of its subfixtures, for example `LedBar1.Pixel 5`.
        name: String,
        /// Name of an attribute or activation group, or `None` for everything.
        scope: Option<String>,
    },

    /// Removes all values from the programmer of the user.
    ProgrammerClear,

    /// Disconnects the programmer of the user from the output, including new values.
    ProgrammerBlind,

    /// Connects the programmer of the user to the output. Channels that somebody else has live stay suppressed.
    ProgrammerLive,

    /// Moves the values of disconnected users to the programmer of the user.
    ProgrammerAdopt {
        /// Only adopts the values of the user with this name, or of everybody if it is `None`.
        user_name: Option<String>,
    },

    /// Lists all values in the programmer of the user.
    ProgrammerList,

    /// Queries the fixture type name for a given fixture instance.
    FixtureGetType {
        /// Name of the fixture instance to query.
        fixture_name: String,
    },

    /// Lists all registered fixtures.
    ListFixtures,

    /// Imports a GDTF file into the kernel.
    ///
    /// **Note:** This command can only be executed within the kernel console, because the path belongs to its computer.
    /// Clients use [`Import`](crate::networking::messages::TcpClientMessage::Import) instead.
    ImportGdtf {
        /// The revision ID on GDTF-Share or the path of a .gdtf file.
        rid_or_path: String,
    },

    /// Lists all GDTFs stored in the kernel.
    ListGdtfs,

    /// Shuts down the application, optionally saving configuration changes.
    ///
    /// **Behavior based on `save_changes`:**
    /// * `Some(false)` – Shuts down immediately without saving changes.
    /// * `Some(true)` – Saves changes and then shuts down.
    /// * `None` – Prompts the user interactively to confirm whether to save changes.
    ///
    /// **Note:** This command can only be executed within the kernel console.
    Exit {
        /// Optional flag indicating whether changes should be saved upon exit.
        save_changes: Option<bool>,
    },

    /// Fallback for custom or unparsed command strings, mainly used for debug-commands
    OtherCommands {
        /// The raw unparsed command string.
        command: String,
    }
}

/// Represents the response returned after the implicit executing of a [`CliAction`].
#[derive(Clone, Serialize, Deserialize, Debug)]
pub enum CliActionResponse {
    /// Acknowledges successful execution without specific data.
    Ack,

    /// The command was successful, but the values have no effect, because the whole programmer of the user is blind.
    ValuesBlind,

    /// The command was successful, but at least some of the values have no effect, because others have the channels
    /// live.
    ValuesSuppressed {
        /// The names of the other users.
        by: Vec<String>,
    },

    /// Returns metadata or type information about a fixture.
    FixtureTypeInfo(String),

    /// Returned when a fixture-related error occurs.
    FixtureError(FixtureError),

    /// Returned when the executed command is unrecognized or not supported via implicit command-executing.
    UnsupportedCommand
}

/// Formats start addresses like the user enters them: `[universe].[channel]`, separated by spaces.
pub fn format_addresses(addresses: &[ChannelInUniverse]) -> String {
    addresses.iter().map(|(channel, universe)| format!("{universe}.{channel}")).collect::<Vec<_>>().join(" ")
}

/// Formats an optional argument with a space in front of it.
fn format_optional(argument: &Option<String>) -> String {
    argument.as_ref().map_or(String::new(), |argument| format!(" {argument}"))
}

impl Display for CliAction {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            CliAction::Help =>
                write!(f, "help"),
            CliAction::FixtureNew(fixture_type) =>
                write!(f, "new {} {:?}", fixture_type.name, fixture_type.channels),
            CliAction::FixtureAdd { name, fixture_type, addresses } =>
                write!(f, "add {} {} {}", name, fixture_type, format_addresses(addresses)),
            CliAction::FixtureMove { fixture_name, new_addresses } =>
                write!(f, "move {} {}", fixture_name, format_addresses(new_addresses)),
            CliAction::FixtureRemove { fixture_name } =>
                write!(f, "remove {}", fixture_name),
            CliAction::FixtureAttach { fixture_name, parent_name } =>
                write!(f, "attach {} {}", fixture_name, parent_name),
            CliAction::FixtureDetach { fixture_name } =>
                write!(f, "detach {}", fixture_name),
            CliAction::FixtureSet { name, attribute, value } =>
                write!(f, "set {} {} {}", name, attribute, value),
            CliAction::FixtureTake { name, scope } =>
                write!(f, "take {}{}", name, format_optional(scope)),
            CliAction::FixtureClear { name, scope } =>
                write!(f, "clear {}{}", name, format_optional(scope)),
            CliAction::ProgrammerClear =>
                write!(f, "clear"),
            CliAction::ProgrammerBlind =>
                write!(f, "blind"),
            CliAction::ProgrammerLive =>
                write!(f, "live"),
            CliAction::ProgrammerAdopt { user_name } =>
                write!(f, "adopt{}", format_optional(user_name)),
            CliAction::ProgrammerList =>
                write!(f, "programmer"),
            CliAction::FixtureGetType {fixture_name} =>
                write!(f, "type {}", fixture_name),
            CliAction::ImportGdtf { rid_or_path } =>
                write!(f, "import gdtf {}", rid_or_path),
            CliAction::ListGdtfs =>
                write!(f, "list_gdtfs"),
            CliAction::Exit {save_changes} =>
                write!(f, "exit {:?}", save_changes),
            CliAction::OtherCommands {command} =>
                write!(f, "{}", command),
            CliAction::ListFixtures =>
                write!(f, "list_fixtures")
        }
    }
}

impl Display for CliActionResponse {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            CliActionResponse::Ack => write!(f, "ack"),
            CliActionResponse::ValuesBlind => write!(f, "ValuesBlind"),
            CliActionResponse::ValuesSuppressed { by } => write!(f, "ValuesSuppressed by {}", by.join(", ")),
            CliActionResponse::FixtureTypeInfo(type_info) => write!(f, "FixtureTypeInfo {}", type_info),
            CliActionResponse::FixtureError(e) => write!(f, "FixtureError: {}", e),
            CliActionResponse::UnsupportedCommand => write!(f, "Unsupported Command"),
        }
    }
}

