use std::iter::{once, repeat};
use common::cli_actions::{format_addresses, CliAction};
use common::fixture::FixtureSummary;
use common::gdtf::GdtfDetails;
use common::logging::LogLevel;
use common::logging::LogLevel::{Info, UserSuccess, Warning};
use common::networking::subscription_objects::GdtfList;
use crate::cli::fixture_actions::Outcome;
use crate::fixture::{fixture_type::FixtureType, ProgrammerEntry, ValueState};
use crate::names::natural_cmp;
use crate::networking::sessions;
use crate::user::User;

/// Tells the user that an action on fixtures or values was successful.
pub(super) fn describe_outcome(action: &CliAction, outcome: Outcome) -> (LogLevel, String) {
    match outcome {
        Outcome::Done => (UserSuccess, describe_success(action)),
        Outcome::ValuesChanged(state) => describe_values(describe_success(action), state),
        Outcome::WentBlind { hidden_values } => describe_blind(hidden_values),
        Outcome::FixtureType { fixture_name, fixture_type } => (Info, describe_type(&fixture_name, &fixture_type)),
    }
}

fn describe_success(action: &CliAction) -> String {
    match action {
        CliAction::FixtureNew(definition) => format!("{} created successfully", definition.name),
        CliAction::FixtureAdd { name, .. } => format!("{name} created successfully"),
        CliAction::FixtureMove { fixture_name, .. } => format!("{fixture_name} moved successfully"),
        CliAction::FixtureRemove { fixture_name } => format!("{fixture_name} removed successfully"),
        CliAction::FixtureAttach { fixture_name, parent_name } => format!("{fixture_name} attached to {parent_name}"),
        CliAction::FixtureDetach { fixture_name } => format!("{fixture_name} detached"),
        CliAction::FixtureSet { name, attribute, value } => format!("{attribute} of {name} set to {value}"),
        CliAction::FixtureTake { name, scope } => format!("{} taken", describe_scope(name, scope)),
        CliAction::FixtureClear { name, scope } => format!("{} cleared", describe_scope(name, scope)),
        CliAction::ProgrammerClear => "Programmer cleared".to_string(),
        CliAction::ProgrammerLive => "Your programmer is live now".to_string(),
        CliAction::ProgrammerAdopt { user_name: None } => {
            "You have the values of all disconnected users now".to_string()
        }
        CliAction::ProgrammerAdopt { user_name: Some(name) } => format!("You have the values of \"{name}\" now"),
        _ => "Successful".to_string(),
    }
}

/// Also tells the user if their values have no effect.
fn describe_values(success: String, state: ValueState) -> (LogLevel, String) {
    match state {
        ValueState::Live => (UserSuccess, success),
        ValueState::Blind => (UserSuccess, format!("{success} (blind)")),
        ValueState::SuppressedBy(users) => {
            let users = display_names(users).join(" and ");
            (Warning, format!("{success}, but suppressed by {users}. Use \"take\" to get the channels"))
        }
    }
}

/// Warns the user if values have disappeared from the stage.
fn describe_blind(hidden_values: usize) -> (LogLevel, String) {
    if hidden_values == 0 {
        return (UserSuccess, "Your programmer is blind now".to_string());
    }

    let text = format!(
        "Your programmer is blind now, so {hidden_values} of your values have no effect on stage anymore"
    );
    (Warning, text)
}

/// For example `Pan of spot1`
fn describe_scope(fixture: &str, scope: &Option<String>) -> String {
    scope.as_ref().map_or(fixture.to_string(), |scope| format!("{scope} of {fixture}"))
}

/// The name of the type, and all subfixtures if there are any
fn describe_type(fixture: &str, fixture_type: &FixtureType) -> String {
    let description = format!("\"{fixture}\" is a fixture of the type \"{fixture_type}\"");
    if fixture_type.subfixtures.is_empty() {
        return description;
    }

    let mut names: Vec<&str> = fixture_type.subfixtures.iter().map(|subfixture| subfixture.name.as_str()).collect();
    names.sort_by(|left, right| natural_cmp(left, right));
    format!("{description}\nSubfixtures: {}", names.join(", "))
}

pub(super) fn display_names(users: Vec<User>) -> Vec<String> {
    let sessions = sessions();
    users.into_iter().map(|user| user.display_name(&sessions)).collect()
}

/// Lists the values of a programmer, one per line.
pub(super) fn format_programmer(mut entries: Vec<ProgrammerEntry>) -> String {
    if entries.is_empty() {
        return "Your programmer is empty.".to_string();
    }
    entries.sort_by(|left, right| {
        natural_cmp(&left.fixture, &right.fixture)
            .then_with(|| natural_cmp(&left.attribute, &right.attribute))
    });

    let lines = entries.into_iter().map(|entry| {
        format!("{} {}: {}, {}", entry.fixture, entry.attribute, entry.value, describe_state(entry.state))
    });
    once("Your programmer:".to_string()).chain(lines).collect::<Vec<_>>().join("\n")
}

fn describe_state(state: ValueState) -> String {
    match state {
        ValueState::Live => "live".to_string(),
        ValueState::Blind => "blind".to_string(),
        ValueState::SuppressedBy(users) if users.is_empty() => "suppressed, but the channel is free now".to_string(),
        ValueState::SuppressedBy(users) => format!("suppressed by {}", display_names(users).join(" and ")),
    }
}

/// Describes an imported GDTF with its modes, and its warnings line by line.
pub(super) fn format_gdtf_details(details: &GdtfDetails) -> String {
    let header = format!(
        "Imported {} {}\nModes: {}", details.info.manufacturer, details.info.name, details.modes.join(", ")
    );
    let warnings = details.warnings.iter().map(|warning| format!("{}: {}", warning.kind, warning.text));

    once(header).chain(warnings).collect::<Vec<_>>().join("\n")
}

/// Lists GDTFs, one per line.
pub(super) fn format_gdtfs(gdtfs: GdtfList) -> String {
    if gdtfs.is_empty() {
        return "No GDTFs imported.".to_string();
    }

    let lines = gdtfs.into_iter().map(|(hash, info)| {
        let revision = info.revision.map_or("no revision".to_string(), |revision| revision.text);
        let rid = info.rid.map_or(String::new(), |rid| format!(", rid {rid}"));
        format!("{} {} ({revision}{rid}, hash {:.8})", info.manufacturer, info.name, hash.to_string())
    });
    once("Imported GDTFs:".to_string()).chain(lines).collect::<Vec<_>>().join("\n")
}

/// Lists fixtures as a table, see [`format_fixture_table`].
pub(super) fn format_fixtures(fixtures: &[FixtureSummary]) -> String {
    if fixtures.is_empty() {
        return "No fixtures registered.".to_string();
    }
    format!("Registered fixtures:\n{}", format_fixture_table(fixtures))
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
    let rows: Vec<[String; 4]> = once(header).chain(fixtures.into_iter().map(|fixture| [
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
        .map(|(cell, width)| cell.chars().chain(repeat(fill)).take(*width).collect())
        .collect();
    cells.join(" | ")
}
