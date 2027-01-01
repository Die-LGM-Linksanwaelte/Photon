use std::fmt;
use std::fmt::{Display, Formatter};
use serde::{Deserialize, Serialize};
use crate::feature_catalog::FunctionKey;

/// A value that was chosen by the user. It contains no DMX, so it keeps its meaning in another DMX mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AttributeValue {
    /// In the unit of the attribute, for example 45° for `Pan`.
    Physical(f64),
    /// From 0 to 100 percent of the function. For functions without a useful physical range.
    Percent(f64),
    /// A named part of the function, for example `Gobo 3`.
    ChannelSet {
        name: String,
        /// From 0 to 100 percent of the channel set, for example the speed of a gobo shake. `None` means its middle.
        position: Option<f64>,
    },
}

impl Display for AttributeValue {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            AttributeValue::Physical(value) => write!(f, "{value}"),
            AttributeValue::Percent(percent) => write!(f, "{percent}%"),
            AttributeValue::ChannelSet { name, position } => write_channel_set(f, name, *position),
        }
    }
}

/// The value of a channel. The function is necessary, because multiple functions can have the same attribute and the
/// same physical range, for example `Gobo 1 Index` and `Gobo 1 Shake`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FunctionValue {
    pub function: FunctionKey,
    pub value: AttributeValue,
}

/// A value like the user enters it. The kernel decides what it means for the attribute.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ValueInput {
    /// In the unit of the attribute, or in percent if it has none.
    Number(f64),
    Percent(f64),
    /// A named part of the attribute, for example `Gobo 3`.
    ChannelSet {
        name: String,
        /// From 0 to 100 percent of the channel set. `None` means its middle.
        position: Option<f64>,
    },
}

impl Display for ValueInput {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            ValueInput::Number(number) => write!(f, "{number}"),
            ValueInput::Percent(percent) => write!(f, "{percent}%"),
            ValueInput::ChannelSet { name, position } => write_channel_set(f, name, *position),
        }
    }
}

fn write_channel_set(f: &mut Formatter<'_>, name: &str, position: Option<f64>) -> fmt::Result {
    write!(f, "\"{name}\"")?;
    position.map_or(Ok(()), |position| write!(f, " {position}%"))
}
