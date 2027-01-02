//! What the window of an account app comes back with (LLP 1231.000 D4).
use super::*;
use crate::returns::Returns;
use exact_plan::collection::{Admission, CollectionPlan};

fn marks(n: usize) -> String {
    format!("Marks {n}")
}

/// The first number that the page of the account shows.
fn opened(input: &Sender<Action>, pages: &mut Pages) -> (Frame, usize) {
    let found = |frame: &Frame| (0..3).find(|n| target(frame, &marks(*n)).is_some());
    let shown = wait_for(input, pages, |frame| found(frame).is_some());
    let n = found(&shown).unwrap();
    (shown, n)
}

/// A record that outlives the sign-out would show the page of before it to whoever signs in next, so
/// the sign-out deletes it.
#[test]
fn seeded_a_sign_out_drops_what_the_window_would_come_back_with() {
    let source = fixture::NOTES
        .replacen(
            "  state title = \"\"\n",
            "  state title = \"\"\n  state marks = 0 restore\n",
            1,
        )
        .replacen(
            "  action home:\n",
            "  action mark:\n    marks = marks + 1\n  action home:\n",
            1,
        )
        .replacen(
            "      if signedIn:\n",
            "      if signedIn:\n        button `Marks ${marks}` press=mark\n",
            1,
        );
    let fixture = fixture::notebook(&source).unwrap();
    let config = &fixture.config;
    let plan = CollectionPlan::decode_with_account(&config.envelope, Admission::Open, config.read)
        .unwrap()
        .into_plan();
    let folder = tempfile::tempdir().unwrap();
    let returns = Returns::open(&plan, || Ok(folder.path().into())).unwrap();
    let store = Arc::new(SharedStore::new(OAuthMemoryStore::new()));
    let open = |account: Option<&'static str>| {
        let authorize: Authorize =
            Arc::new(move |step, _| granted(step, account.expect("the window asked to sign in")));
        let (input, mut pages, ended) = window_of(&fixture, &store, authorize, false, |channels| {
            channels.record = Some(returns.only(true));
        });
        if account.is_some() {
            let outside = wait_for(&input, &mut pages, |f| target(f, "Sign in").is_some());
            input.send(Action::Presented(outside.receipt.id)).unwrap();
            let sign_in = Action::Press(target(&outside, "Sign in").unwrap());
            input.send(sign_in).unwrap();
        }
        (input, pages, ended)
    };
    let press =
        |input: &Sender<Action>, pages: &mut Pages, shown: &Frame, name: &str, next: &str| {
            input.send(Action::Presented(shown.receipt.id)).unwrap();
            input
                .send(Action::Press(target(shown, name).unwrap()))
                .unwrap();
            wait_for(input, pages, |f| target(f, next).is_some())
        };

    let (input, mut pages, ended) = open(Some("north"));
    let (shown, n) = opened(&input, &mut pages);
    assert_eq!(n, 0);
    press(&input, &mut pages, &shown, "Marks 0", "Marks 1");
    input.send(Action::End).unwrap();
    ended().unwrap();
    let saved = returns.only(true).take().expect("the record of the window");

    // The account is still signed in.
    let (input, mut pages, ended) = open(None);
    let (shown, n) = opened(&input, &mut pages);
    assert_eq!(n, 1, "the page opened without its state");
    press(&input, &mut pages, &shown, "Sign out", "Sign in");
    input.send(Action::End).unwrap();
    ended().unwrap();
    assert_eq!(
        returns.only(true).take(),
        None,
        "the record outlived the sign-out"
    );

    // Where a host left it all the same, the next launch has nobody to show it to and deletes it.
    for account in ["north", "south"] {
        returns.only(false).save(0, Some(saved.clone()));
        let (input, mut pages, ended) = open(Some(account));
        let (shown, n) = opened(&input, &mut pages);
        assert_eq!(n, 0, "{account} sees the page of before the sign-out");
        press(&input, &mut pages, &shown, "Sign out", "Sign in");
        input.send(Action::End).unwrap();
        ended().unwrap();
    }
}
