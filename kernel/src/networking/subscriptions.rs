use std::sync::{mpsc, LazyLock, RwLock};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Instant;
use common::fixture::FixtureSummary;
use common::networking::messages::{TcpServerMessage, SessionID};
use common::networking::subscription_objects::{DMXConfigForClientState, SubscribeTopic, TopicPayload};
use crate::fixture::get_programmer_state;
use crate::gdtf::list_gdtfs;
use crate::networking::connection_engine::{sessions, SERVER_STATE};
use crate::networking::update_schedule::UpdateSchedule;
use crate::user::User;

/// A globally accessible cache that stores the most recent state of all subscribable topics.
/// It is the data source for the update thread, and for clients that fetch the state once.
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


/// A task for the update thread.
enum UpdateRequest {
    /// A topic has changed, so all of its subscribers need the new state soon.
    Changed(SubscribeTopic),
    /// A new or returning subscriber needs the current state immediately.
    Subscribed(SessionID, SubscribeTopic),
}

/// Sends tasks to the update thread, which starts as soon as it is needed for the first time. A single thread sends all
/// updates, so an old state never arrives after a newer one.
static UPDATE_SENDER: LazyLock<Sender<UpdateRequest>> = LazyLock::new(|| {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || run_updates(receiver));
    sender
});

/// Registers a new topic subscription for a specific client session, which also gets the current state of the topic.
///
/// # Arguments
///
/// * `token` - The unique session identifier of the requesting client.
/// * `topic` - The specific engine state topic the client wishes to monitor.
pub fn add_subscription(token: SessionID, topic: SubscribeTopic) {
    if let Some(session) = SERVER_STATE.write().unwrap().get_mut(&token) {
        session.subscriptions.push(topic);
        request_update(UpdateRequest::Subscribed(token, topic));
    }
}

/// Removes all subscriptions of a client session to a topic.
///
/// # Arguments
///
/// * `token` - The unique session identifier of the requesting client.
/// * `topic` - The topic the client no longer wants to monitor.
pub fn remove_subscription(token: SessionID, topic: SubscribeTopic) {
    if let Some(session) = SERVER_STATE.write().unwrap().get_mut(&token) {
        session.subscriptions.retain(|subscribed_topic| *subscribed_topic != topic);
    }
}

/// Sends the current state of all subscribed topics to a session that was resumed, because it has missed all changes in the
/// meantime.
///
/// # Arguments
///
/// * `token` - The unique session identifier of the resumed session.
pub fn resend_subscriptions(token: SessionID) {
    if let Some(session) = sessions().get(&token) {
        for topic in &session.subscriptions {
            request_update(UpdateRequest::Subscribed(token, *topic));
        }
    }
}

/// Returns the latest known state of a topic. Must not be called while the session list is locked.
///
/// # Arguments
///
/// * `topic` - The topic whose data is needed.
/// * `user`  - Who needs the data, because some topics are different for each user.
pub fn current_payload(topic: SubscribeTopic, user: User) -> TopicPayload {
    match topic {
        SubscribeTopic::DMXConfiguration => {
            TopicPayload::DMXConfiguration(CONTINUOUS_BUFFER.read().unwrap().dmx_config.clone())
        }
        SubscribeTopic::Gdtfs => TopicPayload::Gdtfs(list_gdtfs()),
        SubscribeTopic::Fixtures => TopicPayload::Fixtures(CONTINUOUS_BUFFER.read().unwrap().fixtures.clone()),
        SubscribeTopic::Programmer => TopicPayload::Programmer(get_programmer_state(user)),
    }
}

/// Updates the cached DMX configuration and informs all subscribers.
///
/// # Arguments
///
/// * `data` - The newly computed 2D structure of the client-facing DMX configuration.
pub fn on_dmx_config_update(data: DMXConfigForClientState) {
    CONTINUOUS_BUFFER.write().unwrap().dmx_config = data;
    notify_changed(SubscribeTopic::DMXConfiguration);
}

/// Updates the cached fixtures and informs all subscribers.
///
/// # Arguments
///
/// * `data` - The basic data of all fixtures.
pub fn on_fixtures_update(data: Vec<FixtureSummary>) {
    CONTINUOUS_BUFFER.write().unwrap().fixtures = data;
    notify_changed(SubscribeTopic::Fixtures);
}

/// Sends the current state of a topic to all subscribers soon. Returns immediately, and can be called at any time.
///
/// # Arguments
///
/// * `topic` - The topic that has changed.
pub fn notify_changed(topic: SubscribeTopic) {
    request_update(UpdateRequest::Changed(topic));
}

fn request_update(request: UpdateRequest) {
    UPDATE_SENDER.send(request).expect("The update thread has stopped");
}

/// Sends all updates, but the same topic only as often as the [`UpdateSchedule`] allows it.
fn run_updates(requests: Receiver<UpdateRequest>) {
    let mut schedule = UpdateSchedule::default();

    loop {
        match wait_for_request(&requests, &schedule) {
            Ok(UpdateRequest::Changed(topic)) => schedule.mark_changed(topic),
            Ok(UpdateRequest::Subscribed(token, topic)) => send_current_state(token, topic),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        for topic in schedule.take_due(Instant::now()) {
            for token in subscribers_of(topic) {
                send_current_state(token, topic);
            }
        }
    }
}

/// Waits for the next request, but not longer than until the next update is due.
fn wait_for_request(
    requests: &Receiver<UpdateRequest>, schedule: &UpdateSchedule
) -> Result<UpdateRequest, RecvTimeoutError> {
    match schedule.waiting_time(Instant::now()) {
        Some(duration) => requests.recv_timeout(duration),
        None => requests.recv().map_err(|_| RecvTimeoutError::Disconnected),
    }
}

/// All connected sessions that have subscribed to a topic.
fn subscribers_of(topic: SubscribeTopic) -> Vec<SessionID> {
    sessions().iter()
        .filter(|(_, session)| session.active_connection.is_some() && session.subscriptions.contains(&topic))
        .map(|(token, _)| *token)
        .collect()
}

fn send_current_state(token: SessionID, topic: SubscribeTopic) {
    let data = current_payload(topic, token.into());

    if let Some((sender, _)) = sessions().get(&token).and_then(|session| session.active_connection.as_ref()) {
        // The connection can end at any time
        let _ = sender.send(TcpServerMessage::TopicUpdate { data });
    }
}
