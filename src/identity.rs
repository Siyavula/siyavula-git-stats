//! Working out which (name, email) pairs belong to the same person.
//!
//! Two pairs are the same person if they share an email, or share a name. So someone who
//! committed as "Jane Doe <jane@work>" and "Jane Doe <jane@home>" counts once, and so does
//! "jdoe <123+jdoe@users.noreply.github.com>" alongside "jdoe <jane@work>".

use std::collections::HashMap;

/// Names too generic to join people on.
const GENERIC_NAMES: &[&str] = &["root", "ubuntu", "admin", "user", "unknown", "dev", "developer", "test", "vagrant", "github"];

#[derive(Default)]
pub struct Identities {
    parent: Vec<usize>,
    index: HashMap<String, usize>,
}

impl Identities {
    pub fn add(&mut self, name: &str, email: &str) {
        let tokens = tokens(name, email);
        let first = self.node(&tokens[0]);
        for token in &tokens[1..] {
            let other = self.node(token);
            let (a, b) = (self.find(first), self.find(other));
            if a != b {
                self.parent[b] = a;
            }
        }
    }

    /// The person behind a pair. The pair must have been added.
    pub fn id(&self, name: &str, email: &str) -> usize {
        let token = &tokens(name, email)[0];
        self.find(*self.index.get(token).expect("identity added before lookup"))
    }

    fn node(&mut self, token: &str) -> usize {
        if let Some(&i) = self.index.get(token) {
            return i;
        }
        let i = self.parent.len();
        self.parent.push(i);
        self.index.insert(token.to_string(), i);
        i
    }

    fn find(&self, mut i: usize) -> usize {
        while self.parent[i] != i {
            i = self.parent[i];
        }
        i
    }
}

fn tokens(name: &str, email: &str) -> Vec<String> {
    let email = email.trim().to_lowercase();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let mut tokens = Vec::new();
    if let Some(local) = email.strip_suffix("@users.noreply.github.com") {
        let username = local.rsplit('+').next().unwrap_or(local);
        tokens.push(format!("e:gh:{username}"));
        tokens.push(format!("n:{username}"));
    } else {
        tokens.push(format!("e:{email}"));
    }
    if !name.is_empty() && !GENERIC_NAMES.contains(&name.as_str()) {
        tokens.push(format!("n:{name}"));
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_by_email_and_name() {
        let mut ids = Identities::default();
        let pairs = [
            ("Jane Doe", "jane@work.org"),
            ("jane doe", "jane@home.org"),
            ("Jane", "jane@work.org"),
            ("jdoe", "123+jdoe@users.noreply.github.com"),
            ("jdoe", "jane@other.org"),
            ("Bob", "bob@work.org"),
            ("root", "a@box"),
            ("root", "b@box"),
        ];
        for (n, e) in pairs {
            ids.add(n, e);
        }
        let jane = ids.id("Jane Doe", "jane@work.org");
        assert_eq!(ids.id("jane doe", "jane@home.org"), jane);
        assert_eq!(ids.id("Jane", "jane@work.org"), jane);
        assert_eq!(ids.id("jdoe", "123+jdoe@users.noreply.github.com"), ids.id("jdoe", "jane@other.org"));
        assert_ne!(ids.id("Bob", "bob@work.org"), jane);
        assert_ne!(ids.id("root", "a@box"), ids.id("root", "b@box"));
    }
}
