use common::attribute_value::FunctionValue;
use common::feature_catalog::ChannelKey;
use common::programmer_state::{ForeignValue, OwnValue, OwnValueState, ProgrammerMode, ProgrammerState};
use crate::fixture::fixture_command::ValueState;
use crate::fixture::fixture_engine::FixtureEngine;
use crate::fixture::patch::FixtureId;
use crate::networking::Sessions;
use crate::user::User;

impl FixtureEngine {
    /// Describes all current values for the client of a user.
    pub(super) fn programmer_state(&self, owner: User, sessions: &Sessions) -> ProgrammerState {
        ProgrammerState {
            mode: self.programmer_mode(owner, sessions),
            own_values: self.own_value_list(owner, sessions),
            live_values_of_others: self.programmers.live_values_of_others(owner)
                .filter_map(|(user, id, channel, value)| self.foreign_value(user, id, channel, value, sessions))
                .collect(),
        }
    }

    fn programmer_mode(&self, owner: User, sessions: &Sessions) -> ProgrammerMode {
        if owner.is_always_blind(sessions) {
            ProgrammerMode::AlwaysBlind
        } else if self.programmers.is_blind(owner, sessions) {
            ProgrammerMode::Blind
        } else {
            ProgrammerMode::Live
        }
    }

    fn own_value_list(&self, owner: User, sessions: &Sessions) -> Vec<OwnValue> {
        let Some(programmer) = self.programmers.get(owner) else { return Vec::new() };

        programmer.iter()
            .filter_map(|(id, channel, value, is_suppressed)| Some(OwnValue {
                fixture: self.patch.get(id)?.name.clone(),
                channel: channel.clone(),
                value: value.clone(),
                state: self.state_of(programmer, id, channel, is_suppressed).for_client(sessions),
            }))
            .collect()
    }

    fn foreign_value(
        &self, user: User, id: FixtureId, channel: &ChannelKey, value: &FunctionValue, sessions: &Sessions
    ) -> Option<ForeignValue> {
        Some(ForeignValue {
            fixture: self.patch.get(id)?.name.clone(),
            channel: channel.clone(),
            value: value.clone(),
            user: user.display_name(sessions),
            is_locked: user.is_connected(sessions),
        })
    }
}

impl ValueState {
    fn for_client(&self, sessions: &Sessions) -> OwnValueState {
        match self {
            Self::Live => OwnValueState::Live,
            Self::Blind => OwnValueState::Blind,
            // A single channel is only live in one programmer
            Self::SuppressedBy(users) => OwnValueState::Suppressed {
                by: users.first().map(|user| user.display_name(sessions))
            },
        }
    }
}
