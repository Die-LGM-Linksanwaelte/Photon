use std::sync::Arc;
use common::cli_actions::{CliAction, CliActionResponse};
use common::cli_actions::CliActionResponse::{Ack, FixtureTypeInfo, ValuesBlind, ValuesSuppressed};
use common::fixture::FixtureError;
use crate::cli::text_output::display_names;
use crate::fixture;
use crate::fixture::{fixture_type::FixtureType, ValueState};
use crate::user::User;

/// The result of a successful action on fixtures or values
pub(super) enum Outcome {
    Done,
    /// Values were set or became live, if nobody else prevents it.
    ValuesChanged(ValueState),
    /// The programmer is blind now.
    WentBlind {
        /// The number of values that were live before
        hidden_values: usize,
    },
    FixtureType { fixture_name: String, fixture_type: Arc<FixtureType> },
}

impl From<()> for Outcome {
    fn from(_: ()) -> Self {
        Self::Done
    }
}

impl From<ValueState> for Outcome {
    fn from(state: ValueState) -> Self {
        Self::ValuesChanged(state)
    }
}

/// The structured answer for clients
impl From<Outcome> for CliActionResponse {
    fn from(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Done | Outcome::WentBlind { .. } | Outcome::ValuesChanged(ValueState::Live) => Ack,
            Outcome::ValuesChanged(ValueState::Blind) => ValuesBlind,
            Outcome::ValuesChanged(ValueState::SuppressedBy(users)) => ValuesSuppressed { by: display_names(users) },
            Outcome::FixtureType { fixture_type, .. } => FixtureTypeInfo(fixture_type.to_string()),
        }
    }
}

/// Executes all actions that change fixtures or values, for texts as well as for structured answers.
///
/// Returns `None` if the action is something else.
///
/// # Arguments
///
/// * `user`   - Who has sent the action
/// * `action` - The action to execute
pub(super) fn execute_fixture_action(user: User, action: CliAction) -> Result<Option<Outcome>, FixtureError> {
    let outcome = match action {
        CliAction::FixtureNew(definition) => fixture::define_type(definition)?.into(),
        CliAction::FixtureAdd { name, fixture_type, addresses } => {
            fixture::add_fixture(name, fixture_type, addresses)?.into()
        }
        CliAction::FixtureMove { fixture_name, new_addresses } => {
            fixture::move_fixture(fixture_name, new_addresses)?.into()
        }
        CliAction::FixtureRemove { fixture_name } => fixture::remove_fixture(fixture_name)?.into(),
        CliAction::FixtureAttach { fixture_name, parent_name } => {
            fixture::set_parent(fixture_name, Some(parent_name))?.into()
        }
        CliAction::FixtureDetach { fixture_name } => fixture::set_parent(fixture_name, None)?.into(),
        CliAction::FixtureGetType { fixture_name } => {
            let fixture_type = fixture::get_fixture_type(fixture_name.clone())?;
            Outcome::FixtureType { fixture_name, fixture_type }
        }

        CliAction::FixtureSet { name, attribute, value } => fixture::set_value(user, name, attribute, value)?.into(),
        CliAction::FixtureTake { name, scope } => fixture::take_values(user, name, scope)?.into(),
        CliAction::FixtureClear { name, scope } => fixture::clear_values(user, name, scope)?.into(),
        CliAction::ProgrammerClear => fixture::clear_programmer(user)?.into(),
        CliAction::ProgrammerBlind => Outcome::WentBlind { hidden_values: fixture::go_blind(user)? },
        CliAction::ProgrammerLive => fixture::go_live(user)?.into(),
        CliAction::ProgrammerAdopt { user_name } => fixture::adopt_programmers(user, user_name)?.into(),

        _ => return Ok(None),
    };

    Ok(Some(outcome))
}
