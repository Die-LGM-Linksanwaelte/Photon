use serde::{Deserialize, Serialize};
use crate::feature_catalog::FunctionKey;

/// A value that was chosen by the user. It contains no DMX, so it keeps its meaning in another DMX mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AttributeValue {
    /// In the unit of the attribute, for example 45° for `Pan`.
    Physical(f64),
    /// From 0 to 100 percent of the function. For functions without a useful physical range.
    Percent(f64),
    /// The name of a channel set, for example `Gobo 3`.
    ChannelSet(String),
}

/// The value of a channel. The function is necessary, because multiple functions can have the same attribute and the same
/// physical range, for example `Gobo 1 Index` and `Gobo 1 Shake`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FunctionValue {
    pub function: FunctionKey,
    pub value: AttributeValue,
}
