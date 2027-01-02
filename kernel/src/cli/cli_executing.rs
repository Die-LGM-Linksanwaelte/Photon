use std::fs;
use common::cli_actions::{CliAction, CliActionResponse};
use common::cli_actions::CliActionResponse::{Ack, UnsupportedCommand};
use common::logging::LogLevel;
use common::logging::LogLevel::{Info, UserError, UserSuccess, Warning};
use common::networking::import_objects::{FileContent, GdtfSource};
use common::r_debug_log;
use crate::cli::debug_commands::execute_debug_command;
use crate::cli::fixture_actions::execute_fixture_action;
use crate::cli::shutdown::shutdown_kernel;
use crate::cli::text_output::{
    describe_outcome, format_fixtures, format_gdtf_details, format_gdtfs, format_programmer
};
use crate::fixture;
use crate::gdtf;
use crate::user::User;

const HELP_TEXT: &str = include_str!("../../../common/help.txt");

/// Executes a structured [`CliAction`], returning a tuple containing the resulting [`LogLevel`] and a message string.
///
/// # Arguments
///
/// * `user`   - Who has sent the action
/// * `action` - The [`CliAction`] to execute
pub(super) fn execute_cli_action(user: User, action: CliAction) -> (LogLevel, String) {
    match execute_fixture_action(user, action.clone()) {
        Ok(Some(outcome)) => describe_outcome(&action, outcome),
        Ok(None) => execute_other_action(user, action),
        Err(e) => (UserError, format!("Error: {e}")),
    }
}

/// Executes the actions that only exist as text.
fn execute_other_action(user: User, action: CliAction) -> (LogLevel, String) {
    let is_kernel = user == User::Console;

    match action {
        CliAction::Help => (UserSuccess, HELP_TEXT.to_string()),
        CliAction::ProgrammerList => (Info, format_programmer(fixture::list_programmer(user))),
        CliAction::ListFixtures => (Info, format_fixtures(&fixture::list_fixtures())),
        CliAction::ListGdtfs => (Info, format_gdtfs(gdtf::list_gdtfs())),

        CliAction::ImportGdtf { rid_or_path } if is_kernel => import_gdtf(&rid_or_path),
        CliAction::ImportGdtf { .. } => {
            (UserError, "Only the kernel console can import by command".to_string())
        }

        CliAction::Exit { save_changes } if is_kernel => {
            shutdown_kernel(save_changes);
            // Only reached if the user has canceled it
            (Info, "Shutdown aborted".to_string())
        }
        CliAction::Exit { .. } => (UserError, "Only kernel can exit a session".to_string()),

        CliAction::OtherCommands { command } => execute_debug_command(user, &command),
        fixture_action => unreachable!("Already handled by execute_fixture_action: {fixture_action}"),
    }
}

/// Executes an implicit CLI action sent from a client, returning a structured [`CliActionResponse`].
///
/// # Arguments
///
/// * `user`   - Who has sent the action
/// * `action` - The [`CliAction`] to process implicitly
pub(crate) fn execute_implicit_cli_action(user: User, action: CliAction) -> CliActionResponse {
    match execute_fixture_action(user, action.clone()) {
        Ok(Some(outcome)) => outcome.into(),
        Ok(None) if matches!(action, CliAction::ListFixtures) => {
            let fixtures = format_fixtures(&fixture::list_fixtures());
            r_debug_log!(Info, "A client has sent an implicit ListFixtures-Command. {}", fixtures);
            Ack
        }
        Ok(None) => {
            r_debug_log!(Warning, "A client has sent the implicit command \"{}\". It only exists as text.", action);
            UnsupportedCommand
        }
        Err(e) => {
            r_debug_log!(Warning, "An implicit command threw an (User-)Error: {}", e);
            CliActionResponse::FixtureError(e)
        }
    }
}

/// Imports a GDTF from GDTF-Share or from a file on the computer of the kernel. Blocks until it is finished.
///
/// # Arguments
///
/// * `rid_or_path` - The revision ID on GDTF-Share, or the path of a .gdtf file
fn import_gdtf(rid_or_path: &str) -> (LogLevel, String) {
    let source = match rid_or_path.parse() {
        Ok(rid) => GdtfSource::GdtfShare { rid },
        Err(_) => match fs::read(rid_or_path) {
            Ok(bytes) => GdtfSource::File(FileContent(bytes)),
            Err(e) => return (UserError, format!("Error: Can't read \"{rid_or_path}\": {e}")),
        }
    };

    match gdtf::import_gdtf(source) {
        Ok(details) => (UserSuccess, format_gdtf_details(&details)),
        Err(e) => (UserError, format!("Error: {e}")),
    }
}
