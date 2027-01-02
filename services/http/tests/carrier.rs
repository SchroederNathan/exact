//! HTTP carrier rules: redirects, header checks, resolved-IP SSRF blocking, size limits,
//! expired leases, and request cancellation tables.
use exact_grants::policy::{AppGrantPolicy, CarrierBudgetSpec, ModuleGraphInput, ResolvedPolicy};
use exact_grants::{GrantSet, HttpMethod};
use exact_service_authority::{CapSecSession, DenialReason};
use exact_service_http::{
    CarrierError, ExactHttpCarrier, HttpCalls, HttpEvent, HttpRequest, HttpResponse, HttpTransport,
};
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Result as IoResult};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const POLICY_JSON: &str = r#"{
    "version": 1,
    "app": [
        {
            "cap": "net.fetch",
            "target": { "kind": "origin", "origin": "https://api.example.com" },
            "methods": ["GET", "POST"]
        },
        {
            "cap": "net.fetch",
            "target": { "kind": "origin", "origin": "https://cdn.example.com" },
            "methods": ["GET"]
        }
    ],
    "packages": {
        "sdk-a@1.0.0": {
            "allowImporters": ["app"],
            "grants": [
                {
                    "cap": "net.fetch",
                    "target": { "kind": "origin", "origin": "https://api.example.com" },
                    "methods": ["GET"]
                }
            ],
            "limits": {
                "net.fetch": { "maxCalls": 3, "maxResponseBytes": 64, "maxConcurrent": 1 }
            }
        }
    },
    "limits": {
        "net.fetch": { "maxCalls": 4, "maxResponseBytes": 128, "maxConcurrent": 2 }
    }
}"#;

fn build_resolved_policy() -> Arc<ResolvedPolicy> {
    resolve_test_policy(AppGrantPolicy::parse_json(POLICY_JSON).expect("valid policy"))
}

fn resolve_test_policy(policy: AppGrantPolicy) -> Arc<ResolvedPolicy> {
    let mut graph = ModuleGraphInput::default();
    graph
        .packages
        .insert("sdk-a@1.0.0".into(), "sha256-a".into());
    graph
        .edges
        .insert("app".into(), ["sdk-a@1.0.0".into()].into_iter().collect());
    Arc::new(policy.resolve(&graph).expect("resolves cleanly"))
}

struct MockTransport {
    dns: BTreeMap<String, Vec<IpAddr>>,
    seen_requests: Mutex<Vec<HttpRequest>>,
    hops_sent: AtomicUsize,
    responder: Box<dyn Fn(&HttpRequest) -> HttpResponse + Send + Sync>,
}

impl HttpTransport for MockTransport {
    fn resolve_ips(&self, host: &str) -> Result<Vec<IpAddr>, String> {
        self.dns
            .get(host)
            .cloned()
            .ok_or_else(|| format!("NXDOMAIN {host}"))
    }

    fn send_hop(
        &self,
        req: &HttpRequest,
        _resolved_ip: IpAddr,
        _: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
    ) -> Result<HttpResponse<Box<dyn Read>>, CarrierError> {
        self.hops_sent.fetch_add(1, Ordering::SeqCst);
        self.seen_requests.lock().unwrap().push(req.clone());
        let response = (self.responder)(req);
        Ok(HttpResponse {
            status: response.status,
            headers: response.headers,
            body: Box::new(Cursor::new(response.body)),
        })
    }
}

#[test]
fn seeded_http_carrier_enforces_redirects_header_stripping_ssrf_and_size_caps() {
    let policy = build_resolved_policy();

    // 1. Cross-origin redirect strips Authorization/Cookie/Proxy-Authorization while keeping X-Trace.
    {
        let session = CapSecSession::new(policy.clone());
        let transport = Arc::new(MockTransport {
            dns: BTreeMap::from([
                (
                    "api.example.com".into(),
                    vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
                ),
                (
                    "cdn.example.com".into(),
                    vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 35))],
                ),
            ]),
            seen_requests: Mutex::new(Vec::new()),
            hops_sent: AtomicUsize::new(0),
            responder: Box::new(|req| {
                if req.origin.host == "api.example.com" {
                    HttpResponse {
                        status: 302,
                        headers: vec![("Location".into(), "https://cdn.example.com/asset".into())],
                        body: Vec::new(),
                    }
                } else {
                    HttpResponse {
                        status: 200,
                        headers: Vec::new(),
                        body: b"ok".to_vec(),
                    }
                }
            }),
        });
        let carrier = ExactHttpCarrier::new(session, transport.clone());
        let resp = carrier
            .fetch(
                "app",
                "https://api.example.com/start",
                "POST",
                vec![
                    ("Authorization".into(), "Bearer secret".into()),
                    ("Cookie".into(), "sid=abc".into()),
                    ("Proxy-Authorization".into(), "Basic xyz".into()),
                    ("X-Trace".into(), "keep-me".into()),
                ],
                b"payload".to_vec(),
                4096,
            )
            .expect("allowed redirect succeeds");
        assert_eq!(resp.body, b"ok");
        let seen = transport.seen_requests.lock().unwrap();
        assert_eq!(seen.len(), 2);
        // 302 on POST converts to GET and strips all cross-origin credentials.
        assert_eq!(seen[1].method, HttpMethod::Get);
        assert!(seen[1].body.is_empty());
        assert_eq!(seen[1].headers, vec![("X-Trace".into(), "keep-me".into())]);
    }

    // 2. Seeded refusal: redirect to disallowed origin fails on hop 2.
    {
        let session = CapSecSession::new(policy.clone());
        let transport = Arc::new(MockTransport {
            dns: BTreeMap::from([
                (
                    "api.example.com".into(),
                    vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
                ),
                (
                    "evil.example.com".into(),
                    vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 99))],
                ),
            ]),
            seen_requests: Mutex::new(Vec::new()),
            hops_sent: AtomicUsize::new(0),
            responder: Box::new(|_| HttpResponse {
                status: 302,
                headers: vec![("Location".into(), "https://evil.example.com/steal".into())],
                body: Vec::new(),
            }),
        });
        let carrier = ExactHttpCarrier::new(session, transport.clone());
        let err = carrier
            .fetch(
                "app",
                "https://api.example.com/start",
                "GET",
                Vec::new(),
                Vec::new(),
                4096,
            )
            .unwrap_err();
        assert!(matches!(err, CarrierError::Denied(d) if d.reason == DenialReason::OutsideGrant));
        assert_eq!(transport.hops_sent.load(Ordering::SeqCst), 1);
    }

    // 3. Seeded refusal: DNS rebinding to cloud metadata (IPv4 + IPv6) or RFC1918 blocked before send_hop.
    for bad_ip in [
        IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)),
        IpAddr::V6(Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254)),
        IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)),
    ] {
        let session = CapSecSession::new(policy.clone());
        let transport = Arc::new(MockTransport {
            dns: BTreeMap::from([(
                "api.example.com".into(),
                vec![
                    "1.1.1.1".parse().unwrap(),
                    bad_ip,
                    "2606:4700::1".parse().unwrap(),
                ],
            )]),
            seen_requests: Mutex::new(Vec::new()),
            hops_sent: AtomicUsize::new(0),
            responder: Box::new(|_| panic!("send_hop must never run on blocked resolved IP")),
        });
        let carrier = ExactHttpCarrier::new(session, transport.clone());
        let err = carrier
            .fetch(
                "app",
                "https://api.example.com/data",
                "GET",
                Vec::new(),
                Vec::new(),
                4096,
            )
            .unwrap_err();
        assert!(
            matches!(err, CarrierError::Denied(_)),
            "expected denial for {bad_ip}"
        );
        assert_eq!(transport.hops_sent.load(Ordering::SeqCst), 0);
    }

    // The resolved address must admit the same method as the requested origin.
    {
        let mut policy = policy.policy().clone();
        policy.app = policy.app.with(exact_grants::Grant::FetchMethods {
            target: exact_grants::FetchTarget::LocalNetwork { loopback: false },
            methods: [HttpMethod::Get].into_iter().collect(),
        });
        let session = CapSecSession::new(resolve_test_policy(policy));
        let transport = Arc::new(MockTransport {
            dns: BTreeMap::from([(
                "api.example.com".into(),
                vec![IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))],
            )]),
            seen_requests: Mutex::new(Vec::new()),
            hops_sent: AtomicUsize::new(0),
            responder: Box::new(|_| HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: Vec::new(),
            }),
        });
        let carrier = ExactHttpCarrier::new(session, transport.clone());
        for method in ["GET", "POST"] {
            let result = carrier.fetch(
                "app",
                "https://api.example.com/",
                method,
                Vec::new(),
                Vec::new(),
                4096,
            );
            assert_eq!(result.is_ok(), method == "GET");
        }
        assert_eq!(transport.hops_sent.load(Ordering::SeqCst), 1);
    }

    // 4. Seeded refusal: response exceeding maxResponseBytes (64 for sdk-a) or caller byte limit rejected.
    {
        let session = CapSecSession::new(policy);
        let transport = Arc::new(MockTransport {
            dns: BTreeMap::from([(
                "api.example.com".into(),
                vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
            )]),
            seen_requests: Mutex::new(Vec::new()),
            hops_sent: AtomicUsize::new(0),
            responder: Box::new(|_| HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: vec![b'x'; 80],
            }),
        });
        let carrier = ExactHttpCarrier::new(session, transport);
        let err = carrier
            .fetch(
                "sdk-a@1.0.0",
                "https://api.example.com/big",
                "GET",
                Vec::new(),
                Vec::new(),
                4096,
            )
            .unwrap_err();
        assert!(
            matches!(err, CarrierError::Denied(d) if d.reason == DenialReason::BudgetExhausted)
        );

        let limit_err = carrier
            .fetch(
                "app",
                "https://api.example.com/big",
                "GET",
                Vec::new(),
                Vec::new(),
                32,
            )
            .unwrap_err();
        assert_eq!(
            limit_err,
            CarrierError::HeapBudgetExceeded(
                "the reply is larger than the 32 bytes the app can take now".into()
            )
        );
    }
}

#[test]
fn seeded_http_carrier_blocks_non_global_ips_handles_protocol_relative_redirects_and_at_paths() {
    let policy = build_resolved_policy();

    // 1. Non-global resolved IPs (unspecified, CGNAT, cloud CGNAT metadata, IPv4-compatible IPv6,
    // multicast, broadcast, documentation/reserved) are denied under a normal domain grant.
    let non_global_ips = [
        IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V4(Ipv4Addr::new(0, 1, 2, 3)),
        IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(100, 100, 100, 200)),
        IpAddr::V6(Ipv6Addr::new(0, 0, 0, 0, 0, 0, 0x7f00, 0x0001)),
        IpAddr::V6(Ipv6Addr::new(0, 0, 0, 0, 0, 0xffff, 0x6464, 0x64c8)),
        IpAddr::V4(Ipv4Addr::new(224, 0, 0, 1)),
        IpAddr::V4(Ipv4Addr::BROADCAST),
        IpAddr::V4(Ipv4Addr::new(240, 0, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)),
        IpAddr::V4(Ipv4Addr::new(198, 18, 0, 1)),
        IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 0, 0, 0, 0, 0, 1)),
        IpAddr::V6(Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 1)),
    ];
    for bad_ip in non_global_ips {
        let session = CapSecSession::new(policy.clone());
        let transport = Arc::new(MockTransport {
            dns: BTreeMap::from([("api.example.com".into(), vec![bad_ip])]),
            seen_requests: Mutex::new(Vec::new()),
            hops_sent: AtomicUsize::new(0),
            responder: Box::new(|_| panic!("send_hop must not run on non-global resolved IP")),
        });
        let carrier = ExactHttpCarrier::new(session, transport.clone());
        let err = carrier
            .fetch(
                "app",
                "https://api.example.com/data",
                "GET",
                Vec::new(),
                Vec::new(),
                4096,
            )
            .unwrap_err();
        assert!(
            matches!(err, CarrierError::Denied(ref d) if d.reason == DenialReason::OutsideGrant),
            "expected OutsideGrant denial for {bad_ip}, got {err:?}"
        );
        assert_eq!(transport.hops_sent.load(Ordering::SeqCst), 0);
    }

    // 2. Protocol-relative redirect `Location: //cdn.example.com/asset` resolves cross-origin
    // and strips `Authorization`, while `//evil.example/steal` is refused.
    {
        let session = CapSecSession::new(policy.clone());
        let transport = Arc::new(MockTransport {
            dns: BTreeMap::from([
                (
                    "api.example.com".into(),
                    vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
                ),
                (
                    "cdn.example.com".into(),
                    vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 35))],
                ),
            ]),
            seen_requests: Mutex::new(Vec::new()),
            hops_sent: AtomicUsize::new(0),
            responder: Box::new(|req| {
                if req.origin.host == "api.example.com" {
                    HttpResponse {
                        status: 302,
                        headers: vec![("Location".into(), "//cdn.example.com/asset".into())],
                        body: Vec::new(),
                    }
                } else {
                    HttpResponse {
                        status: 200,
                        headers: Vec::new(),
                        body: b"cdn".to_vec(),
                    }
                }
            }),
        });
        let carrier = ExactHttpCarrier::new(session, transport.clone());
        let resp = carrier
            .fetch(
                "app",
                "https://api.example.com/start",
                "GET",
                vec![
                    ("Authorization".into(), "Bearer secret".into()),
                    ("X-Trace".into(), "ok".into()),
                ],
                Vec::new(),
                4096,
            )
            .expect("allowed protocol-relative redirect succeeds");
        assert_eq!(resp.body, b"cdn");
        let seen = transport.seen_requests.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1].url, "https://cdn.example.com/asset");
        assert_eq!(seen[1].origin.host, "cdn.example.com");
        assert_eq!(seen[1].headers, vec![("X-Trace".into(), "ok".into())]);
    }
    {
        let session = CapSecSession::new(policy.clone());
        let transport = Arc::new(MockTransport {
            dns: BTreeMap::from([(
                "api.example.com".into(),
                vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
            )]),
            seen_requests: Mutex::new(Vec::new()),
            hops_sent: AtomicUsize::new(0),
            responder: Box::new(|_| HttpResponse {
                status: 302,
                headers: vec![("Location".into(), "//evil.example/steal".into())],
                body: Vec::new(),
            }),
        });
        let carrier = ExactHttpCarrier::new(session, transport.clone());
        let err = carrier
            .fetch(
                "app",
                "https://api.example.com/start",
                "GET",
                vec![("Authorization".into(), "Bearer secret".into())],
                Vec::new(),
                4096,
            )
            .unwrap_err();
        assert!(matches!(err, CarrierError::Denied(d) if d.reason == DenialReason::OutsideGrant));
        assert_eq!(transport.hops_sent.load(Ordering::SeqCst), 1);
    }

    // 3. Uppercase redirect scheme `HTTPS://...` and `@` in path/query succeed; real userinfo fails.
    {
        let session = CapSecSession::new(policy.clone());
        let transport = Arc::new(MockTransport {
            dns: BTreeMap::from([(
                "api.example.com".into(),
                vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
            )]),
            seen_requests: Mutex::new(Vec::new()),
            hops_sent: AtomicUsize::new(0),
            responder: Box::new(|req| {
                if req.url.ends_with("/users/@alice") {
                    HttpResponse {
                        status: 302,
                        headers: vec![(
                            "Location".into(),
                            "HTTPS://api.example.com/next?handle=@alice".into(),
                        )],
                        body: Vec::new(),
                    }
                } else {
                    HttpResponse {
                        status: 200,
                        headers: Vec::new(),
                        body: b"alice".to_vec(),
                    }
                }
            }),
        });
        let carrier = ExactHttpCarrier::new(session, transport.clone());
        let resp = carrier
            .fetch(
                "app",
                "https://api.example.com/users/@alice",
                "GET",
                Vec::new(),
                Vec::new(),
                4096,
            )
            .expect("@ in path and uppercase redirect scheme must succeed");
        assert_eq!(resp.body, b"alice");
        let seen = transport.seen_requests.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1].url, "https://api.example.com/next?handle=@alice");

        let userinfo_err = carrier
            .fetch(
                "app",
                "https://user:pass@api.example.com/users/@alice",
                "GET",
                Vec::new(),
                Vec::new(),
                4096,
            )
            .unwrap_err();
        assert!(matches!(userinfo_err, CarrierError::InvalidInput(_)));
    }
}

#[test]
fn redirect_status_selects_the_method_and_body_for_the_next_grant_check() {
    for status in [301, 302, 303, 307, 308] {
        for method in ["GET", "POST", "PUT", "HEAD"] {
            let mut policy = AppGrantPolicy::empty();
            policy.app = GrantSet::parse("net.fetch https://api.example.com").unwrap();
            let session = CapSecSession::new(resolve_test_policy(policy));
            let transport = Arc::new(MockTransport {
                dns: BTreeMap::from([(
                    "api.example.com".into(),
                    vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
                )]),
                seen_requests: Mutex::default(),
                hops_sent: AtomicUsize::default(),
                responder: Box::new(move |req| HttpResponse {
                    status: if req.url.ends_with("/start") {
                        status
                    } else {
                        200
                    },
                    headers: vec![("Location".into(), "/finish".into())],
                    body: vec![],
                }),
            });
            let carrier = ExactHttpCarrier::new(session, transport.clone());
            let body = if matches!(method, "GET" | "HEAD") {
                vec![]
            } else {
                vec![1; 7]
            };
            carrier
                .fetch(
                    "app",
                    "https://api.example.com/start",
                    method,
                    vec![
                        ("content-Type".into(), "text/plain".into()),
                        ("X-Note".into(), "kept".into()),
                    ],
                    body.clone(),
                    4096,
                )
                .unwrap();
            let calls = transport.seen_requests.lock().unwrap();
            assert_eq!(calls.len(), 2);
            let expected = match (status, method) {
                (303, "POST" | "PUT") | (301 | 302, "POST") => ("GET", vec![]),
                _ => (method, body),
            };
            let names: Vec<_> = calls[1].headers.iter().map(|(name, _)| &name[..]).collect();
            if expected.0 == method {
                assert_eq!(names, ["content-Type", "X-Note"], "{status} {method}");
            } else {
                assert_eq!(names, ["X-Note"], "{status} {method}");
            }
            assert_eq!(
                (calls[1].method.as_str(), &calls[1].body),
                (expected.0, &expected.1),
                "{status} {method}"
            );
        }
    }
}

#[test]
fn a_header_of_the_transport_is_refused_before_a_request() {
    for (name, value) in [("Proxy-Connection", "keep-alive"), ("X-Note", "a\r\nX: b")] {
        let transport = Arc::new(MockTransport {
            dns: BTreeMap::new(),
            seen_requests: Mutex::default(),
            hops_sent: AtomicUsize::default(),
            responder: Box::new(|_| unreachable!("it was sent")),
        });
        let carrier = ExactHttpCarrier::new(CapSecSession::new(build_resolved_policy()), transport);
        let refused = carrier.fetch(
            "sdk-a@1.0.0",
            "https://api.example.com/",
            "GET",
            vec![(name.into(), value.into())],
            vec![],
            4096,
        );
        assert!(
            matches!(refused, Err(CarrierError::InvalidInput(_))),
            "{name}"
        );
    }
}

#[test]
fn status_and_header_fields_spend_the_same_bytes_as_the_body() {
    // Three status digits, two UTF-8 fields, and a one-byte body.
    for (limit, value_bytes, expected) in [(64, 54, "ok"), (63, 54, "limit"), (65, 55, "grant")] {
        let transport = Arc::new(MockTransport {
            dns: BTreeMap::from([(
                "api.example.com".into(),
                vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
            )]),
            seen_requests: Mutex::default(),
            hops_sent: AtomicUsize::default(),
            responder: Box::new(move |_| HttpResponse {
                status: 201,
                headers: vec![
                    ("A".into(), "é".into()),
                    ("Foo".into(), "x".repeat(value_bytes)),
                ],
                body: vec![1],
            }),
        });
        let carrier = ExactHttpCarrier::new(CapSecSession::new(build_resolved_policy()), transport);
        let result = carrier.fetch_simple(
            "sdk-a@1.0.0",
            "https://api.example.com/",
            "GET",
            vec![],
            limit,
        );
        let actual = match result {
            Ok(r) if r.body == [1] => "ok",
            Err(CarrierError::HeapBudgetExceeded(msg)) => {
                assert!(msg.contains(&format!("{limit} bytes")), "{msg}");
                "limit"
            }
            Err(CarrierError::Denied(d)) if d.reason == DenialReason::BudgetExhausted => "grant",
            other => panic!("unexpected result {other:?}"),
        };
        assert_eq!(actual, expected);
    }
}

#[test]
fn expired_lease_refuses_http_read_and_eof_without_charging_replacement() {
    struct ResetReader {
        session: Option<CapSecSession>,
        bytes: Cursor<Vec<u8>>,
    }
    impl Read for ResetReader {
        fn read(&mut self, buf: &mut [u8]) -> IoResult<usize> {
            if let Some(session) = self.session.take() {
                session.reset_session();
            }
            self.bytes.read(buf)
        }
    }
    struct ResetTransport {
        session: CapSecSession,
    }
    impl HttpTransport for ResetTransport {
        fn resolve_ips(&self, _: &str) -> Result<Vec<IpAddr>, String> {
            Ok(vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))])
        }
        fn send_hop(
            &self,
            req: &HttpRequest,
            _: IpAddr,
            _: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
        ) -> Result<HttpResponse<Box<dyn Read>>, CarrierError> {
            let fresh = req.url.ends_with("/fresh");
            let empty = req.url.ends_with("/empty");
            Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: Box::new(ResetReader {
                    session: (!fresh).then(|| self.session.clone()),
                    bytes: Cursor::new(if empty { Vec::new() } else { vec![b'x'] }),
                }),
            })
        }
    }
    let mut policy = AppGrantPolicy::empty();
    policy.app = GrantSet::parse("net.fetch https://api.example.com").unwrap();
    // Three status digits + 1 body byte = 4 bytes.
    policy.limits.insert(
        "net.fetch".into(),
        CarrierBudgetSpec {
            max_response_bytes: Some(4),
            ..Default::default()
        },
    );
    let session = CapSecSession::new(Arc::new(policy.resolve(&Default::default()).unwrap()));
    let carrier = ExactHttpCarrier::new(
        session.clone(),
        Arc::new(ResetTransport {
            session: session.clone(),
        }),
    );
    for stale in ["empty", "body"] {
        session.reset_turn();
        let url = format!("https://api.example.com/{stale}");
        assert!(
            matches!(
                carrier.fetch_simple("app", &url, "GET", vec![], 4096),
                Err(CarrierError::Denied(d)) if d.reason == DenialReason::Revoked
            ),
            "{stale}"
        );
        assert_eq!(
            carrier
                .fetch_simple("app", "https://api.example.com/fresh", "GET", vec![], 4096)
                .unwrap()
                .body,
            b"x"
        );
    }
}

#[test]
fn the_request_must_fit_before_the_first_hop() {
    let mut policy = AppGrantPolicy::empty();
    policy.app = GrantSet::parse("net.fetch https://api.example.test").unwrap();
    policy.limits.insert(
        "net.fetch".into(),
        CarrierBudgetSpec {
            max_request_bytes: Some(31),
            ..Default::default()
        },
    );
    let session = CapSecSession::new(Arc::new(policy.resolve(&Default::default()).unwrap()));
    let transport = Arc::new(MockTransport {
        dns: BTreeMap::from([(
            "api.example.test".into(),
            vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
        )]),
        seen_requests: Mutex::default(),
        hops_sent: AtomicUsize::default(),
        responder: Box::new(|_| HttpResponse {
            status: 200,
            headers: vec![("content-type".into(), "text/plain".into())],
            body: b"hello".to_vec(),
        }),
    });
    let carrier = ExactHttpCarrier::new(session, transport.clone());
    let url = "https://api.example.test/items";
    let post = |bytes, limit| carrier.fetch_simple("app", url, "POST", vec![0; bytes], limit);
    let upload = |bytes| {
        carrier.fetch(
            "app",
            url,
            "POST",
            vec![("X".into(), "é".into())],
            vec![0; bytes],
            30,
        )
    };
    let over_body = |result: Result<HttpResponse, CarrierError>, limit: usize| {
        assert_eq!(
            result,
            Err(CarrierError::HeapBudgetExceeded(format!(
                "the body is larger than the {limit} bytes the app can take now"
            )))
        );
    };
    over_body(post(31, 30), 30);
    over_body(upload(28), 30);
    assert_eq!(post(30, 30).unwrap().body, b"hello");
    // Only one request byte remains. The name and value use three.
    assert!(
        matches!(upload(0), Err(CarrierError::Denied(d)) if d.reason == DenialReason::BudgetExhausted)
    );
    assert_eq!(transport.hops_sent.load(Ordering::SeqCst), 1);
    assert_eq!(
        post(1, 29),
        Err(CarrierError::HeapBudgetExceeded(
            "the reply is larger than the 29 bytes the app can take now".into()
        ))
    );
}

#[test]
fn retirement_during_preparation_never_resumes_the_task() {
    use std::sync::mpsc::channel;

    for close in [false, true] {
        let owner = Arc::new(HttpCalls::default());
        owner.issue(1, ());
        let weak = Arc::downgrade(&owner);
        HttpCalls::enter(&weak, 1);
        let (ready, wait) = channel();
        let (proceed, resume) = channel();
        let (started, starts) = channel();
        let worker = std::thread::spawn(move || {
            HttpCalls::start(
                &weak,
                || {
                    ready.send(()).unwrap();
                    resume.recv().unwrap();
                },
                |_| started.send(()).unwrap(),
            )
            .err()
        });
        wait.recv().unwrap();
        if close {
            drop(owner);
        } else {
            owner.finish(std::iter::once(1));
        }
        proceed.send(()).unwrap();
        assert_eq!(
            worker.join().unwrap().as_deref(),
            Some("HTTP call cancelled")
        );
        assert!(starts.try_recv().is_err());
    }
}

#[test]
fn a_stream_owns_the_task_and_reports_a_lost_reply_after_partial_data() {
    let owner = Arc::new(HttpCalls::default());
    owner.issue(1, ());
    let calls = Arc::downgrade(&owner);
    HttpCalls::enter(&calls, 1);
    let task = Arc::new(());
    let live = Arc::downgrade(&task);
    let pending = HttpCalls::start(&calls, || task, |_| {}).unwrap();
    let (send, events) = std::sync::mpsc::sync_channel(3);
    send.send(HttpEvent::Head(200, vec![])).unwrap();
    send.send(HttpEvent::Chunk(b"partial".to_vec())).unwrap();
    send.send(HttpEvent::End(Err("lost reply".into()))).unwrap();
    drop(send);

    let mut response = pending.response(events, &mut |_| Ok(())).unwrap();
    assert!(live.upgrade().is_some());
    let mut data = Vec::new();
    let error = response.body.read_to_end(&mut data).unwrap_err();
    assert_eq!(error.to_string(), "lost reply");
    assert_eq!(data, b"partial");
    drop(response);
    assert!(live.upgrade().is_none());
}
