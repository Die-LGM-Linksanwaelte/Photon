use std::collections::HashMap;
use common::attribute_value::FunctionValue;
use common::feature_catalog::ChannelKey;
use common::networking::messages::SessionID;
use crate::fixture::patch::FixtureId;

/// The values of multiple fixtures
pub type FixtureValues = HashMap<FixtureId, HashMap<ChannelKey, FunctionValue>>;

/// Every session has its own programmer. It stays the same if a client reconnects with its token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgrammerOwner {
    /// The kernel console, which has no login
    Console,
    Session(SessionID),
}

/// `None` means the kernel console.
impl From<Option<SessionID>> for ProgrammerOwner {
    fn from(session: Option<SessionID>) -> Self {
        session.map_or(Self::Console, Self::Session)
    }
}

/// The programmers of all sessions. The one that was changed last comes last.
#[derive(Default)]
pub struct Programmers {
    programmers: Vec<(ProgrammerOwner, FixtureValues)>,
}

impl Programmers {
    /// The values of all programmers, in the order in which they override each other
    pub fn iter(&self) -> impl Iterator<Item = &FixtureValues> {
        self.programmers.iter().map(|(_, values)| values)
    }

    /// Returns the values of a programmer to change them, and creates it if necessary.
    pub fn change(&mut self, owner: ProgrammerOwner) -> &mut FixtureValues {
        let values = self.take(&owner);
        self.programmers.push((owner, values));

        &mut self.programmers.last_mut().expect("It was just added").1
    }

    pub fn clear(&mut self, owner: &ProgrammerOwner) {
        self.take(owner);
    }

    /// Removes the values of a fixture from all programmers.
    pub fn remove_fixture(&mut self, fixture: FixtureId) {
        for (_, values) in &mut self.programmers {
            values.remove(&fixture);
        }
    }

    /// Finds out which programmer should be used. A single client shares it with the kernel console, so a user who works
    /// alone never competes with themselves. If the console was used before the login, its values are moved to the client.
    ///
    /// # Arguments
    ///
    /// * `owner`          - Who wants to use their programmer
    /// * `single_session` - The session of the client if exactly one is connected
    pub fn resolve_owner(&mut self, owner: ProgrammerOwner, single_session: Option<SessionID>) -> ProgrammerOwner {
        let Some(session) = single_session.map(ProgrammerOwner::Session) else { return owner };

        let console_values = self.take(&ProgrammerOwner::Console);
        if !console_values.is_empty() {
            let session_values = self.change(session);
            for (fixture, values) in console_values {
                let session_values = session_values.entry(fixture).or_default();
                for (channel, value) in values {
                    session_values.entry(channel).or_insert(value);
                }
            }
        }

        if owner == ProgrammerOwner::Console { session } else { owner }
    }

    fn take(&mut self, owner: &ProgrammerOwner) -> FixtureValues {
        self.programmers.iter().position(|(existing, _)| existing == owner)
            .map(|index| self.programmers.remove(index).1)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::attribute_value::AttributeValue;
    use common::feature_catalog::FunctionKey;
    use ProgrammerOwner::Console;

    const FIXTURE: FixtureId = FixtureId(1);

    const ANNA: ProgrammerOwner = ProgrammerOwner::Session(1);
    const BEN: ProgrammerOwner = ProgrammerOwner::Session(2);

    fn set(programmers: &mut Programmers, owner: ProgrammerOwner, channel: &str, percent: f64) {
        let key = ChannelKey { geometry_path: vec![], name: channel.into() };
        let function = FunctionKey { logical_channel: "L".into(), name: "F".into() };
        let value = FunctionValue { function, value: AttributeValue::Percent(percent) };

        programmers.change(owner).entry(FIXTURE).or_default().insert(key, value);
    }

    /// The values of the fixture in all programmers, sorted by channel
    fn values(programmers: &Programmers) -> Vec<Vec<(String, AttributeValue)>> {
        programmers.iter().map(|values| {
            let mut values: Vec<_> = values.get(&FIXTURE).into_iter().flatten()
                .map(|(key, value)| (key.name.clone(), value.value.clone()))
                .collect();
            values.sort_by(|left, right| left.0.cmp(&right.0));
            values
        }).collect()
    }

    fn percent(channel: &str, percent: f64) -> (String, AttributeValue) {
        (channel.into(), AttributeValue::Percent(percent))
    }

    #[test]
    fn sessions_have_separate_programmers_and_the_last_changed_comes_last() {
        let mut programmers = Programmers::default();
        set(&mut programmers, ANNA, "Pan", 1.0);
        set(&mut programmers, BEN, "Pan", 2.0);
        set(&mut programmers, ANNA, "Tilt", 3.0);
        assert_eq!(values(&programmers), [vec![percent("Pan", 2.0)], vec![percent("Pan", 1.0), percent("Tilt", 3.0)]]);

        programmers.clear(&ANNA);
        assert_eq!(values(&programmers), [vec![percent("Pan", 2.0)]]);
    }

    #[test]
    fn single_sessions_share_their_programmer_with_the_console() {
        let mut programmers = Programmers::default();
        set(&mut programmers, ANNA, "Pan", 1.0);
        set(&mut programmers, Console, "Pan", 2.0);
        set(&mut programmers, Console, "Tilt", 3.0);

        assert_eq!(programmers.resolve_owner(Console, Some(1)), ANNA);
        assert_eq!(values(&programmers), [vec![percent("Pan", 1.0), percent("Tilt", 3.0)]]);
    }

    #[test]
    fn the_console_has_its_own_programmer_without_a_single_session() {
        let mut programmers = Programmers::default();
        set(&mut programmers, Console, "Pan", 2.0);

        assert_eq!(programmers.resolve_owner(Console, None), Console);
        assert_eq!(programmers.resolve_owner(ANNA, None), ANNA);
        assert_eq!(values(&programmers).len(), 1);
    }

    #[test]
    fn removed_fixtures_have_no_values() {
        let mut programmers = Programmers::default();
        set(&mut programmers, Console, "Pan", 2.0);
        programmers.remove_fixture(FIXTURE);

        assert_eq!(values(&programmers), [vec![]]);
    }
}
