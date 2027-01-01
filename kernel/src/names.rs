use std::cmp::Ordering;
use std::iter::{from_fn, Peekable};
use std::str::Chars;

/// Compares names regardless of upper and lower case.
pub fn is_same_name(left: &str, right: &str) -> bool {
    left.to_lowercase() == right.to_lowercase()
}

/// Returns the position of a name. Prefers exact matches, because GDTFs can contain names that only differ in upper and
/// lower case.
pub fn find_name<'a>(names: impl Iterator<Item = &'a String> + Clone, name: &str) -> Option<usize> {
    names.clone().position(|other| other == name)
        .or_else(|| names.clone().position(|other| is_same_name(other, name)))
}

/// Compares strings in natural order, treating consecutive ASCII digits as numbers, so `2` precedes `19`.
///
/// When numeric values are equal, the shorter digit sequence sorts first, so `item2` precedes `item02`.
pub fn natural_cmp(left: &str, right: &str) -> Ordering {
    let mut left = left.chars().peekable();
    let mut right = right.chars().peekable();

    loop {
        let order = if starts_with_digit(&mut left) && starts_with_digit(&mut right) {
            compare_numbers(&take_digits(&mut left), &take_digits(&mut right))
        } else {
            match (left.next(), right.next()) {
                (None, None) => return Ordering::Equal,
                // The end of a string precedes every character
                (left, right) => left.cmp(&right),
            }
        };

        if order != Ordering::Equal {
            return order;
        }
    }
}

fn starts_with_digit(chars: &mut Peekable<Chars>) -> bool {
    chars.peek().is_some_and(char::is_ascii_digit)
}

fn take_digits(chars: &mut Peekable<Chars>) -> String {
    from_fn(|| chars.next_if(char::is_ascii_digit)).collect()
}

/// Compares numbers of any length, which could be too large for an integer.
fn compare_numbers(left: &str, right: &str) -> Ordering {
    let (left_value, right_value) = (left.trim_start_matches('0'), right.trim_start_matches('0'));

    left_value.len().cmp(&right_value.len())
        .then_with(|| left_value.cmp(right_value))
        .then_with(|| left.len().cmp(&right.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_compared_by_their_value() {
        let mut names = ["b", "a19", "a2", "a02", "a", "a2b", "a 1", "99999999999999999999999", "100"];
        names.sort_by(|left, right| natural_cmp(left, right));

        assert_eq!(names, ["100", "99999999999999999999999", "a", "a 1", "a2", "a2b", "a02", "a19", "b"]);
    }

    #[test]
    fn exact_names_are_preferred() {
        let names = ["pan", "Pan", "Tilt"].map(String::from);

        assert_eq!(find_name(names.iter(), "Pan"), Some(1));
        assert_eq!(find_name(names.iter(), "TILT"), Some(2));
        assert_eq!(find_name(names.iter(), "Zoom"), None);
    }
}
