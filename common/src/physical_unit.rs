use serde::{Deserialize, Serialize};

/// The unit of the values of an attribute, like it is defined by the GDTF standard.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhysicalUnit {
    #[default]
    None,
    Percent,
    /// In meters
    Length,
    /// In kilograms
    Mass,
    /// In seconds
    Time,
    /// In kelvin
    Temperature,
    /// In candela
    LuminousIntensity,
    /// In degrees
    Angle,
    /// In newton
    Force,
    /// In hertz
    Frequency,
    /// In ampere
    Current,
    /// In volt
    Voltage,
    /// In watt
    Power,
    /// In joule
    Energy,
    /// In square meters
    Area,
    /// In cubic meters
    Volume,
    /// In meters per second
    Speed,
    /// In meters per second squared
    Acceleration,
    /// In degrees per second
    AngularSpeed,
    /// In degrees per second squared
    AngularAcceleration,
    /// In nanometers
    WaveLength,
    ColorComponent,
}
