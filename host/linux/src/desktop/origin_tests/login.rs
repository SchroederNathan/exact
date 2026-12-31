//! An app opens at login while its collection is open (LLP 1231.000 D29).
use super::linked::Notes;
use crate::providers::login::tests::Home;
use std::{fs, path::Path};

#[test]
fn a_collection_follows_its_login_entry_and_keeps_its_rows() {
    let app =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules/packages/login-item/tests/notes");
    let home = Home::new();
    let open = |at_login| Notes::linked(&app, None, |plan| home.services(&app, plan, at_login));
    let mut notes = open(false);
    notes.wait("status notRegistered");
    notes.press("Open at login");
    notes.wait("status enabled");
    notes.press("Add a note");
    notes.wait("Tea");

    let text = fs::read_to_string(home.file()).unwrap();
    home.change("Hidden=true");
    notes.wait("status notRegistered");
    fs::write(home.file(), text).unwrap();
    notes.wait("status enabled");
    notes.wait("by hand");

    let mut started = open(home.launch());
    started.wait("by the login");
    started.press("Open at login");
    started.wait("status notRegistered");
    notes.wait("status notRegistered");
    notes.wait("Tea");
    assert!(!home.file().exists());
}
