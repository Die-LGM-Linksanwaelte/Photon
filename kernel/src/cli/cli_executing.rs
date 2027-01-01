use std::cmp::Ordering;
use std::io;
use std::io::Write;
use crate::r_log;
use crate::networking::{announce_shutdown, sessions};
use common::attribute_value::ValueInput;
use common::cli_actions::{format_addresses, CliAction, CliActionResponse};
use common::cli_actions::CliActionResponse::{Ack, FixtureTypeInfo, UnsupportedCommand, ValuesBlind, ValuesSuppressed};
use common::logging::LogLevel;
use common::logging::LogLevel::{Info, UserError, UserSuccess, Warning};
use common::fixture::{ChannelDefinition, FixtureError, FixtureSummary, FixtureType, FixtureTypeSource};
use common::r_debug_log;
use common::gdtf::GdtfDetails;
use common::networking::import_objects::{FileContent, GdtfSource};
use crate::fixture;
use crate::fixture::{fixture_type, ProgrammerEntry, ValueState};
use crate::gdtf;
use crate::user::User;

/// Executes a structured [`CliAction`], returning a tuple containing the resulting [`LogLevel`] and a message string.
///
/// # Arguments
///
/// * `user`       - Who has sent the action
/// * `cli_action` - Reference to the [`CliAction`] to execute
pub(super) fn execute_cli_action(user: User, cli_action: &CliAction) -> (LogLevel, String) {
    let is_kernel = user == User::Console;

    match cli_action {
        CliAction::Help => {
            const HELP_TEXT: &str = include_str!("../../../common/help.txt");
            (UserSuccess, HELP_TEXT.to_string())
        },

        CliAction::FixtureNew(definition) => {
            describe_result(fixture::define_type(definition.clone()), format!("{} created successfully", definition.name))
        },

        CliAction::FixtureAdd { name, fixture_type, addresses } => {
            let result = fixture::add_fixture(name.clone(), fixture_type.clone(), addresses.clone());
            describe_result(result, format!("{name} created successfully"))
        },

        CliAction::FixtureMove { fixture_name, new_addresses } => {
            let result = fixture::move_fixture(fixture_name.clone(), new_addresses.clone());
            describe_result(result, format!("{fixture_name} moved successfully"))
        },

        CliAction::FixtureRemove { fixture_name } => {
            describe_result(fixture::remove_fixture(fixture_name.clone()), format!("{fixture_name} removed successfully"))
        },

        CliAction::FixtureAttach { fixture_name, parent_name } => {
            let result = fixture::set_parent(fixture_name.clone(), Some(parent_name.clone()));
            describe_result(result, format!("{fixture_name} attached to {parent_name}"))
        },

        CliAction::FixtureDetach { fixture_name } => {
            describe_result(fixture::set_parent(fixture_name.clone(), None), format!("{fixture_name} detached"))
        },

        CliAction::FixtureSet { name, attribute, value } => {
            let result = fixture::set_value(user, name.clone(), attribute.clone(), value.clone());
            describe_values(result, format!("{attribute} of {name} set to {value}"))
        },

        CliAction::FixtureTake { name, scope } => {
            let result = fixture::take_values(user, name.clone(), scope.clone());
            describe_result(result, format!("{} taken", describe_scope(name, scope)))
        },

        CliAction::FixtureClear { name, scope } => {
            let result = fixture::clear_values(user, name.clone(), scope.clone());
            describe_result(result, format!("{} cleared", describe_scope(name, scope)))
        },

        CliAction::ProgrammerClear => {
            describe_result(fixture::clear_programmer(user), "Programmer cleared".to_string())
        },

        CliAction::ProgrammerBlind => {
            describe_blind(fixture::go_blind(user))
        },

        CliAction::ProgrammerLive => {
            describe_values(fixture::go_live(user), "Your programmer is live now".to_string())
        },

        CliAction::ProgrammerAdopt { user_name } => {
            let from = user_name.as_ref().map_or("all disconnected users".to_string(), |name| format!("\"{name}\""));
            describe_result(fixture::adopt_programmers(user, user_name.clone()), format!("You have the values of {from} now"))
        },

        CliAction::ProgrammerList => (Info, format_programmer(fixture::list_programmer(user))),

        CliAction::FixtureGetType { fixture_name } => match fixture::get_fixture_type(fixture_name.clone()) {
            Ok(fixture_type) => (Info, describe_type(fixture_name, &fixture_type)),
            Err(e) => (UserError, format!("Error: {e}")),
        },

        CliAction::ListFixtures => {
            list_fixtures()
        },

        CliAction::ImportGdtf { rid_or_path } => {
            if is_kernel {
                import_gdtf(rid_or_path)
            } else {
                (UserError, "Only the kernel console can import by command".to_string())
            }
        },

        CliAction::ListGdtfs => {
            list_gdtfs()
        },

        CliAction::Exit {save_changes} => {
            if !is_kernel {
                (UserError, "Only kernel can exit a session".to_string())
            } else {
                shutdown_kernel(save_changes);
                (Info, "Shutdown aborted".to_string())
                //If the programm exits the previous methode, the shutdown is aborted.
            }

        },

        CliAction::OtherCommands {command} => {
            execute_debug_command(user, command.clone())
        },

        //_ => (Error, "Not yet implemented".to_string())
    }
}

fn describe_result(result: Result<(), FixtureError>, success: String) -> (LogLevel, String) {
    match result {
        Ok(()) => (UserSuccess, success),
        Err(e) => (UserError, format!("Error: {e}")),
    }
}

/// Like [`describe_result`], but also tells the user if their values have no effect.
fn describe_values(result: Result<ValueState, FixtureError>, success: String) -> (LogLevel, String) {
    match result {
        Ok(ValueState::Live) => (UserSuccess, success),
        Ok(ValueState::Blind) => (UserSuccess, format!("{success} (blind)")),
        Ok(ValueState::SuppressedBy(owners)) => {
            (Warning, format!("{success}, but suppressed by {}. Use \"take\" to get the channels",
                              display_names(owners).join(" and ")))
        }
        Err(e) => (UserError, format!("Error: {e}")),
    }
}

/// Warns the user if values have disappeared from the stage.
fn describe_blind(result: Result<usize, FixtureError>) -> (LogLevel, String) {
    match result {
        Ok(0) => (UserSuccess, "Your programmer is blind now".to_string()),
        Ok(count) => {
            (Warning, format!("Your programmer is blind now, so {count} of your values have no effect on stage anymore"))
        }
        Err(e) => (UserError, format!("Error: {e}")),
    }
}

/// For example `Pan of spot1`
fn describe_scope(fixture: &str, scope: &Option<String>) -> String {
    scope.as_ref().map_or(fixture.to_string(), |scope| format!("{scope} of {fixture}"))
}

fn display_names(users: Vec<User>) -> Vec<String> {
    let sessions = sessions();
    users.into_iter().map(|user| user.display_name(&sessions)).collect()
}

/// The name of the type, and all subfixtures if there are any
fn describe_type(fixture: &str, fixture_type: &fixture_type::FixtureType) -> String {
    let description = format!("\"{fixture}\" is a fixture of the type \"{fixture_type}\"");
    if fixture_type.subfixtures.is_empty() {
        return description;
    }

    let mut names: Vec<&str> = fixture_type.subfixtures.iter().map(|subfixture| subfixture.name.as_str()).collect();
    names.sort_by(|left, right| natural_cmp(left, right));
    format!("{description}\nSubfixtures: {}", names.join(", "))
}

/// Lists the values of a programmer, one per line.
fn format_programmer(mut entries: Vec<ProgrammerEntry>) -> String {
    if entries.is_empty() {
        return "Your programmer is empty.".to_string();
    }
    entries.sort_by(|left, right| {
        natural_cmp(&left.fixture, &right.fixture)
            .then_with(|| natural_cmp(&left.attribute, &right.attribute))
    });

    let mut output = "Your programmer:".to_string();
    for entry in entries {
        let state = match entry.state {
            ValueState::Live => "live".to_string(),
            ValueState::Blind => "blind".to_string(),
            ValueState::SuppressedBy(owners) if owners.is_empty() => "suppressed, but the channel is free now".to_string(),
            ValueState::SuppressedBy(owners) => format!("suppressed by {}", display_names(owners).join(" and ")),
        };
        output.push_str(&format!("\n{} {}: {}, {state}", entry.fixture, entry.attribute, entry.value));
    }
    output
}

/// Checks if the given string is a valid debug command and executes it.
/// Returns a tuple containing the resulting [`LogLevel`] and a message string.
///
/// # Arguments
///
/// * `user`    - Who has sent the command
/// * `line`    - The raw debug command string
fn execute_debug_command(user: User, line: String) -> (LogLevel, String) {
    let mut line_iter = line.split_ascii_whitespace();
    //We want to check the arg count, we don't want the command counted
    let arg_count = line_iter.clone().count().saturating_sub(1);
    match line_iter.next() {

        Some("create_debug") if cfg!(all(debug_assertions, not(test))) => {
            let fixture_type_name = "rgb".to_string();
            let channels = ["red", "green", "blue"].into_iter().zip(0..)
                .map(|(attribute, offset)| ChannelDefinition { attribute: attribute.to_string(), offsets: vec![offset] })
                .collect();

            let new_command = CliAction::FixtureNew(FixtureType { name: fixture_type_name.clone(), channels });

            if let (UserError, error) = execute_cli_action(user, &new_command) {
                return (UserError, error);
            }
            for i in 0..50 {
                let add_command = CliAction::FixtureAdd {
                    name: i.to_string(),
                    fixture_type: FixtureTypeSource::Custom(fixture_type_name.clone()),
                    addresses: vec![(i * 3, 0)],
                };

                match execute_cli_action(user, &add_command) {
                    (UserSuccess, _) => continue,
                    x => return x
                }
            }
            (UserSuccess,"Created the debug-fixtures".to_string())
        }

        Some("set_all") if arg_count == 2 && cfg!(all(debug_assertions, not(test))) => {
            let attribute = line_iter.next().unwrap().to_string();
            let value = line_iter.next().unwrap();

            let Ok(percent) = value.trim_end_matches('%').parse() else {
                return (UserError, format!("Error: \"{value}\" is not a valid percentage"));
            };

            for i in 0..50 {
                let set_command = CliAction::FixtureSet {
                    name: i.to_string(),
                    attribute: attribute.clone(),
                    value: ValueInput::Percent(percent),
                };

                match execute_cli_action(user, &set_command) {
                    (UserSuccess, _) => continue,
                    x => return x
                }
            }

            (UserSuccess, format!("Set {attribute} to {percent}% in all debug-fixtures"))
        }

        Some("break") if cfg!(all(debug_assertions, not(test))) => {
            (Info,"Add a breakpoint at this point in the code to check the datastructures".to_string())
        }

        Some(command) => {
            (UserError,format!("Unknown command \"{command}\". Please enter help, to get a list of commands."))
        }

        None => (UserError,"Unknown command. Please enter help, to get a list of commands.".to_string()),
    }
}

/// Executes an implicit CLI action sent from a client, returning a structured [`CliActionResponse`].
///
/// # Arguments
///
/// * `user`       - Who has sent the action
/// * `cli_action` - Reference to the [`CliAction`] to process implicitly
pub(crate) fn execute_implicit_cli_action(user: User, cli_action: &CliAction) -> CliActionResponse {
    match cli_action {
        CliAction::Help => {
            r_debug_log!(Warning, "A Client has sent an implicit Help-Command. Please dont let him do that.");
            UnsupportedCommand
        }

        CliAction::FixtureNew(definition) => respond(fixture::define_type(definition.clone())),

        CliAction::FixtureAdd { name, fixture_type, addresses } => {
            respond(fixture::add_fixture(name.clone(), fixture_type.clone(), addresses.clone()))
        }

        CliAction::FixtureMove { fixture_name, new_addresses } => {
            respond(fixture::move_fixture(fixture_name.clone(), new_addresses.clone()))
        }

        CliAction::FixtureRemove { fixture_name } => respond(fixture::remove_fixture(fixture_name.clone())),

        CliAction::FixtureAttach { fixture_name, parent_name } => {
            respond(fixture::set_parent(fixture_name.clone(), Some(parent_name.clone())))
        }

        CliAction::FixtureDetach { fixture_name } => respond(fixture::set_parent(fixture_name.clone(), None)),

        CliAction::FixtureSet { name, attribute, value } => {
            respond_values(fixture::set_value(user, name.clone(), attribute.clone(), value.clone()))
        }

        CliAction::FixtureTake { name, scope } => {
            respond(fixture::take_values(user, name.clone(), scope.clone()))
        }

        CliAction::FixtureClear { name, scope } => {
            respond(fixture::clear_values(user, name.clone(), scope.clone()))
        }

        CliAction::ProgrammerBlind => respond(fixture::go_blind(user).map(|_| ())),
        CliAction::ProgrammerLive => respond_values(fixture::go_live(user)),
        CliAction::ProgrammerAdopt { user_name } => respond(fixture::adopt_programmers(user, user_name.clone())),

        CliAction::ProgrammerList => {
            r_debug_log!(Warning, "A client has sent an implicit Programmer-Command. It only exists as text.");
            UnsupportedCommand
        }

        CliAction::ProgrammerClear => respond(fixture::clear_programmer(user)),

        CliAction::FixtureGetType { fixture_name } => match fixture::get_fixture_type(fixture_name.clone()) {
            Ok(fixture_type) => FixtureTypeInfo(fixture_type.to_string()),
            Err(e) => respond(Err(e)),
        },

        CliAction::ListFixtures => {
            let fixtures = fixture::list_fixtures();
            if fixtures.is_empty() {
                r_debug_log!(Info, "A client has sent an implicit ListFixtures-Command. No fixtures registered.");
            } else {
                r_debug_log!(
                    Info,
                    "A client has sent an implicit ListFixtures-Command. Registered fixtures:\n{}",
                    format_fixture_table(&fixtures)
                );
            }
            Ack
        }

        CliAction::ImportGdtf {..} | CliAction::ListGdtfs => {
            r_debug_log!(Warning, "A client has sent an implicit GDTF-Command. It should use Import or Fetch instead.");
            UnsupportedCommand
        }

        CliAction::Exit {..} => {
            r_debug_log!(Warning, "{}", "A client has sent an implicit Exit-Command. Only kernel can exit a session");
            UnsupportedCommand
        }

        CliAction::OtherCommands { command } => {
            r_debug_log!(Warning, "A client has sent an implicit Debug-Command : {}. Please dont him do that.", command);
            UnsupportedCommand
        }
    }
}

fn respond(result: Result<(), FixtureError>) -> CliActionResponse {
    match result {
        Ok(()) => Ack,
        Err(e) => {
            r_debug_log!(Warning, "An implicit command threw an (User-)Error: {}", e);
            CliActionResponse::FixtureError(e)
        }
    }
}

fn respond_values(result: Result<ValueState, FixtureError>) -> CliActionResponse {
    match result {
        Ok(ValueState::Live) => Ack,
        Ok(ValueState::Blind) => ValuesBlind,
        Ok(ValueState::SuppressedBy(owners)) => ValuesSuppressed { by: display_names(owners) },
        Err(e) => respond(Err(e)),
    }
}

/// Lists registered fixtures as a table sorted by fixture type and name.
///
/// Returns an informational message when no fixtures are registered.
fn list_fixtures() -> (LogLevel, String) {
    let fixtures = fixture::list_fixtures();
    if fixtures.is_empty() {
        (Info, "No fixtures registered.".to_string())
    } else {
        (
            Info,
            format!("Registered fixtures:\n{}", format_fixture_table(&fixtures)),
        )
    }
}

/// Imports a GDTF from GDTF-Share or from a file on the computer of the kernel. Blocks until it is finished.
///
/// # Arguments
///
/// * `rid_or_path` - The revision ID on GDTF-Share, or the path of a .gdtf file
fn import_gdtf(rid_or_path: &str) -> (LogLevel, String) {
    let source = match rid_or_path.parse::<u64>() {
        Ok(rid) => GdtfSource::GdtfShare { rid },
        Err(_) => match std::fs::read(rid_or_path) {
            Ok(bytes) => GdtfSource::File(FileContent(bytes)),
            Err(e) => return (UserError, format!("Error: Can't read \"{rid_or_path}\": {e}")),
        }
    };

    match gdtf::import_gdtf(source) {
        Ok(details) => (UserSuccess, format_gdtf_details(&details)),
        Err(e) => (UserError, format!("Error: {e}")),
    }
}

fn format_gdtf_details(details: &GdtfDetails) -> String {
    let mut output = format!(
        "Imported {} {}\nModes: {}", details.info.manufacturer, details.info.name, details.modes.join(", ")
    );
    for warning in &details.warnings {
        output.push_str(&format!("\n{}: {}", warning.kind, warning.text));
    }

    output
}

/// Lists all imported GDTFs, one per line.
fn list_gdtfs() -> (LogLevel, String) {
    let gdtfs = gdtf::list_gdtfs();
    if gdtfs.is_empty() {
        return (Info, "No GDTFs imported.".to_string());
    }

    let mut output = "Imported GDTFs:".to_string();
    for (hash, info) in gdtfs {
        let revision = info.revision.map_or("no revision".to_string(), |revision| revision.text);
        let rid = info.rid.map_or(String::new(), |rid| format!(", rid {rid}"));
        output.push_str(&format!("\n{} {} ({revision}{rid}, hash {:.8})", info.manufacturer, info.name, hash.to_string()));
    }

    (Info, output)
}

/// Formats fixtures as an aligned table containing their type, name, and start address.
///
/// Fixture types are sorted lexicographically, while names use natural ordering
/// so numeric portions are compared by value (for example, `2` precedes `19`).
/// Each column is sized to fit its widest value or header.
fn format_fixture_table(fixtures: &[FixtureSummary]) -> String {
    let mut fixtures: Vec<&FixtureSummary> = fixtures.iter().collect();
    fixtures.sort_by(|left, right| {
        left.fixture_type.cmp(&right.fixture_type).then_with(|| natural_cmp(&left.name, &right.name))
    });

    let header = ["Type", "Name", "Address", "Attached to"].map(String::from);
    let rows: Vec<[String; 4]> = std::iter::once(header).chain(fixtures.into_iter().map(|fixture| [
        fixture.fixture_type.clone(),
        fixture.name.clone(),
        format_addresses(&fixture.addresses),
        fixture.parent.clone().unwrap_or_default(),
    ])).collect();
    let widths: [usize; 4] = std::array::from_fn(|column| {
        rows.iter().map(|row| row[column].chars().count()).max().unwrap_or(0)
    });

    let mut lines: Vec<String> = rows.iter().map(|row| format_table_row(row, &widths, ' ')).collect();
    lines.insert(1, format_table_row(&Default::default(), &widths, '-'));
    lines.join("\n")
}

/// Fills every cell up to the width of its column.
fn format_table_row(cells: &[String; 4], widths: &[usize; 4], fill: char) -> String {
    let cells: Vec<String> = cells.iter().zip(widths)
        .map(|(cell, width)| cell.chars().chain(std::iter::repeat(fill)).take(*width).collect())
        .collect();
    cells.join(" | ")
}

/// Compares strings in natural order, treating consecutive ASCII digits as numbers.
///
/// When numeric values are equal, the shorter digit sequence sorts first, so
/// `item2` precedes `item02`.
fn natural_cmp(left: &str, right: &str) -> Ordering {
    let mut left = left.chars().peekable();
    let mut right = right.chars().peekable();

    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (Some(left_char), Some(right_char))
                if left_char.is_ascii_digit() && right_char.is_ascii_digit() =>
            {
                let mut left_digits = String::new();
                while matches!(left.peek(), Some(character) if character.is_ascii_digit()) {
                    if let Some(character) = left.next() {
                        left_digits.push(character);
                    }
                }
                let mut right_digits = String::new();
                while matches!(right.peek(), Some(character) if character.is_ascii_digit()) {
                    if let Some(character) = right.next() {
                        right_digits.push(character);
                    }
                }
                let left_significant = left_digits.trim_start_matches('0');
                let right_significant = right_digits.trim_start_matches('0');

                let numeric_order = left_significant
                    .len()
                    .cmp(&right_significant.len())
                    .then_with(|| left_significant.cmp(right_significant));

                if numeric_order != Ordering::Equal {
                    return numeric_order;
                }

                let leading_zero_order = left_digits.len().cmp(&right_digits.len());
                if leading_zero_order != Ordering::Equal {
                    return leading_zero_order;
                }
            }
            (Some(left_char), Some(right_char)) => {
                let character_order = left_char.cmp(&right_char);
                if character_order != Ordering::Equal {
                    return character_order;
                }
                left.next();
                right.next();
            }
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
        }
    }
}

/// Handles kernel session shutdown procedures, optionally prompting the user to save changes if unspecified.
///
/// # Arguments
///
/// * `save_changes` - Optional boolean flag indicating whether to save changes (`Some(true)` / `Some(false)`) or prompt the user (`None`)
fn shutdown_kernel(save_changes: &Option<bool>) {
    r_log!(Info,"Shutting down Kernel");

    let (should_exit, save_changes) = match save_changes {
        Some(save_changes) => (true, *save_changes),
        None => {
            let stdout = io::stdout();
            let mut handle = stdout.lock();

            write!(handle, "\r\x1B[2K").unwrap();
            write!(handle, "\x1b[33m[System] Do you want to save before exiting?\n\
            (1) Save and exit (Warning: Not yet implemented. Its impossible to save right now)\n\
            (2) Discard and exit\n\
            (0) Cancel\n>\
            \x1b[0m").unwrap();

            handle.flush().unwrap();

            let mut exit_choice = String::new();
            io::stdin().read_line(&mut exit_choice).unwrap();
            match exit_choice.trim() {
                "1" => (true, true),
                "2" => (true, false),
                _ => {
                    writeln!(handle, "\x1b[32m[System] Exit canceled. Resuming kernel...\x1b[0m").unwrap();
                    (false, false)
                }
            }
        }
    };

    if should_exit {
        if save_changes {
            r_log!(Warning, "Couldnt save changes ... not yet implemented");
        } else {
            r_log!(Warning, "Exiting without saving changes");
        }

        announce_shutdown();

        // Let in "lock-que" waiting logging-messages get to their turn, and the TCP have his last Fun.
        std::thread::sleep(std::time::Duration::from_millis(500));

        std::process::exit(0);
    }
}
