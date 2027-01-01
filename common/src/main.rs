//! A simple TUI-Client for testing features not yet implemented in the GUI.

use std::{env, io, thread};
use std::io::Write;
use std::net::{Shutdown, TcpStream};
use std::time::Duration;
use common::cli_actions::format_addresses;
use common::feature_catalog::{CatalogAttribute, FeatureCatalog};
use common::fixture::{FixtureSummary, FixtureTypeId};
use common::networking::fetch_objects::{FetchPayload, FetchTopic};
use common::networking::message_io::{read_message, write_message};
use common::networking::messages::{
    get_protocol_version, HandshakeRequest, HandshakeResponse, TcpClientMessage, TcpServerMessage, UserRole
};
use common::networking::subscription_objects::{
    DMXConfigForClientState, DMXConfigurationForClient, SubscribeTopic, TopicPayload, UpdateMode
};
use common::programmer_state::ProgrammerState;

const DEFAULT_ADDRESS: &str = "127.0.0.1:6767";

/// The kernel is trusted, so its messages can have any size.
const MAX_MESSAGE_SIZE: usize = u32::MAX as usize;

/// What the input of the user results in
enum Input {
    Send(TcpClientMessage),
    /// The input was invalid, and the user already knows it.
    Ignore,
    Quit,
}

fn main() {
    let address = env::args().nth(1).unwrap_or(DEFAULT_ADDRESS.to_string());
    println!("[System] Attempting to connect to {}...", address);

    let mut stream = TcpStream::connect(address).expect("Connection failed");
    if let Err(e) = check_version(&mut stream) {
        println!("\n[System] Handshake failed: {}", e);
        return;
    }

    let read_stream = stream.try_clone().expect("Could not clone stream");
    thread::spawn(move || receive_messages(read_stream));
    send_inputs(stream);
}

/// Exits the program if the kernel uses another version of the protocol.
fn check_version(stream: &mut TcpStream) -> io::Result<()> {
    let (protocol_hash, client_version) = get_protocol_version();
    write_message(stream, &HandshakeRequest {
        magic_string: "PHOTON".into(), protocol_hash, client_version: client_version.clone()
    })?;

    let response = read_message(stream, MAX_MESSAGE_SIZE)?;
    match bincode::deserialize(&response).map_err(io::Error::other)? {
        HandshakeResponse::Ok => println!("\x1b[32m[System] Version {} verified!\x1b[0m", client_version),
        HandshakeResponse::Mismatch { server_version } => {
            // HERE IS YOUR ABSOLUTELY PERFECT ERROR MESSAGE:
            println!("\n\x1b[91m[CRITICAL ERROR] Protocol mismatch detected!\x1b[0m");
            println!("\x1b[93mThe Kernel is running on version: {}\x1b[0m", server_version);
            println!("\x1b[93mThis client is on version: {}\x1b[0m", client_version);
            println!("GPlus are you dumb, you can't compare strings with < or >!");
            std::process::exit(1);
        }
    }
    Ok(())
}

/// Displays all messages of the kernel until the connection ends.
fn receive_messages(mut stream: TcpStream) {
    loop {
        let bytes = match read_message(&mut stream, MAX_MESSAGE_SIZE) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {
                println!("Server was terminated");
                stream.shutdown(Shutdown::Both).expect("Shutdown failed");
                std::process::exit(0);
            }
            Err(e) => {
                println!("[Read-Stream] Connection error : {}", e);
                break;
            }
        };

        match bincode::deserialize(&bytes) {
            Ok(message) => {
                // Clears the current input line, so the "> " prompt doesn't get torn apart
                print!("\r\x1b[2K");
                print_message(message);
                print_prompt("> ");
            }
            Err(e) => println!("\n[System] Error deserializing server response: {}", e),
        }
    }
}

fn print_message(message: TcpServerMessage) {
    match message {
        TcpServerMessage::Unauthenticated => {
            println!("\n\x1b[31m[Server] Client is not authenticated. Message discarded\x1b[0m");
        }
        TcpServerMessage::LoginOk { token } => {
            println!("\n\x1b[32m[System] Login successful! Your session token: {}\x1b[0m", token);
        }
        TcpServerMessage::LoginFailed { reason } => println!("\n\x1b[31m[System] Login failed: {}\x1b[0m", reason),
        TcpServerMessage::ReloginOk { token } => {
            println!("\n\x1b[32m[System] Relogin successful! Session {} active.\x1b[0m", token);
        }
        TcpServerMessage::ReloginFailed { reason } => {
            println!("\n\x1b[31m[System] Relogin failed: {}\x1b[0m", reason);
        }
        TcpServerMessage::LogoutOk => println!("\n\x1b[34m[System] Successfully logged out.\x1b[0m"),
        TcpServerMessage::Kicked { reason } => {
            println!("\n\x1b[31m[System] You have been kicked: {}\x1b[0m", reason);
            std::process::exit(0);
        }
        TcpServerMessage::CommandOutput { answer: (level, text), .. } => println!("[{}] {}", level, text),
        TcpServerMessage::TopicUpdate { data } => print_topic(&data),
        TcpServerMessage::FetchResult { result, .. } => match result {
            Ok(FetchPayload::FeatureCatalog(catalog)) => print_catalog(&catalog),
            Ok(other) => println!("[Server] Fetched: {:#?}", other),
            Err(e) => println!("\x1b[31m[Server] Fetch failed: {}\x1b[0m", e),
        },
        other => println!(
            "[Server] Displaying this server message is not yet implemented. Trying anyway: {:?}", other
        ),
    }
}

fn print_topic(data: &TopicPayload) {
    match data {
        TopicPayload::DMXConfiguration(config) => print_dmx_config(config),
        TopicPayload::Gdtfs(gdtfs) => println!("[Server] Stored GDTFs: {:#?}", gdtfs),
        TopicPayload::Fixtures(fixtures) => print_fixtures(fixtures),
        TopicPayload::Programmer(state) => print_programmer(state),
    }
}

/// Prints one line per universe.
fn print_dmx_config(config: &DMXConfigForClientState) {
    println!("\n\x1b[33m[System] Configuration updated\x1b[0m");
    for universe in config {
        for channel in universe {
            match channel {
                DMXConfigurationForClient::Empty => print!("."),
                DMXConfigurationForClient::Reserved { fixture_name, property_type, fine_degree, .. } => {
                    print!("|{}:{}:{}|", fixture_name, property_type, fine_degree);
                }
            }
        }
        println!();
    }
}

fn print_prompt(prompt: &str) {
    print!("{}", prompt);
    io::stdout().flush().unwrap();
}

/// Waits for an input of the user. Returns `None` if the input was closed.
fn read_input(prompt: &str) -> Option<String> {
    print_prompt(prompt);

    let mut input = String::new();
    let byte_count = io::stdin().read_line(&mut input).unwrap();
    (byte_count > 0).then(|| input.trim().to_string())
}

/// Sends everything the user enters, until the user quits, or the input or the connection ends.
fn send_inputs(mut stream: TcpStream) {
    while let Some(input) = read_input("> ") {
        let message = match parse_input(&input) {
            Input::Send(message) => message,
            Input::Ignore => continue,
            Input::Quit => break,
        };

        if write_message(&mut stream, &message).is_err() {
            println!("[System] Could not send. Connection dead?");
            break;
        }
    }
}

fn parse_input(input: &str) -> Input {
    Input::Send(match input {
        "0" => return Input::Quit,
        "1" => login("TestUser"),
        "2" => subscribe(SubscribeTopic::DMXConfiguration, UpdateMode::OnChange),
        "3" => subscribe(SubscribeTopic::DMXConfiguration, UpdateMode::Continuous),
        "6" => TcpClientMessage::Unsubscribe { topic: SubscribeTopic::DMXConfiguration },
        "8" => TcpClientMessage::Logout,
        "9" => {
            println!("\x1b[31m[System] SIMULATING CABLE BREAK! Going to sleep...\x1b[0m");
            // The server thinks we are still there, but we stop responding to anything.
            thread::sleep(Duration::from_secs(3600));
            return Input::Quit;
        }
        "11" => match read_input("Please enter session token: ").unwrap_or_default().parse() {
            Ok(user_id) => TcpClientMessage::Relogin { user_id, clear_subscriptions: false },
            Err(_) => {
                println!("\x1b[31m[System] Invalid token. Please enter a number.\x1b[0m");
                return Input::Ignore;
            }
        },
        command => parse_client_command(command)
            .unwrap_or_else(|| TcpClientMessage::ExecuteCommand { command: command.into(), response_id: 0 }),
    })
}

fn login(user_name: &str) -> TcpClientMessage {
    TcpClientMessage::Login {
        password: "".into(), // Your password here
        user_name: user_name.into(),
        user_role: UserRole::Programmer,
    }
}

fn subscribe(topic: SubscribeTopic, update_mode: UpdateMode) -> TcpClientMessage {
    TcpClientMessage::Subscribe { topic, update_mode }
}

/// Parses the commands that only exist in this client. Returns `None` for everything that the kernel should execute.
///
/// * `login <name>`
/// * `sub programmer` and `sub fixtures`
/// * `catalog <type_id>`, the IDs are part of `sub fixtures`
fn parse_client_command(command: &str) -> Option<TcpClientMessage> {
    match command.split_once(' ')? {
        ("login", name) => Some(login(name.trim())),
        ("sub", "programmer") => Some(subscribe(SubscribeTopic::Programmer, UpdateMode::OnChange)),
        ("sub", "fixtures") => Some(subscribe(SubscribeTopic::Fixtures, UpdateMode::OnChange)),
        ("catalog", id) => Some(TcpClientMessage::Fetch {
            topic: FetchTopic::FeatureCatalog { type_id: FixtureTypeId(id.trim().parse().ok()?) },
            response_id: 0,
        }),
        _ => None,
    }
}

fn print_fixtures(fixtures: &[FixtureSummary]) {
    println!("\n\x1b[33m[Server] {} fixtures\x1b[0m", fixtures.len());
    for fixture in fixtures {
        println!(
            "  {}: {}, type ID {}, addresses [{}], attached to {}",
            fixture.name, fixture.fixture_type, fixture.type_id.0, format_addresses(&fixture.addresses),
            fixture.parent.as_deref().unwrap_or("nothing")
        );
    }
}

fn print_programmer(state: &ProgrammerState) {
    println!("\n\x1b[33m[Server] Programmer: {:?}\x1b[0m", state.mode);
    println!("  Own values:");
    for value in &state.own_values {
        println!("    {} {}: {}, {:?}", value.fixture, value.channel.name, value.value.value, value.state);
    }
    println!("  Live values of others:");
    for value in &state.live_values_of_others {
        let lock = if value.is_locked { "locked" } else { "not locked" };
        println!("    {} {}: {} by {}, {}", value.fixture, value.channel.name, value.value.value, value.user, lock);
    }
}

fn print_catalog(catalog: &FeatureCatalog) {
    println!("\n\x1b[33m[Server] {} {} ({})\x1b[0m", catalog.manufacturer, catalog.name, catalog.mode);
    let subfixtures: Vec<&str> = catalog.subfixtures.iter().map(|subfixture| subfixture.name.as_str()).collect();
    println!("  Subfixtures: {}", subfixtures.join(", "));

    for group in &catalog.feature_groups {
        println!("  {}:", group.name);
        group.attributes.iter().for_each(print_attribute);
    }
}

fn print_attribute(attribute: &CatalogAttribute) {
    println!("    {} ({:?}), channel {}", attribute.name, attribute.unit, attribute.channel.name);
    for function in &attribute.functions {
        let range = function.physical_range
            .map_or("percent".into(), |range| format!("{} to {}", range.from, range.to));
        let sets: Vec<&str> = function.channel_sets.iter().map(|set| set.name.as_str()).collect();
        println!("      {}: {} [{}]", function.key.name, range, sets.join(", "));
    }
}
