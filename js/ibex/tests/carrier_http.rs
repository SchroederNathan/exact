//! An app's `exact:http` import, bound under the `net.fetch` lines its bytecode carries and
//! sending only while an action's `send` runs its declared operation.
use exact_engine_api::{reply_authority::ReplyEpoch, Call, CapabilityInfo, Recovery, Reply};
use exact_js_api::EngineConfig;
use exact_js_ibex::capsec_carriers::{HttpRequest, HttpResponse, HttpTransport};
use exact_js_ibex::IbexAppCarrier;
use exact_plan::asm::Asm;
use exact_plan::builder::PlanBuilder;
use exact_plan::{TypeKind, Value};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Recorded(Mutex<Vec<String>>);

impl HttpTransport for Recorded {
    fn resolve_ips(&self, _: &str) -> Result<Vec<IpAddr>, String> {
        Ok(vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))])
    }
    fn send_hop(
        &self,
        req: &HttpRequest,
        _: IpAddr,
    ) -> Result<HttpResponse<Box<dyn std::io::Read>>, String> {
        let mut seen = self.0.lock().unwrap();
        seen.push(format!("{} {}", req.method.as_str(), req.url));
        Ok(HttpResponse {
            status: 200,
            headers: vec![("content-type".into(), "text/plain".into())],
            body: Box::new(std::io::Cursor::new(b"hello".to_vec())),
        })
    }
}

/// `label` is a resource read; `save` is the operation an action sends. A top-level request
/// runs on every evaluation of the module.
const SOURCE: &str = r#"import { fetch } from "exact:http";
let opened = "unsent";
try { opened = fetch("https://api.example.test/opened", "POST", "opened"); } catch (e) { opened = e.reason; }
function label() { return "label:" + opened; }
async function save(url) {
    await null;
    try { return fetch(url, "POST", "saved"); } catch (e) { return "refused:" + e.reason; }
}
function sneak(url) {
    try { return fetch(url); } catch (e) { return "refused:" + e.reason; }
}
export { label, save, sneak };"#;

fn carrier(grants: &[&str]) -> (IbexAppCarrier, Arc<Recorded>) {
    let mut b = PlanBuilder::new(0, 0);
    let text = b.primitive(TypeKind::String);
    b.source("label", &[], text);
    b.source("save", &[text], text);
    b.source("sneak", &[text], text);
    let maybe = b.option(text);
    let none = b.constant(&Value::Option(None));
    let slot = b.slot("saved", maybe, none);
    let saved = b.mutation("saved", slot, text);
    let save = b.str("save");
    let url = b.str("https://api.example.test/items");
    let mut send = Asm::new();
    send.op(exact_plan::Opcode::Str, &[exact_plan::asm::Arg::Str(url)])
        .send(saved, save, 1);
    let send = b.code(send);
    b.action("persist", &[], &[], send);
    let plan = b.finish().unwrap();
    let range = SOURCE.rfind("export {").unwrap()..SOURCE.len();
    let bindings = ["label", "save", "sneak"].map(|n| (n.to_owned(), n.to_owned()));
    let input = exact_js_ibex_compile::BundleInput::admit(SOURCE, range.clone(), &bindings)
        .unwrap()
        .with_http();
    let module =
        exact_js_ibex_compile::compile_bundle("app.bundle.mjs", &input, Some(range)).unwrap();
    let lines: Vec<String> = grants.iter().map(|g| g.to_string()).collect();
    let bytes = module.with_fetch_grants(&lines).bytes;
    let transport = Arc::new(Recorded::default());
    let carrier = IbexAppCarrier::from_plan(plan, bytes, EngineConfig::default())
        .unwrap()
        .with_http_transport(transport.clone())
        .unwrap();
    (carrier, transport)
}

/// A call the engine issued for `target`, the resource or mutation it answers.
fn issued(target: &str, source: &str, args: Vec<Value>) -> Call<CapabilityInfo> {
    Call {
        capability: ReplyEpoch::default().issue_for_owner(1, 2, 3).0,
        target: target.into(),
        source: source.into(),
        args: Value::list(args).to_bytes(),
    }
}

fn call(carrier: &mut IbexAppCarrier, target: &str, source: &str, args: Vec<Value>) -> String {
    let call = issued(target, source, args);
    let Reply::Called(Ok(reply)) = carrier.answer(&call, call.capability.kind()) else {
        panic!("{source} gave no value");
    };
    Value::from_bytes(&reply)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

/// Module evaluation and an export no action sends find the gate shut: zero requests, even
/// for a call issued for the sent mutation.
#[test]
fn loading_the_module_and_an_unrelated_export_send_nothing() {
    let (mut carrier, transport) = carrier(&["net.fetch https://api.example.test"]);
    assert_eq!(
        call(&mut carrier, "label", "label", vec![]),
        "label:outside_grant"
    );
    let url = Value::str("https://api.example.test/items");
    assert_eq!(
        call(&mut carrier, "saved", "sneak", vec![url]),
        "refused:outside_grant"
    );
    assert!(transport.0.lock().unwrap().is_empty());
}

/// The operation an action sends makes exactly its own request, and only to a granted origin.
#[test]
fn the_declared_operation_sends_exactly_one_request() {
    let (mut carrier, transport) = carrier(&["net.fetch https://api.example.test"]);
    let granted = Value::str("https://api.example.test/items");
    assert_eq!(call(&mut carrier, "saved", "save", vec![granted]), "hello");
    let other = Value::str("https://other.example.test/items");
    assert_eq!(
        call(&mut carrier, "saved", "save", vec![other]),
        "refused:outside_grant"
    );
    assert_eq!(
        *transport.0.lock().unwrap(),
        ["POST https://api.example.test/items"]
    );
}

/// The mutation keeps permission across a microtask. A direct call has no issued target.
#[test]
fn a_local_call_runs_the_declared_operation() {
    let (carrier, transport) = carrier(&["net.fetch https://api.example.test"]);
    let url = Value::str("https://api.example.test/items");
    let issued = issued("saved", "save", vec![url]);
    let mut call = carrier.start_local_answer(&issued, issued.capability.kind());
    let reply = call.take_reply().expect("settles after await");
    let Reply::Called(Ok(bytes)) = reply else {
        panic!("{reply:?}");
    };
    assert_eq!(Value::from_bytes(&bytes).unwrap().as_str(), Some("hello"));
    let mut direct = carrier.start_local_call("save", &issued.args);
    assert_eq!(
        direct.take_reply(),
        Some(Reply::Called(Ok(
            Value::str("refused:outside_grant").to_bytes()
        )))
    );
    assert_eq!(transport.0.lock().unwrap().len(), 1);
}

/// Without `net.fetch` lines the module cannot load the capability, so no request goes out.
#[test]
fn a_module_without_fetch_grants_has_no_http_capability() {
    let (mut carrier, transport) = carrier(&[]);
    let args = Value::list(vec![Value::str("https://api.example.test/items")]).to_bytes();
    let err = carrier.invoke_bytes("save", &args).unwrap_err().to_string();
    assert!(err.contains("fetch"), "{err}");
    assert!(transport.0.lock().unwrap().is_empty());
}

#[test]
fn replaying_a_durable_send_never_issues_http() {
    let (mut carrier, transport) = carrier(&["net.fetch https://api.example.test"]);
    let url = Value::str("https://api.example.test/items");
    let denied = Reply::Called(Ok(Value::str("refused:outside_grant").to_bytes()));
    for recovery in [Recovery::Idempotent, Recovery::Unknown] {
        let mut send = issued("saved", "save", vec![url.clone()]);
        send.capability = ReplyEpoch::default().issue_durable(1, 2, 3, recovery).0;
        let ordinary = carrier.answer(&send, send.capability.kind());
        let replay = carrier
            .start_local_answer(&send, send.capability.kind())
            .take_reply();
        let requests = transport.0.lock().unwrap();
        assert!(requests.is_empty(), "{recovery:?} sent {requests:?}");
        assert_eq!(ordinary, denied);
        assert_eq!(replay.as_ref(), Some(&denied));
    }
}
