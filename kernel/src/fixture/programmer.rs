use std::collections::HashMap;
use common::attribute_value::FunctionValue;
use common::feature_catalog::ChannelKey;
use common::helpers::without_duplicates;
use crate::fixture::patch::FixtureId;
use crate::networking::Sessions;
use crate::user::User;

/// The values of a single fixture
pub type ChannelValues = HashMap<ChannelKey, FunctionValue>;

/// The values of multiple fixtures
pub type FixtureValues = HashMap<FixtureId, ChannelValues>;

/// The values of a single user. A channel is never part of both maps.
#[derive(Debug, Default)]
pub struct Programmer {
    /// Have an effect on the output, unless the whole programmer is blind. Nobody else can change these channels while
    /// the user is connected.
    active: FixtureValues,
    /// Have no effect, because somebody else got the channel. They stay suppressed until the user takes the channel or
    /// goes live, even if the channel is free again.
    suppressed: FixtureValues,
    /// Whether the user has disconnected the whole programmer from the output, for example to prepare something.
    is_blind: bool,
}

impl Programmer {
    /// The values that have an effect on the output
    pub fn live(&self) -> Option<&FixtureValues> {
        (!self.is_blind).then_some(&self.active)
    }

    /// All values of a fixture
    pub fn values_of(&self, fixture: FixtureId) -> ChannelValues {
        self.iter().filter(|(id, ..)| *id == fixture)
            .map(|(_, channel, value, _)| (channel.clone(), value.clone()))
            .collect()
    }

    /// All values, and whether they are suppressed
    pub fn iter(&self) -> impl Iterator<Item = (FixtureId, &ChannelKey, &FunctionValue, bool)> {
        [(&self.active, false), (&self.suppressed, true)].into_iter().flat_map(|(fixtures, is_suppressed)| {
            fixtures.iter().flat_map(move |(fixture, values)| {
                values.iter().map(move |(channel, value)| (*fixture, channel, value, is_suppressed))
            })
        })
    }

    fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }

    /// Ends the suppression of all values, for example because a blind programmer competes with nobody.
    fn release_suppressed(&mut self) {
        for (fixture, values) in std::mem::take(&mut self.suppressed) {
            self.active.entry(fixture).or_default().extend(values);
        }
    }

    fn insert_active(&mut self, fixture: FixtureId, channel: ChannelKey, value: FunctionValue) {
        remove_value(&mut self.suppressed, fixture, &channel);
        self.active.entry(fixture).or_default().insert(channel, value);
    }

    fn insert_suppressed(&mut self, fixture: FixtureId, channel: ChannelKey, value: FunctionValue) {
        remove_value(&mut self.active, fixture, &channel);
        self.suppressed.entry(fixture).or_default().insert(channel, value);
    }
}

/// The programmers of all users. A channel is live in at most one of them, so their order doesn't matter.
#[derive(Default)]
pub struct Programmers {
    programmers: HashMap<User, Programmer>,
}

impl Programmers {
    /// The live values of all programmers
    pub fn live_values(&self) -> impl Iterator<Item = &FixtureValues> {
        self.programmers.values().filter_map(Programmer::live)
    }

    /// The live values of everybody except one user, and who has set them
    pub fn live_values_of_others(
        &self, owner: User
    ) -> impl Iterator<Item = (User, FixtureId, &ChannelKey, &FunctionValue)> {
        self.programmers.iter().filter(move |(user, _)| **user != owner).flat_map(|(user, programmer)| {
            programmer.live().into_iter().flatten().flat_map(|(fixture, values)| {
                values.iter().map(|(channel, value)| (*user, *fixture, channel, value))
            })
        })
    }

    pub fn get(&self, owner: User) -> Option<&Programmer> {
        self.programmers.get(&owner)
    }

    /// Whether the values of the programmer have no effect on the output.
    pub fn is_blind(&self, owner: User, sessions: &Sessions) -> bool {
        owner.is_always_blind(sessions) || self.get(owner).is_some_and(|programmer| programmer.is_blind)
    }

    /// The live values of a fixture, no matter who has set them
    pub fn live_values_of(&self, fixture: FixtureId) -> ChannelValues {
        self.live_values().filter_map(|values| values.get(&fixture)).flatten()
            .map(|(channel, value)| (channel.clone(), value.clone()))
            .collect()
    }

    /// All fixtures with live values of multiple users
    pub fn shared_fixtures(&self) -> Vec<FixtureId> {
        let mut users: HashMap<FixtureId, usize> = HashMap::new();
        for (fixture, _) in self.live_values().flatten().filter(|(_, values)| !values.is_empty()) {
            *users.entry(*fixture).or_default() += 1;
        }

        users.into_iter().filter(|(_, count)| *count > 1).map(|(fixture, _)| fixture).collect()
    }

    /// Sets values of a fixture that belong together. All of them are suppressed if another connected user has one of
    /// the channels live, because a part of them would be useless, for example a rotation without its mode.
    ///
    /// Returns the users who suppress values.
    pub fn set(
        &mut self, owner: User, fixture: FixtureId, values: Vec<(ChannelKey, FunctionValue)>, sessions: &Sessions
    ) -> Vec<User> {
        let is_blind = self.is_blind(owner, sessions);
        // The role can also force it
        self.get_or_create(owner).is_blind = is_blind;
        if is_blind {
            self.get_or_create(owner).active.entry(fixture).or_default().extend(values);
            return Vec::new();
        }

        let locked_by = self.users_with_lock(owner, fixture, &values, sessions);
        for (channel, value) in values {
            if !locked_by.is_empty() {
                self.get_or_create(owner).insert_suppressed(fixture, channel, value);
                continue;
            }
            if let Some(disconnected) = self.live_owner(fixture, &channel).filter(|other| *other != owner) {
                self.suppress(disconnected, fixture, &channel);
            }
            self.get_or_create(owner).insert_active(fixture, channel, value);
        }
        locked_by
    }

    /// Removes all values of a programmer. It stays blind if it was blind before.
    pub fn clear(&mut self, owner: User) {
        let programmer = self.get_or_create(owner);
        programmer.active.clear();
        programmer.suppressed.clear();
    }

    /// Removes the values of some channels from a programmer.
    pub fn clear_channels(&mut self, owner: User, fixture: FixtureId, channels: &[ChannelKey]) {
        let programmer = self.get_or_create(owner);
        for channel in channels {
            remove_value(&mut programmer.active, fixture, channel);
            remove_value(&mut programmer.suppressed, fixture, channel);
        }
    }

    /// Removes a programmer because its session has ended.
    pub fn remove(&mut self, owner: User) {
        self.programmers.remove(&owner);
    }

    /// Makes channels live, even if somebody else has them live. The other value becomes suppressed. If the new owner
    /// has no value for a channel, they get the same value, so nothing changes on stage. Blind programmers can't take.
    ///
    /// Returns the users who lost a channel, or `None` if there was nothing to take.
    pub fn take(&mut self, owner: User, fixture: FixtureId, channels: &[ChannelKey]) -> Option<Vec<User>> {
        let mut lost_by = Vec::new();
        let mut has_changed = false;

        for channel in channels {
            let own_value = self.get(owner)
                .and_then(|programmer| programmer.suppressed.get(&fixture)?.get(channel))
                .cloned();
            let other = self.live_owner(fixture, channel).filter(|other| *other != owner);
            let other_value = other.and_then(|other| self.suppress(other, fixture, channel));

            if let Some(value) = own_value.or(other_value) {
                self.get_or_create(owner).insert_active(fixture, channel.clone(), value);
                has_changed = true;
            }
            lost_by.extend(other);
        }

        has_changed.then(|| without_duplicates(lost_by))
    }

    /// Disconnects a programmer from the output. Its channels are free for others then, so nothing is suppressed
    /// anymore.
    ///
    /// Returns the number of values that were live before.
    pub fn go_blind(&mut self, owner: User) -> usize {
        let programmer = self.get_or_create(owner);
        let live_count = programmer.live().map_or(0, |values| values.values().map(HashMap::len).sum());
        programmer.is_blind = true;
        programmer.release_suppressed();

        live_count
    }

    /// Connects a programmer to the output. Values are suppressed if another connected user has the channel live.
    ///
    /// Returns the users who suppress values.
    pub fn go_live(&mut self, owner: User, sessions: &Sessions) -> Vec<User> {
        let programmer = self.get_or_create(owner);
        programmer.is_blind = false;
        programmer.release_suppressed();
        let values = std::mem::take(&mut programmer.active);

        // One after another, so a single locked channel doesn't suppress the whole fixture
        let suppressed_by = values.into_iter()
            .flat_map(|(fixture, values)| values.into_iter().map(move |value| (fixture, value)))
            .flat_map(|(fixture, value)| self.set(owner, fixture, vec![value], sessions));
        without_duplicates(suppressed_by)
    }

    /// Moves the values of users who aren't connected anymore to another programmer. Values that are live stay live,
    /// and all others are suppressed, so nothing changes on stage.
    ///
    /// # Arguments
    ///
    /// * `owner`    - Who gets the values
    /// * `name`     - Only adopts the values of users with this name, or of everybody if it is `None`
    /// * `sessions` - All sessions, to find out who is connected
    ///
    /// Returns whether there were any values.
    pub fn adopt(&mut self, owner: User, name: Option<&str>, sessions: &Sessions) -> bool {
        let abandoned: Vec<_> = self.programmers.keys().copied()
            .filter(|other| *other != owner && !other.is_connected(sessions))
            .filter(|other| name.is_none_or(|name| other.has_name(name, sessions)))
            .collect();

        // A loop, because all of them have to be moved
        let mut has_values = false;
        for other in abandoned {
            has_values |= self.merge(other, owner);
        }
        has_values
    }

    /// Removes the values of a fixture from all programmers.
    pub fn remove_fixture(&mut self, fixture: FixtureId) {
        for programmer in self.programmers.values_mut() {
            programmer.active.remove(&fixture);
            programmer.suppressed.remove(&fixture);
        }
    }

    /// Returns whose programmer a user changes. A single client shares it with the kernel console, so a user who works
    /// alone never competes with themselves.
    pub fn owner_for(&self, user: User, sessions: &Sessions) -> User {
        match user {
            User::Console => self.partner_of_console(sessions).unwrap_or(user),
            User::Session(_) => user,
        }
    }

    /// Moves the values of the kernel console to the client that shares its programmer, for example if the console was
    /// used before the login.
    pub fn merge_console(&mut self, sessions: &Sessions) {
        if let Some(client) = self.partner_of_console(sessions) {
            self.merge(User::Console, client);
        }
    }

    /// The only connected client, unless values of the console would lose or gain their effect on the output
    fn partner_of_console(&self, sessions: &Sessions) -> Option<User> {
        let client = User::single_client(sessions).filter(|client| !client.is_always_blind(sessions))?;
        let is_client_blind = self.get(client).is_some_and(|programmer| programmer.is_blind);

        let can_share = self.get(User::Console).is_none_or(|console| {
            let is_unused = !console.is_blind && console.is_empty();
            is_unused || console.is_blind == is_client_blind
        });
        can_share.then_some(client)
    }

    fn get_or_create(&mut self, owner: User) -> &mut Programmer {
        self.programmers.entry(owner).or_default()
    }

    /// Who has a live value for the channel, connected or not
    pub fn live_owner(&self, fixture: FixtureId, channel: &ChannelKey) -> Option<User> {
        self.programmers.iter()
            .find(|(_, programmer)| {
                programmer.live().and_then(|fixtures| fixtures.get(&fixture)?.get(channel)).is_some()
            })
            .map(|(owner, _)| *owner)
    }

    /// The other connected users who have at least one of the channels live
    fn users_with_lock(
        &self, owner: User, fixture: FixtureId, values: &[(ChannelKey, FunctionValue)], sessions: &Sessions
    ) -> Vec<User> {
        without_duplicates(values.iter()
            .filter_map(|(channel, _)| self.live_owner(fixture, channel))
            .filter(|other| *other != owner && other.is_connected(sessions)))
    }

    /// Returns the value of the channel if it was live.
    pub fn suppress(&mut self, owner: User, fixture: FixtureId, channel: &ChannelKey) -> Option<FunctionValue> {
        let programmer = self.get_or_create(owner);
        let value = remove_value(&mut programmer.active, fixture, channel)?;
        programmer.insert_suppressed(fixture, channel.clone(), value.clone());

        Some(value)
    }

    /// Moves all values to another programmer. If both have a value for a channel, the live one is kept, or
    /// else the one of the new owner.
    ///
    /// Returns whether there were any values.
    fn merge(&mut self, from: User, to: User) -> bool {
        let Some(programmer) = self.programmers.remove(&from) else { return false };
        let new_owner = self.get_or_create(to);

        for (fixture, channel, value, is_suppressed) in programmer.iter() {
            if !programmer.is_blind && !is_suppressed {
                new_owner.insert_active(fixture, channel.clone(), value.clone());
            } else if new_owner.values_of(fixture).contains_key(channel) {
                continue;
            } else if new_owner.is_blind {
                new_owner.insert_active(fixture, channel.clone(), value.clone());
            } else {
                new_owner.insert_suppressed(fixture, channel.clone(), value.clone());
            }
        }

        !programmer.is_empty()
    }
}

fn remove_value(values: &mut FixtureValues, fixture: FixtureId, channel: &ChannelKey) -> Option<FunctionValue> {
    values.get_mut(&fixture)?.remove(channel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::attribute_value::AttributeValue;
    use common::feature_catalog::FunctionKey;
    use common::networking::messages::{SessionID, UserRole};
    use crate::networking::ClientSession;
    use User::Console;

    const ANNA: User = User::Session(1);
    const BEN: User = User::Session(2);
    const FIXTURE: FixtureId = FixtureId(1);

    /// Sessions that are connected
    fn clients(tokens: &[SessionID]) -> Sessions {
        tokens.iter().map(|token| (*token, ClientSession::new_test("Name", UserRole::Programmer, true))).collect()
    }

    fn both() -> Sessions {
        clients(&[1, 2])
    }

    fn key(channel: &str) -> ChannelKey {
        ChannelKey { geometry_path: vec![], name: channel.into() }
    }

    fn set(
        programmers: &mut Programmers, owner: User, channel: &str, percent: f64, sessions: &Sessions
    ) -> Vec<User> {
        let function = FunctionKey { logical_channel: "L".into(), name: "F".into() };
        let value = FunctionValue { function, value: AttributeValue::Percent(percent) };

        programmers.set(owner, FIXTURE, vec![(key(channel), value)], sessions)
    }

    /// Whose programmer the console changes
    fn owner_for_console(programmers: &mut Programmers, sessions: &Sessions) -> User {
        programmers.merge_console(sessions);
        programmers.owner_for(Console, sessions)
    }

    /// The values of a programmer, for example "Pan 1%, Tilt 2% suppressed"
    fn values(programmers: &Programmers, owner: User) -> String {
        let Some(programmer) = programmers.get(owner) else { return String::new() };
        let mut values: Vec<_> = programmer.iter()
            .map(|(_, channel, value, is_suppressed)| {
                let state = if programmer.is_blind { " blind" } else if is_suppressed { " suppressed" } else { "" };
                format!("{} {}{state}", channel.name, value.value)
            })
            .collect();
        values.sort();
        values.join(", ")
    }

    #[test]
    fn used_channels_are_locked_for_others() {
        let mut programmers = Programmers::default();
        assert_eq!(set(&mut programmers, ANNA, "Pan", 1.0, &both()), []);
        assert_eq!(set(&mut programmers, BEN, "Pan", 2.0, &both()), [ANNA]);
        assert_eq!(set(&mut programmers, BEN, "Tilt", 3.0, &both()), []);

        assert_eq!(values(&programmers, ANNA), "Pan 1%");
        assert_eq!(values(&programmers, BEN), "Pan 2% suppressed, Tilt 3%");
    }

    #[test]
    fn values_that_belong_together_are_suppressed_together() {
        let mut programmers = Programmers::default();
        let function = FunctionKey { logical_channel: "L".into(), name: "F".into() };
        let value = FunctionValue { function, value: AttributeValue::Percent(5.0) };
        set(&mut programmers, ANNA, "Mode", 1.0, &both());

        let linked = vec![(key("Rotation"), value.clone()), (key("Mode"), value)];
        assert_eq!(programmers.set(BEN, FIXTURE, linked, &both()), [ANNA]);
        assert_eq!(values(&programmers, BEN), "Mode 5% suppressed, Rotation 5% suppressed");
    }

    #[test]
    fn suppressed_values_only_become_live_on_request() {
        let mut programmers = Programmers::default();
        set(&mut programmers, ANNA, "Pan", 1.0, &both());
        set(&mut programmers, BEN, "Pan", 2.0, &both());
        assert_eq!(programmers.go_live(BEN, &both()), [ANNA]);

        programmers.clear(ANNA);
        assert_eq!(values(&programmers, BEN), "Pan 2% suppressed");
        assert_eq!(programmers.go_live(BEN, &both()), []);
        assert_eq!(values(&programmers, BEN), "Pan 2%");
    }

    #[test]
    fn values_of_disconnected_users_stay_until_somebody_needs_the_channel() {
        let mut programmers = Programmers::default();
        set(&mut programmers, ANNA, "Pan", 1.0, &both());
        set(&mut programmers, ANNA, "Tilt", 1.0, &both());

        assert_eq!(set(&mut programmers, BEN, "Pan", 2.0, &clients(&[2])), []);
        assert_eq!(values(&programmers, ANNA), "Pan 1% suppressed, Tilt 1%");
        assert_eq!(values(&programmers, BEN), "Pan 2%");
        // After reconnecting, the remaining values are locked again
        assert_eq!(set(&mut programmers, BEN, "Tilt", 2.0, &both()), [ANNA]);
    }

    #[test]
    fn taken_channels_are_suppressed_for_the_other_user() {
        let mut programmers = Programmers::default();
        set(&mut programmers, ANNA, "Pan", 1.0, &both());
        set(&mut programmers, ANNA, "Tilt", 1.0, &both());
        set(&mut programmers, BEN, "Pan", 2.0, &both());

        assert_eq!(programmers.take(BEN, FIXTURE, &[key("Pan"), key("Tilt"), key("Zoom")]), Some(vec![ANNA]));
        // Tilt keeps its value on stage, because Ben didn't have another one
        assert_eq!(values(&programmers, BEN), "Pan 2%, Tilt 1%");
        assert_eq!(values(&programmers, ANNA), "Pan 1% suppressed, Tilt 1% suppressed");
        assert_eq!(programmers.take(BEN, FIXTURE, &[key("Pan")]), None);
    }

    #[test]
    fn blind_programmers_have_no_live_values() {
        let mut programmers = Programmers::default();
        set(&mut programmers, ANNA, "Pan", 1.0, &both());
        programmers.go_blind(ANNA);
        set(&mut programmers, ANNA, "Tilt", 2.0, &both());
        assert_eq!(values(&programmers, ANNA), "Pan 1% blind, Tilt 2% blind");

        programmers.clear(ANNA);
        set(&mut programmers, ANNA, "Pan", 3.0, &both());
        assert_eq!(values(&programmers, ANNA), "Pan 3% blind");

        programmers.go_live(ANNA, &both());
        assert_eq!(values(&programmers, ANNA), "Pan 3%");
    }

    #[test]
    fn blind_programmers_lock_nothing() {
        let mut programmers = Programmers::default();
        set(&mut programmers, ANNA, "Pan", 1.0, &both());
        programmers.go_blind(ANNA);
        assert_eq!(set(&mut programmers, BEN, "Pan", 2.0, &both()), []);

        assert_eq!(programmers.go_live(ANNA, &both()), [BEN]);
        assert_eq!(values(&programmers, ANNA), "Pan 1% suppressed");
        programmers.go_blind(ANNA);
        assert_eq!(values(&programmers, ANNA), "Pan 1% blind");
    }

    #[test]
    fn adopted_blind_values_do_not_change_the_output() {
        let mut programmers = Programmers::default();
        programmers.go_blind(ANNA);
        set(&mut programmers, ANNA, "Pan", 1.0, &both());

        assert!(programmers.adopt(BEN, None, &clients(&[2])));
        assert_eq!(values(&programmers, BEN), "Pan 1% suppressed");
    }

    #[test]
    fn the_role_can_force_blind_values() {
        let mut programmers = Programmers::default();
        let clients = HashMap::from([(1, ClientSession::new_test("Anna", UserRole::BlindProgrammer, true))]);
        set(&mut programmers, ANNA, "Pan", 1.0, &clients);

        assert_eq!(values(&programmers, ANNA), "Pan 1% blind");
        assert_eq!(owner_for_console(&mut programmers, &clients), Console);
    }

    #[test]
    fn abandoned_values_can_be_adopted() {
        let mut programmers = Programmers::default();
        set(&mut programmers, ANNA, "Pan", 1.0, &both());
        set(&mut programmers, BEN, "Pan", 2.0, &both());
        set(&mut programmers, BEN, "Tilt", 2.0, &both());

        assert!(!programmers.adopt(BEN, None, &both()));
        assert!(programmers.adopt(BEN, None, &clients(&[2])));
        assert_eq!(values(&programmers, BEN), "Pan 1%, Tilt 2%");
        assert_eq!(values(&programmers, ANNA), "");
    }

    #[test]
    fn single_clients_share_their_programmer_with_the_console() {
        let mut programmers = Programmers::default();
        set(&mut programmers, Console, "Pan", 2.0, &clients(&[]));
        set(&mut programmers, Console, "Tilt", 3.0, &clients(&[]));
        assert_eq!(owner_for_console(&mut programmers, &both()), Console);

        assert_eq!(owner_for_console(&mut programmers, &clients(&[1])), ANNA);
        assert_eq!(values(&programmers, ANNA), "Pan 2%, Tilt 3%");
        assert_eq!(values(&programmers, Console), "");
    }

    #[test]
    fn single_clients_also_share_their_blind_programmer_with_the_console() {
        let mut programmers = Programmers::default();
        programmers.go_blind(ANNA);
        assert_eq!(owner_for_console(&mut programmers, &clients(&[1])), ANNA);

        // Blind values of the console must not become live
        programmers.go_live(ANNA, &clients(&[1]));
        programmers.go_blind(Console);
        set(&mut programmers, Console, "Pan", 1.0, &clients(&[1]));
        assert_eq!(owner_for_console(&mut programmers, &clients(&[1])), Console);

        programmers.go_blind(ANNA);
        assert_eq!(owner_for_console(&mut programmers, &clients(&[1])), ANNA);
        assert_eq!(values(&programmers, ANNA), "Pan 1% blind");
    }

    #[test]
    fn removed_fixtures_have_no_values() {
        let mut programmers = Programmers::default();
        set(&mut programmers, ANNA, "Pan", 1.0, &both());
        set(&mut programmers, BEN, "Pan", 2.0, &both());
        programmers.remove_fixture(FIXTURE);

        assert_eq!(values(&programmers, ANNA) + &values(&programmers, BEN), "");
    }

    #[test]
    fn values_can_be_adopted_by_name() {
        const CARL: User = User::Session(3);
        let mut programmers = Programmers::default();
        set(&mut programmers, ANNA, "Pan", 1.0, &clients(&[1, 2, 3]));
        set(&mut programmers, BEN, "Tilt", 2.0, &clients(&[1, 2, 3]));
        let session = |name, is_connected| ClientSession::new_test(name, UserRole::Programmer, is_connected);
        let sessions = HashMap::from([
            (1, session("Anna", false)), (2, session("Ben", false)), (3, session("Carl", true)),
        ]);

        assert!(!programmers.adopt(CARL, Some("Carl"), &sessions));
        assert!(programmers.adopt(CARL, Some("anna"), &sessions));
        assert_eq!(values(&programmers, CARL), "Pan 1%");
        assert_eq!(values(&programmers, BEN), "Tilt 2%");
    }

    #[test]
    fn single_channels_can_be_cleared() {
        let mut programmers = Programmers::default();
        set(&mut programmers, ANNA, "Pan", 1.0, &both());
        set(&mut programmers, BEN, "Pan", 2.0, &both());
        set(&mut programmers, BEN, "Tilt", 2.0, &both());

        programmers.clear_channels(BEN, FIXTURE, &[key("Pan"), key("Zoom")]);
        assert_eq!(values(&programmers, BEN), "Tilt 2%");
        assert_eq!(values(&programmers, ANNA), "Pan 1%");
    }

    #[test]
    fn going_blind_counts_the_values_that_were_live() {
        let mut programmers = Programmers::default();
        set(&mut programmers, ANNA, "Pan", 1.0, &both());
        set(&mut programmers, BEN, "Pan", 2.0, &both());
        set(&mut programmers, BEN, "Tilt", 2.0, &both());

        assert_eq!(programmers.go_blind(BEN), 1);
        assert_eq!(programmers.go_blind(BEN), 0);
    }
}
