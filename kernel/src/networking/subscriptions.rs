use std::sync::{LazyLock, RwLock};
use common::fixture::FixtureSummary;
use common::networking::messages::{TcpServerMessage, SessionID};
use common::networking::subscription_objects::{DMXConfigForClientState, GdtfList, SubscribeTopic, TopicPayload, UpdateMode};
use common::networking::subscription_objects::UpdateMode::*;
use crate::gdtf::list_gdtfs;
use crate::networking::connection_engine::SERVER_STATE;

/// A globally accessible cache that stores the most recent state of all subscribable topics.
/// This buffer serves a dual purpose: it provides immediate data to newly connected subscribers
/// upon request, and it acts as the primary data source for background workers managing
/// continuous-mode or other subscription streams.
struct ContinuousBuffer {
    /// The cached visual representation of the current DMX patch and allocations.
    dmx_config: DMXConfigForClientState,
    /// The basic data of all fixtures.
    fixtures: Vec<FixtureSummary>,
}

impl ContinuousBuffer {
    /// Initializes a new, empty continuous buffer.
    fn new() -> Self {
        Self {
            dmx_config: vec![vec![]],
            fixtures: vec![],
        }
    }
}

/// Thread-safe static instance of the [`ContinuousBuffer`].
static CONTINUOUS_BUFFER: LazyLock<RwLock<ContinuousBuffer>> =
LazyLock::new(|| RwLock::new(ContinuousBuffer::new()));


/// Registers a new topic subscription for a specific client session.
///
/// Upon successful registration, this function immediately fetches the latest known state
/// from the [`CONTINUOUS_BUFFER`] and dispatches it to the client. This guarantees
/// the client interface is instantly populated with valid data.
///
/// # Arguments
///
/// * `token`       - The unique session identifier of the requesting client.
/// * `topic`       - The specific engine state topic the client wishes to monitor.
/// * `update_mode` - The frequency mode (e.g., continuous or on-change) for this subscription.
pub fn add_subscription(token: &SessionID, topic: &SubscribeTopic, update_mode: &UpdateMode) {
    let mut server_state = SERVER_STATE.write().unwrap();
    let user_data = server_state.get_mut(&token);

    if let Some(user_data) = user_data {
        user_data.subscriptions.push((topic.clone(), update_mode.clone()));

        if let Some((sender, _)) = &user_data.active_connection {
            sender.send(
                TcpServerMessage::TopicUpdate { data: current_payload(topic) }
            ).unwrap();
        }
    }
}

/// Removes all subscriptions of a client session to a topic, regardless of their update mode.
///
/// # Arguments
///
/// * `token` - The unique session identifier of the requesting client.
/// * `topic` - The topic the client no longer wants to monitor.
pub fn remove_subscription(token: &SessionID, topic: &SubscribeTopic) {
    if let Some(user_data) = SERVER_STATE.write().unwrap().get_mut(token) {
        user_data.subscriptions.retain(|(subscribed_topic, _)| subscribed_topic != topic);
    }
}

/// Returns the latest known state of a topic.
///
/// # Arguments
///
/// * `topic` - The topic whose data is needed.
pub fn current_payload(topic: &SubscribeTopic) -> TopicPayload {
    match topic {
        SubscribeTopic::DMXConfiguration => {
            TopicPayload::DMXConfiguration(CONTINUOUS_BUFFER.read().unwrap().dmx_config.clone())
        }
        SubscribeTopic::Gdtfs => TopicPayload::Gdtfs(list_gdtfs()),
        SubscribeTopic::Fixtures => TopicPayload::Fixtures(CONTINUOUS_BUFFER.read().unwrap().fixtures.clone()),
    }
}

/// Sends the list of stored GDTFs to all clients actively listening for changes.
///
/// # Arguments
///
/// * `data` - All stored GDTFs.
pub fn on_gdtfs_update(data: GdtfList) {
    send_updates(TopicPayload::Gdtfs(data), OnChange);
}

/// Entry point for engine-side DMX configuration changes.
///
/// When the internal DMX allocation changes, this function updates the global cache
/// and broadcasts the new state to all clients actively listening for changes.
///
/// # Arguments
///
/// * `data` - The newly computed 2D structure of the client-facing DMX configuration.
pub fn on_dmx_config_update(data: DMXConfigForClientState) {

    {
        CONTINUOUS_BUFFER.write().unwrap().dmx_config = data.clone();
    }

    let data = TopicPayload::DMXConfiguration(data);

    send_updates(data, OnChange);
}

/// Updates the cached fixtures and sends them to all clients actively listening for changes.
///
/// # Arguments
///
/// * `data` - The basic data of all fixtures.
pub fn on_fixtures_update(data: Vec<FixtureSummary>) {
    CONTINUOUS_BUFFER.write().unwrap().fixtures = data.clone();

    send_updates(TopicPayload::Fixtures(data), OnChange);
}

//TODO
/// Internal helper function that broadcasts a state payload to all matching client sessions.
///
/// Iterates through the global `SERVER_STATE` and transmits the update to any session
/// that holds an active TCP connection and matches both the topic and the requested update mode.
/// Currently, all Update-Modes are handled as OnChange
///
/// # Arguments
///
/// * `payload`     - The actual data payload to be broadcast.
/// * `update_mode` - The update condition (e.g., `OnChange`) that triggered this broadcast.
fn send_updates(payload: TopicPayload, update_mode: UpdateMode) {
    let server_state = SERVER_STATE.read().unwrap();

    let topic = payload.get_topic();

    let data = TcpServerMessage::TopicUpdate {
        data: payload
    };

    for session in server_state.values() {
        if session.subscriptions.contains(&(topic.clone(), update_mode.clone())) {
            if let Some((ref sender,_)) = session.active_connection {
                sender.send(data.clone()).unwrap();
            }
        }
    }
}
