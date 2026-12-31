//! Non-blocking streaming [`HttpExchange`] state machine rules: grants, redirects, cross-origin
//! credentials, method-override write accounting, literal private/metadata IP checks, unlimited
//! replies, and deadline budgets.
use exact_grants::policy::AppGrantPolicy;
use exact_grants::{GrantSet, HttpMethod};
use exact_service_authority::{CapSecSession, DenialReason};
use exact_service_http::{
    is_write_request, CarrierError, HeadOutcome, HopBody, HopDest, HopTimeout, HttpExchange,
};
use std::sync::Arc;

fn session(grants: &str) -> CapSecSession {
    let policy = AppGrantPolicy {
        app: GrantSet::parse(grants).unwrap(),
        ..AppGrantPolicy::empty()
    };
    CapSecSession::new(Arc::new(policy.resolve(&Default::default()).unwrap()))
}

#[test]
fn exchange_follows_granted_redirects_strips_credentials_and_blocks_private_literals() {
    let sess = session("net.fetch https://api.example.com\nnet.fetch https://cdn.example.com");
    let mut ex = HttpExchange::new(
        sess.clone(),
        "app",
        "https://api.example.com/start",
        "POST",
        vec![
            ("Authorization".into(), "Bearer secret".into()),
            ("Cookie".into(), "sid=1".into()),
            ("Content-Type".into(), "text/plain".into()),
            ("X-Trace".into(), "keep".into()),
        ],
        HopBody::from_bytes(b"payload".to_vec()),
        HopDest::Stream,
        None,
        HopTimeout::Idle,
    )
    .unwrap()
    .with_tag(42);

    let mut hop1 = ex.next_hop().unwrap();
    assert_eq!(hop1.request.method, HttpMethod::Post);
    assert!(hop1.request.writes);
    assert_eq!(hop1.request.timeout, HopTimeout::Idle);
    assert_eq!(hop1.request.tag, 42);

    let out1 = ex
        .accept_head(
            &mut hop1,
            302,
            vec![("Location".into(), "https://cdn.example.com/final".into())],
        )
        .unwrap();
    assert_eq!(out1, HeadOutcome::Redirect);

    let mut hop2 = ex.next_hop().unwrap();
    assert_eq!(hop2.request.url, "https://cdn.example.com/final");
    assert_eq!(hop2.request.method, HttpMethod::Get);
    assert!(!hop2.request.writes);
    assert_eq!(hop2.request.tag, 42);
    assert!(hop2.request.body.is_empty());
    assert_eq!(
        hop2.request.headers,
        vec![("X-Trace".into(), "keep".into())]
    );

    // Replies on native hosts have no 16 MiB cap when max_bytes is None.
    let out2 = ex
        .accept_head(&mut hop2, 200, vec![("X-Size".into(), "large".into())])
        .unwrap();
    assert!(matches!(out2, HeadOutcome::Final { status: 200, .. }));
    ex.debit_response(&mut hop2, (16 << 20) + 1024).unwrap();

    // Redirect to an ungranted origin is refused.
    let mut denied = HttpExchange::new(
        sess,
        "app",
        "https://api.example.com/start",
        "GET",
        Vec::new(),
        HopBody::Empty,
        HopDest::Stream,
        None,
        HopTimeout::None,
    )
    .unwrap();
    let mut hop = denied.next_hop().unwrap();
    assert_eq!(hop.request.timeout, HopTimeout::None);
    assert!(!hop.request.writes);
    assert_eq!(
        denied
            .accept_head(
                &mut hop,
                302,
                vec![("Location".into(), "https://evil.example.com/x".into())],
            )
            .unwrap(),
        HeadOutcome::Redirect
    );
    let err = denied.next_hop().err().unwrap();
    assert!(matches!(err, CarrierError::Denied(d) if d.reason == DenialReason::OutsideGrant));
}

#[test]
fn method_override_headers_count_as_writes_and_check_method_grants() {
    assert!(!is_write_request("GET", &[]));
    assert!(!is_write_request(
        "GET",
        &[("X-HTTP-Method-Override".into(), "HEAD".into())]
    ));
    assert!(is_write_request(
        "GET",
        &[("X-HTTP-Method-Override".into(), "DELETE".into())]
    ));
    assert!(is_write_request(
        "HEAD",
        &[("x-method-override".into(), "post".into())]
    ));
    assert!(is_write_request(
        "GET",
        &[("X-HTTP-Method".into(), "GET, PATCH".into())]
    ));

    // A GET-only grant refuses a GET carrying X-HTTP-Method-Override: DELETE.
    let read_only = {
        let mut methods = std::collections::BTreeSet::new();
        methods.insert(HttpMethod::Get);
        let grant = exact_grants::Grant::FetchMethods {
            target: exact_grants::FetchTarget::Origin(exact_grants::Origin::new(
                "https",
                "api.example.com",
                443,
            )),
            methods,
        };
        let policy = AppGrantPolicy {
            app: GrantSet::none().with(grant),
            ..AppGrantPolicy::empty()
        };
        CapSecSession::new(Arc::new(policy.resolve(&Default::default()).unwrap()))
    };
    let mut ex = HttpExchange::new(
        read_only,
        "app",
        "https://api.example.com/item",
        "GET",
        vec![("X-HTTP-Method-Override".into(), "DELETE".into())],
        HopBody::Empty,
        HopDest::Stream,
        None,
        HopTimeout::Idle,
    )
    .unwrap();
    let err = ex.next_hop().err().unwrap();
    assert!(
        matches!(err, CarrierError::Denied(ref d) if d.reason == DenialReason::MethodDenied),
        "expected MethodDenied, got {err:?}"
    );

    // With full origin grant, GET + X-HTTP-Method-Override: POST is admitted and marked writes=true.
    let full = session("net.fetch https://api.example.com");
    let mut ex = HttpExchange::new(
        full,
        "app",
        "https://api.example.com/item",
        "GET",
        vec![("X-HTTP-Method-Override".into(), "POST".into())],
        HopBody::Empty,
        HopDest::Stream,
        None,
        HopTimeout::Idle,
    )
    .unwrap();
    let hop = ex.next_hop().unwrap();
    assert!(hop.request.writes);
}

#[test]
fn streaming_upload_allows_303_to_get_but_refuses_307_replay() {
    let sess = session("net.fetch https://api.example.com");
    let mut ex = HttpExchange::new(
        sess.clone(),
        "app",
        "https://api.example.com/up",
        "POST",
        Vec::new(),
        HopBody::Stream { length: None },
        HopDest::Stream,
        None,
        HopTimeout::Idle,
    )
    .unwrap();
    let mut hop1 = ex.next_hop().unwrap();
    let err = ex
        .accept_head(
            &mut hop1,
            307,
            vec![("Location".into(), "https://api.example.com/up2".into())],
        )
        .unwrap_err();
    assert!(matches!(err, CarrierError::Transport(ref m) if m.contains("streaming request body")));

    let mut ex303 = HttpExchange::new(
        sess,
        "app",
        "https://api.example.com/up",
        "POST",
        Vec::new(),
        HopBody::Stream { length: None },
        HopDest::Stream,
        None,
        HopTimeout::Idle,
    )
    .unwrap();
    let mut hop1 = ex303.next_hop().unwrap();
    assert_eq!(
        ex303
            .accept_head(
                &mut hop1,
                303,
                vec![("Location".into(), "https://api.example.com/done".into())],
            )
            .unwrap(),
        HeadOutcome::Redirect
    );
    let hop2 = ex303.next_hop().unwrap();
    assert_eq!(hop2.request.method, HttpMethod::Get);
    assert_eq!(hop2.request.body, HopBody::Empty);
}

#[test]
fn seeded_exchange_refuses_metadata_private_literals_and_non_local_plain_http() {
    let wide = session("net.fetch https:\nnet.fetch http:");
    let rfc1918_a = format!("https://{}/secret", std::net::Ipv4Addr::new(10, 0, 0, 1));
    let rfc1918_b = format!("https://{}/admin", std::net::Ipv4Addr::new(192, 168, 1, 5));
    for blocked in [
        "https://169.254.169.254/latest/meta-data",
        "https://[fd00:ec2::254]/latest/meta-data",
        "https://100.100.100.200/latest/meta-data",
        rfc1918_a.as_str(),
        rfc1918_b.as_str(),
        "https://127.0.0.1:8443/local",
        "https://[::1]:8443/local",
        "https://localhost:8443/local",
        "https://sub.localhost:8443/local",
    ] {
        let mut ex = HttpExchange::new(
            wide.clone(),
            "app",
            blocked,
            "GET",
            Vec::new(),
            HopBody::Empty,
            HopDest::Stream,
            None,
            HopTimeout::Idle,
        )
        .unwrap();
        let err = ex.next_hop().err().unwrap();
        assert!(
            matches!(err, CarrierError::Denied(ref d) if d.reason == DenialReason::OutsideGrant),
            "{blocked}: expected OutsideGrant, got {err:?}"
        );
    }

    let meta = session("net.fetch http://169.254.169.254\nnet.fetch local-network development");
    let mut ex = HttpExchange::new(
        meta,
        "app",
        "http://169.254.169.254/latest/meta-data",
        "GET",
        Vec::new(),
        HopBody::Empty,
        HopDest::Stream,
        None,
        HopTimeout::Idle,
    )
    .unwrap();
    assert!(matches!(ex.next_hop(), Err(CarrierError::Denied(_))));

    let loopback = session("net.fetch https://127.0.0.1:8443");
    let mut ex = HttpExchange::new(
        loopback,
        "app",
        "https://127.0.0.1:8443/ok",
        "GET",
        Vec::new(),
        HopBody::Empty,
        HopDest::Stream,
        None,
        HopTimeout::Idle,
    )
    .unwrap();
    assert!(ex.next_hop().is_ok());

    let mut ex = HttpExchange::new(
        wide,
        "app",
        "http://example.com/plain",
        "GET",
        Vec::new(),
        HopBody::Empty,
        HopDest::Stream,
        None,
        HopTimeout::Idle,
    )
    .unwrap();
    let err = ex.next_hop().err().unwrap();
    assert!(
        matches!(err, CarrierError::Transport(ref msg) if msg.starts_with("Use HTTPS for ")),
        "{err:?}"
    );
}
