#[cfg(any(target_os = "android", test))]
pub(crate) fn android_key_to_char(key: egui::Key, shift: bool) -> Option<char> {
    match key {
        egui::Key::A => Some(if shift { 'A' } else { 'a' }),
        egui::Key::B => Some(if shift { 'B' } else { 'b' }),
        egui::Key::C => Some(if shift { 'C' } else { 'c' }),
        egui::Key::D => Some(if shift { 'D' } else { 'd' }),
        egui::Key::E => Some(if shift { 'E' } else { 'e' }),
        egui::Key::F => Some(if shift { 'F' } else { 'f' }),
        egui::Key::G => Some(if shift { 'G' } else { 'g' }),
        egui::Key::H => Some(if shift { 'H' } else { 'h' }),
        egui::Key::I => Some(if shift { 'I' } else { 'i' }),
        egui::Key::J => Some(if shift { 'J' } else { 'j' }),
        egui::Key::K => Some(if shift { 'K' } else { 'k' }),
        egui::Key::L => Some(if shift { 'L' } else { 'l' }),
        egui::Key::M => Some(if shift { 'M' } else { 'm' }),
        egui::Key::N => Some(if shift { 'N' } else { 'n' }),
        egui::Key::O => Some(if shift { 'O' } else { 'o' }),
        egui::Key::P => Some(if shift { 'P' } else { 'p' }),
        egui::Key::Q => Some(if shift { 'Q' } else { 'q' }),
        egui::Key::R => Some(if shift { 'R' } else { 'r' }),
        egui::Key::S => Some(if shift { 'S' } else { 's' }),
        egui::Key::T => Some(if shift { 'T' } else { 't' }),
        egui::Key::U => Some(if shift { 'U' } else { 'u' }),
        egui::Key::V => Some(if shift { 'V' } else { 'v' }),
        egui::Key::W => Some(if shift { 'W' } else { 'w' }),
        egui::Key::X => Some(if shift { 'X' } else { 'x' }),
        egui::Key::Y => Some(if shift { 'Y' } else { 'y' }),
        egui::Key::Z => Some(if shift { 'Z' } else { 'z' }),
        egui::Key::Num0 => Some(if shift { '=' } else { '0' }),
        egui::Key::Num1 => Some(if shift { '!' } else { '1' }),
        egui::Key::Num2 => Some(if shift { '"' } else { '2' }),
        egui::Key::Num3 => Some(if shift { '§' } else { '3' }),
        egui::Key::Num4 => Some(if shift { '$' } else { '4' }),
        egui::Key::Num5 => Some(if shift { '%' } else { '5' }),
        egui::Key::Num6 => Some(if shift { '&' } else { '6' }),
        egui::Key::Num7 => Some(if shift { '/' } else { '7' }),
        egui::Key::Num8 => Some(if shift { '(' } else { '8' }),
        egui::Key::Num9 => Some(if shift { ')' } else { '9' }),
        egui::Key::Space => Some(' '),
        egui::Key::Period => Some(if shift { ':' } else { '.' }),
        egui::Key::Colon => Some(':'),
        egui::Key::Comma => Some(if shift { ';' } else { ',' }),
        egui::Key::Semicolon => Some(';'),
        egui::Key::Minus => Some(if shift { '_' } else { '-' }),
        egui::Key::Plus => Some(if shift { '*' } else { '+' }),
        egui::Key::Equals => Some('='),
        egui::Key::Slash => Some(if shift { '?' } else { '/' }),
        egui::Key::Backslash => Some(if shift { '`' } else { '\\' }),
        egui::Key::Pipe => Some('|'),
        egui::Key::Questionmark => Some('?'),
        egui::Key::OpenBracket => Some('['),
        egui::Key::CloseBracket => Some(']'),
        egui::Key::Backtick => Some('`'),
        egui::Key::Quote => Some('\''),
        _ => None,
    }
}

#[cfg(any(target_os = "android", test))]
pub(crate) fn add_android_keyboard_text_events(events: &mut Vec<egui::Event>) {
    let mut translated = Vec::with_capacity(events.len() * 2);
    for event in events.drain(..) {
        let text = match &event {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if !modifiers.ctrl && !modifiers.command && !modifiers.alt => {
                android_key_to_char(*key, modifiers.shift)
            }
            _ => None,
        };
        translated.push(event);
        if let Some(ch) = text {
            translated.push(egui::Event::Text(ch.to_string()));
        }
    }
    *events = translated;
}

#[cfg(test)]
mod android_keyboard_tests {
    use super::*;

    #[test]
    fn translates_physical_key_events_in_order() {
        let mut events = vec![egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        }];

        add_android_keyboard_text_events(&mut events);

        assert_eq!(
            events,
            vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::default(),
                },
                egui::Event::Text("a".to_owned()),
            ]
        );
    }

    #[test]
    fn maps_shifted_keys_and_leaves_control_keys_unmapped() {
        assert_eq!(android_key_to_char(egui::Key::Num1, true), Some('!'));
        assert_eq!(android_key_to_char(egui::Key::OpenBracket, false), Some('['));
        assert_eq!(android_key_to_char(egui::Key::Enter, false), None);
    }
}
