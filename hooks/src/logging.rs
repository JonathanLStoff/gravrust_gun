use std::collections::HashSet;
use std::sync::{LazyLock, Mutex, PoisonError};

static SAID: LazyLock<Mutex<HashSet<(&'static str, u128)>>> = LazyLock::new(Mutex::default);

pub fn first_time(what: &'static str, which: u128) -> bool {
    SAID.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert((what, which))
}

pub fn place(pos: [i32; 3]) -> u128 {
    pos.into_iter()
        .fold(0, |all, c| (all << 32) | u128::from(c.cast_unsigned()))
}

pub fn server_stopped() {
    SAID.lock().unwrap_or_else(PoisonError::into_inner).clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_a_thing_once_of_each() {
        let what = "a line of the test";
        assert!(first_time(what, place([1, -2, 3])));
        assert!(!first_time(what, place([1, -2, 3])));
        assert!(first_time(what, place([-2, 1, 3])));
        assert!(first_time("another line of the test", place([1, -2, 3])));
    }
}
