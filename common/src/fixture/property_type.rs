use std::fmt;
use std::fmt::{Display, Formatter};
use serde::{Deserialize, Serialize};

/// A single configurable property of a lighting fixture.
///
/// Each variant corresponds to one DMX-controllable attribute.
/// For color-related properties see [`ColorPropertyType`].
///
/// # Variants
///
/// * **Dimmer** – Fixture brightness.
/// * **Strobe** – Strobe rate or shutter pulse speed.
/// * **Shutter** – Mechanical shutter (open/close).
/// * **Zoom** – Beam width.
/// * **Focus** – Beam sharpness.
/// * **Frost** – Diffusion/frost effect intensity.
/// * **Prism** – Enables or selects a prism.
/// * **PrismRotation** – Continuous prism rotation speed/direction.
/// * **PrismIndexation** – Discrete prism index position.
/// * **GoboRotation** – Absolute gobo rotation angle.
/// * **GoboRotationSpeed** – Continuous gobo rotation speed.
/// * **GoboWheelRotation** – Gobo wheel slot selection/rotation.
/// * **GoboWheelRotationSpeed** – Gobo wheel continuous rotation speed.
/// * **Pan** – Horizontal head movement.
/// * **Tilt** – Vertical head movement.
/// * **FogIntensity** – Fog output amount.
/// * **FogFanSpeed** – Fan speed for fog dispersion.
/// * **UV** – UV-LED intensity.
/// * **Speed** – Global effect or macro speed.
/// * **Other(String)** – Any manufacturer-specific or unsupported property.
#[derive(Debug, Hash, Eq, PartialEq, Clone, Serialize, Deserialize)]
pub enum SimplePropertyType {
    Dimmer,
    Strobe,
    Zoom,
    Focus,
    Frost,
    Prism,
    PrismRotation,
    PrismIndexation,
    GoboRotation,
    GoboRotationSpeed,
    GoboWheelRotation,
    GoboWheelRotationSpeed,
    Pan,
    Tilt,
    FogIntensity,
    FogFanSpeed,
    Shutter,
    UV,
    Speed,
    Other(String),
}

/// A fixture property, either a simple single-channel attribute or a color.
///
/// * **Simple([`SimplePropertyType`])** – Any non-color property such as dimmer, pan, gobo, etc.
/// * **Color([`ColorPropertyType`])** – A color channel (RGB, CMY, or HSV).
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq, Hash)]
pub enum PropertyType {
    Simple(SimplePropertyType),
    Color(ColorPropertyType),
}

/// A color channel in one of the color models RGB, CMY or HSV.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum ColorPropertyType {
    Red,
    Green,
    Blue,
    Cyan,
    Magenta,
    Yellow,
    Hue,
    Saturation,
    Value
}

impl Display for PropertyType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            PropertyType::Simple(property) => write!(f, "{}", property),
            PropertyType::Color(property) => write!(f, "{}", property),
        }
    }
}

impl Display for SimplePropertyType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            SimplePropertyType::Dimmer => write!(f, "dimmer"),
            SimplePropertyType::Strobe => write!(f, "strobe"),
            SimplePropertyType::Zoom => write!(f, "zoom"),
            SimplePropertyType::Focus => write!(f, "focus"),
            SimplePropertyType::Frost => write!(f, "frost"),
            SimplePropertyType::Prism => write!(f, "prism"),
            SimplePropertyType::PrismRotation => write!(f, "prism-rotation"),
            SimplePropertyType::PrismIndexation => write!(f, "prism-index"),
            SimplePropertyType::GoboRotation => write!(f, "gobo"),
            SimplePropertyType::GoboRotationSpeed => write!(f, "gobo-rotation"),
            SimplePropertyType::GoboWheelRotation => write!(f, "gobo-wheel-rotation"),
            SimplePropertyType::GoboWheelRotationSpeed => write!(f, "gobo-wheel-speed"),
            SimplePropertyType::Pan => write!(f, "pan"),
            SimplePropertyType::Tilt => write!(f, "tilt"),
            SimplePropertyType::FogIntensity => write!(f, "fog-intensity"),
            SimplePropertyType::FogFanSpeed => write!(f, "fog-fan-speed"),
            SimplePropertyType::Shutter => write!(f, "shutter"),
            SimplePropertyType::UV => write!(f, "uv"),
            SimplePropertyType::Speed => write!(f, "speed"),
            SimplePropertyType::Other(s) => write!(f, "{}", s),

        }
    }
}

impl Display for ColorPropertyType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            ColorPropertyType::Red => write!(f, "red"),
            ColorPropertyType::Green => write!(f, "green"),
            ColorPropertyType::Blue => write!(f, "blue"),
            ColorPropertyType::Cyan => write!(f, "cyan"),
            ColorPropertyType::Magenta => write!(f, "magenta"),
            ColorPropertyType::Yellow => write!(f, "yellow"),
            ColorPropertyType::Hue => write!(f, "hue"),
            ColorPropertyType::Saturation => write!(f, "saturation"),
            ColorPropertyType::Value => write!(f, "value"),
        }
    }
}
