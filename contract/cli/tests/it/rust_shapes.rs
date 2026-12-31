//! `contract rust` (LLP 1054.000 R4): a struct per shape, its fields in
//! declaration order, converting to and from the runner's positional record.

use super::diagnostics::App;
use std::process::Command;

fn rust_cli(app: &App) -> Command {
    let mut cli = Command::new(env!("CARGO_BIN_EXE_contract"));
    cli.current_dir(&app.0).args(["rust", "app.contract"]);
    cli
}

const CONTRACT: &str = r#"
type Author = {
  handle: string,
  displayName: string,
}

type Post = {
  text: string,
  type: string,
  likeCount: number,
  liked: bool,
  author: Author,
  tags: string[],
  reply: Author?,
}

component App:
  resource posts = feed() as shape Post[]
  view:
    text `${posts.length}`
"#;

#[test]
fn a_struct_per_shape_in_declaration_order() {
    let rust = contract::rust(&contract::compile(CONTRACT).unwrap(), &Default::default()).unwrap();
    let post = &rust[rust.find("pub struct Post {").unwrap()..];
    let post = &post[..post.find('}').unwrap()];
    let fields: Vec<&str> = post.lines().skip(1).map(str::trim).collect();
    assert_eq!(
        fields,
        [
            "pub text: ::std::string::String,",
            "pub r#type: ::std::string::String,",
            "pub like_count: ::core::primitive::f64,",
            "pub liked: ::core::primitive::bool,",
            "pub author: Author,",
            "pub tags: ::std::vec::Vec<::std::string::String>,",
            "pub reply: ::core::option::Option<Author>,",
        ]
    );
    assert!(rust.contains(
        "pub struct Author {\n    pub handle: ::std::string::String,\n    pub display_name: ::std::string::String,\n}"
    ));
    // The record is written in that order, and read back field by field.
    let to = &rust[rust.find("impl ContractValue for Post").unwrap()..];
    let order: Vec<usize> = [
        "self.text",
        "self.r#type",
        "self.like_count",
        "self.liked",
        "self.author",
        "self.tags",
        "self.reply",
    ]
    .iter()
    .map(|f| to.find(f).unwrap())
    .collect();
    assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?}");
    let read = to
        .find("let field2 = ContractValue::from_value(&fields[2])?;")
        .unwrap();
    let build = to.find("Some(Self {").unwrap();
    assert!(read < build && to[build..].contains("like_count: field2,"));
}

#[test]
fn a_shape_may_take_a_name_rust_predefines() {
    // Each struct shadows the prelude's name in the module it is included
    // into, so the generated code spells Rust's own by its path.
    let source = "type Option = {\n  values: string[],\n  result: Result?,\n}\ntype Result = {\n  all: Vec[],\n}\ntype Vec = {\n  first: String?,\n}\ntype String = {\n  count: number,\n}\ntype From = {\n  flag: bool,\n}\ntype str = {\n  x: number,\n}\ncomponent App:\n  state row = Option(values=[], result=none)\n  view:\n    text \"x\"\n";
    let rust = contract::rust(&contract::compile(source).unwrap(), &Default::default()).unwrap();
    for name in ["Option", "Result", "Vec", "String", "From", "str"] {
        assert!(rust.contains(&format!("pub struct {name} {{")), "{name}");
    }
    assert!(rust.contains(
        "pub struct Option {\n    pub values: ::std::vec::Vec<::std::string::String>,\n    pub result: ::core::option::Option<Result>,\n}"
    ));
    assert!(rust.contains("pub all: ::std::vec::Vec<Vec>,"));
    assert!(rust.contains("pub first: ::core::option::Option<String>,"));
    // No struct here is generic and none is a trait: a bare generic or
    // trait use of these names would mean the shape, and not compile.
    for bare in [
        "Option<",
        "Result<",
        "Vec<",
        "From<",
        "TryFrom<",
        "Sized",
        "&'static str",
    ] {
        let unqualified = rust
            .match_indices(bare)
            .filter(|(at, _)| !rust[..*at].ends_with(|c: char| c == ':' || c.is_alphanumeric()))
            .count();
        assert_eq!(unqualified, 0, "bare `{bare}` in:\n{rust}");
    }
    let source = "type ContractValue = {\n  x: number,\n}\ncomponent App:\n  state row = ContractValue(x=1)\n  view:\n    text \"x\"\n";
    let error =
        contract::rust(&contract::compile(source).unwrap(), &Default::default()).unwrap_err();
    assert!(
        error.contains("ContractValue") && error.contains("rename"),
        "{error}"
    );
}

#[test]
fn rust_names_escape_keywords_and_refuse_colliding_fields() {
    let source = "type type = {\n  value: number,\n}\ncomponent App:\n  state row = type(value=1)\n  view:\n    text \"x\"\n";
    let rust = contract::rust(&contract::compile(source).unwrap(), &Default::default()).unwrap();
    assert!(rust.contains("pub struct r#type {"));
    assert!(rust.contains("impl ContractValue for r#type {"));
    let source = "type Row = {\n  a-b: number,\n  a_b: number,\n}\ncomponent App:\n  state row = Row(a-b=1, a_b=2)\n  view:\n    text \"x\"\n";
    let error =
        contract::rust(&contract::compile(source).unwrap(), &Default::default()).unwrap_err();
    assert!(
        error.contains("a-b") && error.contains("a_b") && error.contains("Row"),
        "{error}"
    );
}

#[test]
fn both_rust_printers_refuse_type_names_that_collide_in_one_scope() {
    use exact_plan::{builder::PlanBuilder, TypesId};
    let source = "type A-B = {\n  x: number,\n}\ntype A_B = {\n  y: string,\n}\ncomponent App:\n  state one = A-B(x=1)\n  state two = A_B(y=\"two\")\n  view:\n    text \"x\"\n";
    let plan = contract::compile(source).unwrap();
    let check = |result: Result<String, String>| {
        let error = result.unwrap_err();
        assert!(error.contains("A-B") && error.contains("A_B"), "{error}");
    };
    check(contract::rust(&plan, &Default::default()));
    for separate in [false, true] {
        let mut b = PlanBuilder::from_plan(plan.clone());
        for (name, extension) in [
            ("A-B", "one"),
            ("A_B", if separate { "two" } else { "one" }),
        ] {
            let ty = TypesId(
                plan.types
                    .iter()
                    .position(|t| plan.str(t.name) == name)
                    .unwrap() as u32,
            );
            let source = b.source(name, &[], ty);
            b.module(
                source,
                (extension, extension),
                name,
                false,
                false,
                "never",
                "",
                "{}",
            );
        }
        let binding = contract::module_rust(&b.finish().unwrap());
        if separate {
            assert_eq!(binding.unwrap().matches("pub struct A_B {").count(), 2);
        } else {
            check(binding);
        }
    }
}

#[test]
fn both_rust_printers_use_camel_case_for_scoped_shape_names() {
    use exact_plan::{builder::PlanBuilder, TypesId};

    let source = "type Point__geometry_file_2 = {\n  x: number,\n}\ntype Rect__geometry_file_2 = {\n  points: option<Point__geometry_file_2>[],\n}\ncomponent App:\n  resource rect = load() as shape Rect__geometry_file_2\n  view:\n    text \"x\"\n";
    let plan = contract::compile(source).unwrap();
    let mut b = PlanBuilder::from_plan(plan.clone());
    let ty = TypesId(
        plan.types
            .iter()
            .position(|t| plan.str(t.name) == "Rect__geometry_file_2")
            .unwrap() as u32,
    );
    let source = b.source("bounds", &[], ty);
    b.module(
        source,
        ("geometry", "@fixture/geometry"),
        "bounds",
        false,
        false,
        "never",
        "",
        "{}",
    );
    for rust in [
        contract::rust(&plan, &Default::default()).unwrap(),
        contract::module_rust(&b.finish().unwrap()).unwrap(),
    ] {
        for expected in [
            "pub struct PointGeometryFile2 {",
            "pub struct RectGeometryFile2 {",
            "pub points: ::std::vec::Vec<::core::option::Option<PointGeometryFile2>>",
        ] {
            assert!(rust.contains(expected), "{expected}\n{rust}");
        }
    }
    let source = "type Point__geometry = {\n  x: number,\n}\ntype PointGeometry = {\n  y: number,\n}\ncomponent App:\n  view:\n    text \"x\"\n";
    let error =
        contract::rust(&contract::compile(source).unwrap(), &Default::default()).unwrap_err();
    assert!(
        error.contains("Point__geometry") && error.contains("PointGeometry"),
        "{error}"
    );
}

#[allow(dead_code)]
mod generated {
    include!("rust_shapes/sources.rs.txt");
}

fn dispatches_typed_sources() {
    use exact_data_seam::{DataError, DataSource, Value};
    use exact_engine_api::{CallFailureKind, Reply};
    use exact_engine_carrier::Adapter;
    use generated::{dispatch_source, Hud, Sources};

    struct App(&'static str);
    impl Sources for App {
        fn load_stats(&mut self, arg0: String, arg1: f64) -> Result<Hud, String> {
            if arg1 < 0.0 {
                return Err("negative".into());
            }
            Ok(Hud {
                score: if arg0 == "nan" {
                    f64::from_bits(0x7ff8_0000_0000_0001)
                } else {
                    arg1
                },
                label: arg0,
                note: (arg1 == 0.0).then(|| "🗒".into()),
                tags: vec!["x".into()],
            })
        }
    }
    impl DataSource for App {
        exact_data_seam::typed_sources!(generated);

        fn grants(&self) -> &str {
            self.0
        }
    }
    struct ViaValue;
    impl DataSource for ViaValue {
        fn query(&mut self, name: &str, args: &[Value]) -> Result<Value, DataError> {
            App("").query(name, args)
        }
    }
    let call = |name: &str, args: &[Value]| {
        let encoded = Value::list(args.to_vec()).to_bytes();
        let reply = Adapter(App("")).answer(name, &encoded);
        assert_eq!(reply, Adapter(ViaValue).answer(name, &encoded));
        let answer = dispatch_source(&mut App(""), name, args);
        match &answer {
            Ok(value) => assert_eq!(reply, Reply::Called(Ok(value.to_bytes()))),
            Err(_) => {
                let Reply::Called(Err(failure)) = reply else {
                    panic!("{reply:?}")
                };
                let expected = match (name, args) {
                    ("other", _) => CallFailureKind::UnknownSource,
                    (_, [_, Value::Number(_)]) => CallFailureKind::Unavailable,
                    _ => CallFailureKind::BadArguments,
                };
                assert_eq!(failure.kind, expected);
            }
        }
        answer
    };
    call("loadStats", &[Value::str("café"), Value::Number(-0.0)]).unwrap();
    let nan = call("loadStats", &[Value::str("nan"), Value::Number(1.0)]).unwrap();
    assert!(Value::from_bytes(&nan.to_bytes()).is_err());
    let args = Value::list(vec![Value::str("a"), Value::Number(1.0)]);
    assert!(matches!(
        Adapter(App("secret.keep token")).answer("loadStats", &args.to_bytes()),
        Reply::Called(Err(failure)) if failure.kind == CallFailureKind::Unavailable
    ));
    let invalid = Value::list(vec![Value::str("a"), Value::Number(f64::NAN)]);
    assert!(matches!(
        Adapter(App("")).answer("loadStats", &invalid.to_bytes()),
        Reply::Called(Err(failure)) if failure.kind == CallFailureKind::BadArguments
    ));
    let answer = call("loadStats", &[Value::str("a"), Value::Number(2.0)]).unwrap();
    assert_eq!(
        answer,
        Value::record(vec![
            Value::Number(2.0),
            Value::str("a"),
            Value::Option(None),
            Value::list(vec![Value::str("x")]),
        ])
    );
    assert_eq!(Hud::try_from(&answer).unwrap().label, "a");
    for (name, args, error) in [
        ("loadStats", vec![], "expects 2 args, got 0"),
        (
            "loadStats",
            vec![Value::str("a"), Value::Bool(true)],
            "arg 1 type mismatch",
        ),
        (
            "loadStats",
            vec![Value::str("a"), Value::Number(-1.0)],
            "negative",
        ),
        ("other", vec![], "unknown source `other`"),
    ] {
        let refused = call(name, &args).unwrap_err();
        assert!(refused.contains(error), "{refused}");
    }
}

#[test]
fn llp1260_rust_plan_value_typed_sources_and_zero_dep_json() {
    let src = r#"type Hud = {
  score: number,
  label: string,
  note: string?,
  tags: string[],
}
component App:
  resource stats = loadStats("a", 2) as shape Hud
  view:
    text stats.label
"#;
    let plan = contract::compile(src).unwrap();

    let run = |command: &mut Command| {
        let out = command.output().unwrap();
        assert!(
            out.status.success(),
            "{command:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let app = App::new();
    app.write("app.contract", src);
    let dir = &app.0;
    let rust = || rust_cli(&app);
    assert_eq!(
        run(&mut rust()),
        contract::rust(&plan, &Default::default()).unwrap()
    );
    for flags in [&["--sources", "--sources"][..], &["--check"]] {
        assert_eq!(rust().args(flags).output().unwrap().status.code(), Some(2));
    }
    let generated = run(rust().arg("--sources"));
    // The compiled copy below is what the command prints.
    assert_eq!(generated, include_str!("rust_shapes/sources.rs.txt"));
    dispatches_typed_sources();

    // Compile without external crates and check escaping, null and NaN.
    let json_code = contract::rust_json(&plan, &Default::default()).unwrap();
    assert!(!json_code.contains("exact_plan"), "{json_code}");
    assert!(!json_code.contains("exact_data_seam"), "{json_code}");
    assert!(!json_code.contains("serde"), "{json_code}");

    let rs = dir.join("hud_json.rs");
    let bin = dir.join("hud_json_bin");
    std::fs::write(
        &rs,
        format!(
            "{json_code}\n\
             fn main() {{\n\
                 let h = Hud {{ score: 42.0, label: \"a\\\"b\\\\c\\x00d\\u{{2028}}e\\u{{2029}}\".into(), note: None, tags: vec![\"x\".into()] }};\n\
                 let mut buf = String::new();\n\
                 h.write_json(&mut buf).unwrap();\n\
                 assert_eq!(buf, r#\"{{\"score\":42,\"label\":\"a\\\"b\\\\c\\u0000d\\u2028e\\u2029\",\"note\":null,\"tags\":[\"x\"]}}\"#);\n\
                 let bad = Hud {{ score: f64::NAN, ..Default::default() }};\n\
                 let mut bad_buf = String::new();\n\
                 assert!(bad.write_json(&mut bad_buf).is_err());\n\
             }}\n"
        ),
    )
    .unwrap();
    run(Command::new("rustc")
        .arg("--edition=2021")
        .arg(&rs)
        .arg("-o")
        .arg(&bin));
    run(&mut Command::new(&bin));
}

#[test]
fn source_dir_writes_the_app_calls_and_types_without_the_view() {
    use exact_plan::Plan;
    let source = r#"type Page = { platform: string }

type Row = {
  id: string = "Acre",
  level: enum<"low", "high">,
  tags: string[3],
}

source remote() as shape Row[]
  url "https://example.com/rows"

component App:
  resource page = exactPage() as shape Page
  resource rows = remote()
  resource stats = loadStats("a", 2) as shape Row
  resource names = listRows() as shape Row[]
  view:
    text `${page.platform} ${rows.length} ${stats.id} ${names.length} a string of the view`
"#;
    let app = App::new();
    app.write("app.contract", source);
    let rust = |args: &[&str]| rust_cli(&app).args(args).output().unwrap();
    let written = |name: &str| std::fs::read(app.0.join("out/worker").join(name)).unwrap();
    let with_dir = ["--sources", "--source-dir", "out/worker"];

    let first = rust(&with_dir);
    assert!(first.status.success(), "{first:?}");
    assert_eq!(first.stdout, rust(&["--sources"]).stdout);
    let printed = String::from_utf8(first.stdout).unwrap();
    assert!(printed.contains("fn load_stats("), "{printed}");
    assert!(!printed.contains("fn exact_page("), "{printed}");

    let bytes = written("sources.plan");
    let schema = Plan::decode(&bytes).unwrap();
    let (plan, _) = contract::compile_path_for_rust(&app.0.join("app.contract")).unwrap();
    let names = ["listRows", "loadStats"];
    assert_eq!(exact_core_plan::app_sources(&schema), names);
    assert_eq!(written("sources.json"), br#"["listRows","loadStats"]"#);
    // Compare the generated worker ABI, independent of each Plan's table ids.
    let bindings = |p: &Plan| {
        let standalone = p.types.iter().map(|t| p.str(t.name).to_owned()).collect();
        let opts = contract::RustOptions {
            emit_sources: true,
            emit_value: true,
            ..Default::default()
        };
        contract::rust_with_options(p, &standalone, &opts).unwrap()
    };
    assert_eq!(bindings(&schema), bindings(&plan));

    let [list, stats] = schema.sources.as_slice() else {
        panic!("expected the two app sources");
    };
    assert_eq!(schema.type_(list.ty).elem, Some(stats.ty));
    let field = |name| {
        schema
            .type_(stats.ty)
            .fields
            .iter()
            .find(|&id| schema.str(schema.field(id).name) == name)
            .unwrap()
    };
    let d = schema.default_for(field("id")).unwrap();
    assert_eq!(schema.str(d.literal), "Acre");
    let tags = schema.field(field("tags")).ty;
    assert_eq!(schema.list_maximum(tags).unwrap().get(), 3);
    let level = schema.type_(schema.field(field("level")).ty);
    let words: Vec<_> = level
        .fields
        .iter()
        .map(|i| schema.str(schema.field(i).name))
        .collect();
    assert_eq!(words, ["low", "high"]);
    assert!(schema.nodes.is_empty() && schema.fetches.is_empty());
    assert!(!schema.strings.iter().any(|s| s.contains("of the view")));

    let publish = |source: &str| {
        app.write("app.contract", source);
        let output = rust(&with_dir);
        assert!(output.status.success(), "{output:?}");
        written("sources.plan")
    };
    let view = format!("type Pane = {{ expanded: bool }}\n\n{source}")
        .replace("  view:", "  state pane = Pane(expanded=true)\n  view:")
        .replace("of the view", "of the view ${pane.expanded}");
    assert!(
        bytes == publish(&view),
        "View state changed the worker Plan"
    );
    assert_ne!(bytes, publish(&source.replace("Acre", "Bluff")));
    app.write("app.contract", source);

    std::fs::write(app.0.join("out/worker/sources.plan"), "stale").unwrap();
    let index = app.0.join("out/worker/sources.json");
    std::fs::remove_file(&index).unwrap();
    std::fs::create_dir(&index).unwrap();
    assert!(!rust(&with_dir).status.success());
    assert_eq!(written("sources.plan"), b"stale");
    assert!(index.is_dir());

    std::fs::remove_dir(&index).unwrap();
    std::fs::write(&index, "stale").unwrap();
    let with_output = |path: &str| rust(&[&with_dir[..], &["-o", path]].concat());
    for path in [
        "missing/shapes.rs",
        "out/worker/sources.json",
        "out/worker/sources.plan",
    ] {
        let refused = with_output(path);
        assert_eq!(refused.status.code(), Some(1), "{path}: {refused:?}");
        assert_eq!(written("sources.plan"), b"stale", "{path}");
        assert_eq!(written("sources.json"), b"stale", "{path}");
    }
    let retry = with_output("shapes.rs");
    assert!(
        retry.status.success() && retry.stdout.is_empty(),
        "{retry:?}"
    );
    assert_eq!(
        std::fs::read(app.0.join("shapes.rs")).unwrap(),
        printed.as_bytes()
    );
    assert_eq!(written("sources.plan"), bytes);
    assert_eq!(written("sources.json"), br#"["listRows","loadStats"]"#);

    for args in [
        &["--source-dir", "other"][..],
        &["--sources", "--source-dir"],
        &["--sources", "--source-dir", ""],
        &[
            "--sources",
            "--source-dir",
            "other",
            "--source-dir",
            "other",
        ],
    ] {
        assert_eq!(rust(args).status.code(), Some(2), "{args:?}");
    }
    assert!(!app.0.join("other").exists());
    assert!(!app.0.join("sources.plan").exists());
}
