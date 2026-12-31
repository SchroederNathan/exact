//! What a page has that the renderer leaves out.
use std::collections::HashSet;

/// The reasons given so far.
#[derive(Default)]
pub struct Said(HashSet<String>);

impl Said {
    /// Whether nothing was left out for this reason before. It can begin with the number of a node, which
    /// is another one in each row of a list.
    pub fn is_new(&mut self, why: &str) -> bool {
        let (node, reason) = why.split_once(": ").unwrap_or_default();
        let reason = if node.starts_with("node ") {
            reason
        } else {
            why
        };
        !self.0.contains(reason) && self.0.insert(reason.into())
    }
}

#[test]
fn a_reason_is_given_once_for_all_the_rows_of_a_list() {
    let mut said = Said::default();
    assert!(said.is_new("node 7: no outline: yet") && said.is_new("node 7: no ruby"));
    assert!(!said.is_new("node 8: no outline: yet") && !said.is_new("node 7: no ruby"));
    assert!(said.is_new("no outline: yet: now") && !said.is_new("no outline: yet"));
}
