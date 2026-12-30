//! The tokens servers refused, so that looks nobody asked for do not send them again.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

/// What each server said of each token it refused. Kept in memory only, and by a hash:
/// the tokens themselves are not here.
#[derive(Default)]
pub struct Refusals(HashMap<u64, String>);

fn key(instance: &str, token: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    (instance, token).hash(&mut hasher);
    hasher.finish()
}

impl Refusals {
    /// The server at `instance` answered 401: `message` is what the user is told of it.
    pub fn remember(&mut self, instance: &str, token: &str, message: String) {
        self.0.insert(key(instance, token), message);
    }

    /// The server took the token after all, or the user wants it tried again.
    pub fn forget(&mut self, instance: &str, token: &str) {
        self.0.remove(&key(instance, token));
    }

    /// What the server said when it refused this very token.
    pub fn of(&self, instance: &str, token: &str) -> Option<&str> {
        self.0.get(&key(instance, token)).map(String::as_str)
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_of_one_token_on_one_server() {
        let (work, home) = ("https://gitlab.example.com", "https://gitlab.com");
        let mut refusals = Refusals::default();
        refusals.remember(work, "old", "expired".into());
        assert_eq!(refusals.of(work, "old"), Some("expired"));
        assert_eq!(refusals.of(work, "new"), None);
        assert_eq!(refusals.of(home, "old"), None);

        refusals.forget(work, "new");
        assert_eq!(refusals.of(work, "old"), Some("expired"));
        refusals.forget(work, "old");
        assert_eq!(refusals.of(work, "old"), None);
    }
}
