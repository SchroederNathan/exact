use exact_core_eval::{
    equal, equivalent, lower, native_props, run, strings, Scope, Scratch, Step, Trap,
};
use exact_plan::asm::Asm;
use exact_plan::builder::PlanBuilder;
use exact_plan::{DerivesId, Opcode, Plan, RegionKind, SlotsId, Stdlib, TypeKind, Value};
use std::cmp::Ordering;
use std::rc::Rc;

struct TestScope {
    slots: Vec<Value>,
    derives: Vec<Rc<[Step]>>,
}

impl TestScope {
    fn new(slots: Vec<Value>) -> Self {
        Self {
            slots,
            derives: Vec::new(),
        }
    }
}

impl Scope for TestScope {
    fn component_prop(
        &mut self,
        _: &Plan,
        _: u32,
        _: usize,
        _: usize,
    ) -> Result<Option<Value>, Trap> {
        panic!("A plan with no component definitions should skip the prop lookup")
    }

    fn slot(&mut self, slot: SlotsId, pc: usize) -> Result<Value, Trap> {
        self.slots
            .get(slot.0 as usize)
            .cloned()
            .ok_or(Trap::Malformed { pc })
    }
    fn executable(&self, id: u32) -> Option<Rc<[Step]>> {
        self.derives.get(id as usize).cloned()
    }
    fn cut(&self, region: Option<u32>) -> Option<u16> {
        // The scope sits in the first arm's only frame.
        match region {
            Some(0) => Some(0),
            None => Some(1),
            _ => None,
        }
    }
}

fn test_plan() -> (Plan, SlotsId, SlotsId) {
    let mut b = PlanBuilder::new(0, 1);
    let ty_num = b.primitive(TypeKind::Number);
    let ty_str = b.primitive(TypeKind::String);
    let init_n = b.constant(&Value::Number(0.0));
    let init_s = b.constant(&Value::str(""));
    let s0 = b.slot("s0", ty_num, init_n);
    let s1 = b.slot("s1", ty_str, init_s);
    let empty_code = b.code(Asm::new());
    let yes = b.constant(&Value::Bool(true));
    let (_, arms) = b.region(RegionKind::When, None, None, 0, yes, empty_code, 2);
    for (name, owner) in [("d0", None), ("d1", Some(arms[0])), ("d2", None)] {
        let id = b.derive(name, ty_num, empty_code);
        b.set_derive_unsettled(id, owner);
    }
    (b.finish().unwrap(), s0, s1)
}

/// Even a discarded measurement or navigation refusal belongs to each reader.
#[test]
fn a_call_in_a_nested_derive_can_rule_out_sharing() {
    for call in [Stdlib::Floor, Stdlib::Frame, Stdlib::Measure, Stdlib::Push] {
        let mut b = PlanBuilder::new(0, 1);
        let ty = b.primitive(TypeKind::Number);
        let mut body = Asm::new();
        for _ in 0..call.arity() {
            body.number(1.);
        }
        body.call(call).op(Opcode::Pop, &[]).number(2.);
        let body = b.code(body);
        let inner = b.derive("inner", ty, body);
        b.set_derive_unsettled(inner, None);
        let mut body = Asm::new();
        body.load_derive(inner).call(Stdlib::Floor);
        let body = b.code(body);
        let outer = b.derive("outer", ty, body);
        b.set_derive_unsettled(outer, None);
        let mut reader = Asm::new();
        reader
            .load_derive(outer)
            .load_derive(outer)
            .simple(Opcode::Add);
        let reader = b.code(reader);
        b.derive("reader", ty, reader);
        let plan = b.finish().unwrap();
        assert_eq!(
            exact_core_eval::shares(&plan),
            call == Stdlib::Floor,
            "{call:?}"
        );
    }
}

/// A calculation without calls shares only when it opens with a repeated input,
/// and only while the walk of its inputs stays short.
#[test]
fn a_repeated_input_shares_a_short_calculation() {
    let shares = |open: fn(&mut Asm, DerivesId), additions| {
        let mut b = PlanBuilder::new(0, 1);
        let ty = b.primitive(TypeKind::Number);
        let one = b.constant(&Value::Number(1.));
        let input = b.derive("input", ty, one);
        b.set_derive_unsettled(input, None);
        let mut body = Asm::new();
        open(&mut body, input);
        for _ in 0..additions {
            body.number(1.).simple(Opcode::Add);
        }
        let body = b.code(body);
        let total = b.derive("total", ty, body);
        b.set_derive_unsettled(total, None);
        let mut reader = Asm::new();
        reader.load_derive(total).load_derive(total);
        reader.simple(Opcode::Add);
        let reader = b.code(reader);
        b.derive("reader", ty, reader);
        exact_core_eval::shares(&b.finish().unwrap())
    };
    let twice = |a: &mut Asm, input| {
        a.load_derive(input).load_derive(input).simple(Opcode::Add);
    };
    let bound = |a: &mut Asm, input| {
        a.load_derive(input).bind_local().load_local(0);
        a.load_local(0).simple(Opcode::Add).drop_local();
    };
    let once = |a: &mut Asm, input| {
        a.load_derive(input);
    };
    assert!(shares(twice, 8) && shares(bound, 8));
    assert!(!shares(once, 8));
    assert!(!shares(twice, 40) && !shares(bound, 40));
}

#[test]
fn a_repeated_body_counts_each_reader() {
    for repeated in [false, true] {
        let mut b = PlanBuilder::new(0, 1);
        let ty = b.primitive(TypeKind::Number);
        let mut floor = Asm::new();
        floor.number(1.).call(Stdlib::Floor);
        let body = b.code(floor);
        let value = b.derive("value", ty, body);
        b.set_derive_unsettled(value, None);
        let mut reader = Asm::new();
        reader.load_derive(value);
        for _ in 0..410 {
            reader.number(1.).simple(Opcode::Add);
        }
        let expr = b.code(reader);
        let style = exact_plan::BindingsRow {
            kind: exact_plan::BindingKind::Style,
            id: 0,
            expr,
            written: true,
        };
        b.node(0, None, None, 0, &[style], &[], None);
        if repeated {
            b.derive("another", ty, expr);
        }
        assert_eq!(exact_core_eval::shares(&b.finish().unwrap()), repeated);
    }
}

#[test]
fn fixed_rounds_the_binary_value_and_decimal_places_whole_units() {
    use exact_plan::Stdlib::{FormatDecimal, ToFixed};

    let (plan, _, _) = test_plan();
    for (function, value, digits, expected) in [
        (ToFixed, 2.5, 0, "3"),
        (ToFixed, -1.25, 1, "-1.3"),
        (ToFixed, 0.375, 2, "0.38"),
        (ToFixed, 1.005, 2, "1.00"),
        (ToFixed, -0.001, 2, "-0.00"),
        (ToFixed, -0.0, 2, "0.00"),
        (ToFixed, 1e21, 2, "1e+21"),
        (FormatDecimal, 1e21, 2, "10000000000000000000.00"),
        (FormatDecimal, -7.0, 3, "-0.007"),
        (FormatDecimal, 2.5, 1, ""),
    ] {
        let args = [Value::Number(value), Value::Number(f64::from(digits))];
        let result = exact_core_eval::format::formatting(function, &args, &plan);
        assert_eq!(
            result,
            Some(Value::str(expected)),
            "{function:?}({value}, {digits})"
        );
    }
}

#[test]
fn growing_stacks_isolate_derives_and_callbacks() {
    let (plan, s0, _) = test_plan();
    let mut a = Asm::new();
    for i in 0..20 {
        a.number(i as f64);
    }
    a.list(20);
    let list_steps = lower(&a.finish()).unwrap();
    let mut scope = TestScope::new(vec![Value::Number(7.0), Value::str("ok")]);
    let got = run(&list_steps, &plan, &mut scope).unwrap();
    assert_eq!(
        got,
        Value::list((0..20).map(|i| Value::Number(i as f64)).collect())
    );

    let mut a = Asm::new();
    for i in 1..=6 {
        a.number(i as f64).bind_local();
    }
    a.load_local(0);
    for i in 1..6u16 {
        a.load_local(i).simple(Opcode::Add);
    }
    for _ in 0..6 {
        a.drop_local();
    }
    let locals_steps = lower(&a.finish()).unwrap();
    assert_eq!(
        run(&locals_steps, &plan, &mut scope).unwrap(),
        Value::Number(21.0)
    );

    // Leave an unused operand and local in the innermost derive.
    let d0_wire = {
        let mut a = Asm::new();
        a.number(99.0)
            .number(42.0)
            .bind_local()
            .load_slot(s0)
            .number(1.0)
            .simple(Opcode::Add);
        a.finish()
    };
    let d1_wire = {
        let mut a = Asm::new();
        a.load_derive(exact_plan::DerivesId(0))
            .load_derive(exact_plan::DerivesId(0))
            .simple(Opcode::Add);
        a.finish()
    };
    let d2_wire = {
        let mut a = Asm::new();
        a.load_local(0);
        a.finish()
    };
    scope.derives = vec![
        lower(&d0_wire).unwrap().into(),
        lower(&d1_wire).unwrap().into(),
        lower(&d2_wire).unwrap().into(),
    ];

    // Map over [10, 20, 30] calling d1 inside the callback and adding item + index.
    let map_wire = {
        let mut a = Asm::new();
        let end = a.label();
        a.number(10.0)
            .number(20.0)
            .number(30.0)
            .list(3)
            .each_item(Opcode::Map, end)
            .load_local(0)
            .load_local(1)
            .simple(Opcode::Add)
            .load_derive(exact_plan::DerivesId(1))
            .simple(Opcode::Add)
            .place(end);
        a.finish()
    };
    let map_steps = lower(&map_wire).unwrap();
    // Each callback adds its index and twice the derived value of 8.
    assert_eq!(
        run(&map_steps, &plan, &mut scope).unwrap(),
        Value::list(vec![
            Value::Number(26.0),
            Value::Number(37.0),
            Value::Number(48.0),
        ])
    );

    // A derive cannot read a local in its caller.
    let bad_wire = {
        let mut a = Asm::new();
        a.number(5.0)
            .bind_local()
            .load_derive(exact_plan::DerivesId(2))
            .drop_local();
        a.finish()
    };
    assert_eq!(
        run(&lower(&bad_wire).unwrap(), &plan, &mut scope),
        Err(Trap::BadScope { pc: 0, depth: 0 })
    );

    let mut scratch = Scratch::default();
    assert_eq!(
        scratch.run(&list_steps, &plan, &mut scope).unwrap(),
        Value::list((0..20).map(|i| Value::Number(i as f64)).collect())
    );
    assert!(scratch
        .run(&lower(&bad_wire).unwrap(), &plan, &mut scope)
        .is_err());
    assert_eq!(
        scratch.run(&locals_steps, &plan, &mut scope).unwrap(),
        Value::Number(21.0)
    );
}

#[test]
fn concat_equality_and_order_keep_string_and_number_semantics() {
    let (plan, _, s1) = test_plan();
    let long_a = "é😀".repeat(80); // 480 bytes (> 256)
    let long_b = "次-".repeat(60); // 240 bytes
    let eval_concat = |lhs: Value, rhs: Value| {
        let mut a = Asm::new();
        a.load_slot(SlotsId(0)).load_slot(s1).simple(Opcode::Concat);
        let mut scope = TestScope::new(vec![lhs, rhs]);
        run(&lower(&a.finish()).unwrap(), &plan, &mut scope)
    };
    assert_eq!(
        eval_concat(Value::str("hello"), Value::str("")).unwrap(),
        Value::str("hello")
    );
    assert_eq!(
        eval_concat(Value::str(""), Value::str(&long_a)).unwrap(),
        Value::str(&long_a)
    );
    assert_eq!(
        eval_concat(Value::str(&long_a), Value::str("")).unwrap(),
        Value::str(&long_a)
    );
    assert_eq!(
        eval_concat(Value::str("prefix-é😀-"), Value::str("suffix-次")).unwrap(),
        Value::str("prefix-é😀-suffix-次")
    );
    assert_eq!(
        eval_concat(Value::str(&long_a), Value::str(&long_b)).unwrap(),
        Value::str(&format!("{long_a}{long_b}"))
    );

    let inline_s = Value::str("short");
    let shared_s = Value::str_shared_for_tests("short");
    assert_eq!(equal(&inline_s, &shared_s), Some(true));
    assert!(equivalent(&inline_s, &shared_s));
    for n in [f64::NAN, f64::from_bits(0xfff8_0000_0000_0042), -0.0] {
        let option = Value::some(Value::Number(n));
        let row = Value::record(vec![inline_s.clone(), option.clone()]);
        let list = Value::list(vec![row.clone()]);
        for value in [option, row, list] {
            assert_eq!(equal(&value, &value), Some(!n.is_nan()));
            assert!(equivalent(&value, &value));
        }
    }
    assert_eq!(equal(&Value::Number(-0.0), &Value::Number(0.0)), Some(true));
    assert!(!equivalent(&Value::Number(-0.0), &Value::Number(0.0)));

    // UTF-16 order parity across ASCII, multi-byte continuation bytes, BMP U+E000 vs astral
    let samples = [
        "",
        "a",
        "ab",
        "b",
        "é",
        "ê",
        "prefix-é",
        "prefix-ê",
        "\u{D7FF}",
        "\u{E000}",
        "\u{FF5E}",
        "\u{10000}",
        "😀",
        "prefix-\u{E000}",
        "prefix-\u{10000}",
        "0123456789abcdef-é",
        "0123456789abcdef-ê",
        "0123456789abcdef-\u{E000}",
        "0123456789abcdef-\u{10000}",
    ];
    for &x in &samples {
        for &y in &samples {
            let expected: Ordering = x.encode_utf16().cmp(y.encode_utf16());
            assert_eq!(strings::order(x, y), expected, "order({x:?}, {y:?})");
        }
    }
}

#[test]
fn string_stdlib_and_native_props_match_unicode_and_number_edges() {
    let (plan, s0, _) = test_plan();
    let eval_call = |val: Value, f: Stdlib| {
        let mut a = Asm::new();
        a.load_slot(s0).call(f);
        let mut scope = TestScope::new(vec![val]);
        run(&lower(&a.finish()).unwrap(), &plan, &mut scope).unwrap()
    };
    let long_upper = "ABC-DEF-".repeat(40);
    let long_lower = long_upper.to_ascii_lowercase();
    assert_eq!(
        eval_call(Value::str("already-lower"), Stdlib::ToLowerCase),
        Value::str("already-lower")
    );
    assert_eq!(
        eval_call(Value::str("Hello World!"), Stdlib::ToLowerCase),
        Value::str("hello world!")
    );
    assert_eq!(
        eval_call(Value::str(&long_upper), Stdlib::ToLowerCase),
        Value::str(&long_lower)
    );
    assert_eq!(
        eval_call(Value::str(&long_lower), Stdlib::ToUpperCase),
        Value::str(&long_upper)
    );
    assert_eq!(
        eval_call(Value::str("ß"), Stdlib::ToUpperCase),
        Value::str("SS")
    );
    assert_eq!(
        eval_call(Value::str("ΟΣ"), Stdlib::ToLowerCase),
        Value::str("ος")
    );
    assert_eq!(
        eval_call(Value::str("hello"), Stdlib::Length),
        Value::Number(5.0)
    );
    assert_eq!(
        eval_call(Value::str("a😀b"), Stdlib::Length),
        Value::Number(4.0)
    );

    let props = native_props::serialize(&[
        Value::str("n1"),
        Value::Number(-0.0),
        Value::str("n2"),
        Value::Number(f64::NAN),
        Value::str("b"),
        Value::Bool(true),
        Value::str("s"),
        Value::str("a\"b\\c"),
        Value::str("skip"),
        Value::NONE,
        Value::list(vec![
            Value::str("typed"),
            Value::str(r#"{"r":[["x",{"n":1.5e+2}],["y",{"o":{"s":true}}]]}"#),
        ]),
        Value::record(vec![Value::Number(42.0), Value::some(Value::str("ok"))]),
    ])
    .unwrap();
    assert_eq!(
        props,
        r#"{"n1":"0","n2":"NaN","b":"true","s":"a\"b\\c","typed":"{\"x\":42,\"y\":\"ok\"}"}"#
    );
}

#[test]
fn bounds_depth_limit_is_exact_at_64_vs_65() {
    let (plan, s0, _) = test_plan();
    let mut empty_deep = Value::list(vec![]);
    let mut scalar_deep = Value::list(vec![Value::Number(1.0)]);
    for _ in 0..63 {
        empty_deep = Value::list(vec![empty_deep]);
        scalar_deep = Value::list(vec![scalar_deep]);
    }
    let mut a = Asm::new();
    a.load_slot(s0).list(1);
    let steps = lower(&a.finish()).unwrap();

    let mut scope_ok = TestScope::new(vec![empty_deep]);
    assert!(run(&steps, &plan, &mut scope_ok).is_ok());

    let mut scope_too_deep = TestScope::new(vec![scalar_deep]);
    assert_eq!(
        run(&steps, &plan, &mut scope_too_deep),
        Err(Trap::ValueTooDeep { pc: 5 })
    );
}

#[test]
fn missing_jump_target_never_resumes_a_callback() {
    let (plan, _, _) = test_plan();
    let mut scope = TestScope::new(vec![]);
    let steps = [Step {
        run: exact_core_eval::op::jump,
        pc: 0,
        operand: usize::MAX as u64,
    }];
    assert_eq!(run(&steps, &plan, &mut scope), Err(Trap::NoResult));
    assert_eq!(
        exact_core_eval::run_marked(&steps, &[], &plan, &mut scope, &[], |_, _, _, _| Ok(None)),
        Err(Trap::NoResult)
    );
}

#[test]
fn a_short_callback_cannot_use_its_callers_operands() {
    let (plan, _, _) = test_plan();
    let mut scope = TestScope::new(vec![]);
    for call in [true, false] {
        let mut a = Asm::new();
        let end = a.label();
        a.number(9.0)
            .number(2.0)
            .list(1)
            .each_item(Opcode::Map, end)
            .load_local(0);
        let pc = a.position() as usize;
        let trap = if call {
            a.call(Stdlib::Max);
            Trap::Arity { pc, expected: 2 }
        } else {
            a.list(2);
            Trap::StackUnderflow { pc }
        };
        a.place(end);
        assert_eq!(
            run(&lower(&a.finish()).unwrap(), &plan, &mut scope),
            Err(trap)
        );
    }
}

#[path = "../../../layout/api/tests/support/allocations.rs"]
mod allocations;

#[test]
fn property_lookup_allocates_only_the_result_and_checks_the_whole_object() {
    let lookup = |s| native_props::string_property(s, "title");
    let json = r#"{"title":"old","more":[{"title":"\u00E9"},false,1e-3],"title":"新"}"#;
    let (title, count, _, _) = allocations::measure(|| lookup(json));
    assert_eq!(title.as_deref(), Some("新"));
    assert_eq!(count, 1);
    assert_eq!(lookup(r#"{"title":"ok","t\u0069tle":null}"#), None);
    assert_eq!(lookup(r#"{"title":"ok","more":["\uD800"]}"#), None);
    assert_eq!(lookup(r#"{"title":"ok"} null"#), None);
}

#[test]
fn a_filter_copies_the_kept_prefix_only_at_the_first_rejection() {
    let (plan, slot, _) = test_plan();
    let mut wire = Asm::new();
    let end = wire.label();
    wire.load_slot(slot)
        .each_item(Opcode::Filter, end)
        .load_local(0)
        .number(0.)
        .simple(Opcode::Gt)
        .place(end);
    let steps = lower(&wire.finish()).unwrap();
    let filter = |items| {
        let mut scope = TestScope::new(vec![Value::list(items)]);
        allocations::measure(|| run(&steps, &plan, &mut scope).unwrap())
    };
    let (mixed, _, _, _) = filter([1., 2., 0., 3., 0., 4.].map(Value::Number).to_vec());
    assert_eq!(
        mixed,
        Value::list([1., 2., 3., 4.].map(Value::Number).to_vec())
    );
    let (_, one, _, _) = filter(vec![Value::Number(1.)]);
    let (all, many, _, _) = filter(vec![Value::Number(1.); 128]);
    assert_eq!(all, Value::list(vec![Value::Number(1.); 128]));
    assert_eq!(many, one);
}

/// The list is the only allocation: short pieces stand in their values, and a text without the
/// separator is the piece itself. An empty text has no pieces under an empty separator.
#[test]
fn a_split_allocates_only_its_list() {
    let (plan, s0, s1) = test_plan();
    let mut a = Asm::new();
    a.load_slot(s0).load_slot(s1).call(Stdlib::Split);
    let steps = lower(&a.finish()).unwrap();
    let split = |text: &str, separator: &str| {
        let mut scope = TestScope::new(vec![Value::str(text), Value::str(separator)]);
        allocations::measure(|| run(&steps, &plan, &mut scope).unwrap())
    };
    let whole = "a text too long to stand in its value";
    let (value, one, _, _) = split(whole, "\n");
    assert_eq!(value, Value::list(vec![Value::str(whole)]));
    let (value, many, _, _) = split(&"line\n".repeat(63), "\n");
    let mut lines = vec![Value::str("line"); 63];
    lines.push(Value::str(""));
    assert_eq!(value, Value::list(lines));
    assert_eq!(many, one);
    assert_eq!(split("", "").0, Value::list(vec![]));
}

#[test]
fn field_callbacks_share_the_native_loop_and_preserve_traps() {
    let plan = contract::compile(
        r#"type Zone = { enabled: bool }
type Station = { zone: Zone, nearby: Zone[] }
component App:
  state rows: Station[] = []
  derive active = rows.filter(r => r.zone.enabled)
  derive zones = rows.map(r => r.zone)
  derive captured = rows.map(r => r.nearby.map(n => r.zone))
  view:
    text (active.length + zones.length + captured.length).toString()
"#,
    )
    .unwrap();
    let zone = |enabled| Value::record(vec![Value::Bool(enabled)]);
    let row = Value::record(vec![zone(true), Value::list(vec![zone(false)])]);
    for derive in plan.derives.iter() {
        let code = plan.code_at(derive.body);
        let steps = lower(&code).unwrap();
        let plain = exact_core_eval::lower_linked(&code, |op, call| match call {
            Some(f) => exact_core_eval::calls::handler(f),
            None => exact_core_eval::handler(op),
        })
        .unwrap();
        let mut scope = TestScope::new(vec![Value::list(vec![row.clone(); 16])]);
        let mut scratch = Scratch::default();
        scratch.run(&steps, &plan, &mut scope).unwrap();
        let (answer, count, _, _) =
            allocations::measure(|| scratch.run(&steps, &plan, &mut scope).unwrap());
        assert_eq!(answer, run(&plain, &plan, &mut scope).unwrap());
        // An all-kept filter returns the input. A map allocates its buffer and result.
        // A captured row leaves its list to the ordinary callback.
        let limit = match plan.str(derive.name) {
            "active" => 0,
            "zones" => 2,
            _ => usize::MAX,
        };
        assert!(count <= limit, "{count} allocations");
        scope.slots[0] = Value::list(vec![row.clone(), Value::record(vec![])]);
        let expected = run(&plain, &plan, &mut scope).unwrap_err();
        assert_eq!(run(&steps, &plan, &mut scope), Err(expected));
    }
}

#[test]
fn selection_count_uses_includes_equality_and_charges_each_visited_item_once() {
    let source = r#"component App:
  state visible: number[] = []
  state selected: number[] = []
  derive count = visible.filter(id => selected.includes(id)).length
  view:
    text count.toString()
"#;
    let plan = contract::compile(source).unwrap();
    let steps = lower(plan.code(plan.derives[0].body)).unwrap();
    let count = |visible, selected| {
        let mut scope = TestScope {
            slots: vec![Value::list(visible), Value::list(selected)],
            derives: vec![],
        };
        run(&steps, &plan, &mut scope)
    };
    use Value::Number;
    let nan = f64::from_bits(0xfff8_0000_0000_0001);
    assert_eq!(
        count(
            [nan, -0., 2., 2., 8.].map(Number).to_vec(),
            [2., f64::NAN, 2., 0.].map(Number).to_vec()
        ),
        Ok(Number(4.))
    );
    let first = || vec![Number(1.); 65_534];
    assert_eq!(count(vec![Number(1.); 3], first()), Ok(Number(3.)));
    assert_eq!(count(vec![Number(0.); 2], first()), Ok(Number(0.)));
    assert!(matches!(
        count(vec![Number(0.); 3], first()),
        Err(Trap::IterationLimit { .. })
    ));
}

#[test]
fn whole_lists_keep_their_storage_and_charge_their_steps() {
    let (plan, s0, s1) = test_plan();
    let xs = Value::list(vec![Value::Number(-0.0), Value::Number(f64::NAN)]);
    let empty = Value::list(Vec::new());
    let call = |op, left, right| {
        let mut a = Asm::new();
        a.load_slot(s0);
        match op {
            Stdlib::Slice => a.number(-2.0).number(f64::MAX),
            Stdlib::Concat => a.load_slot(s1),
            _ => &mut a,
        };
        a.call(op);
        run(
            &lower(&a.finish()).unwrap(),
            &plan,
            &mut TestScope::new(vec![left, right]),
        )
    };
    for (op, left, right) in [
        (Stdlib::Slice, xs.clone(), Value::Unit),
        (Stdlib::Concat, xs.clone(), empty.clone()),
        (Stdlib::Concat, empty.clone(), xs.clone()),
        (Stdlib::Flat, Value::list(vec![xs.clone()]), Value::Unit),
    ] {
        assert!(exact_core_eval::same(&call(op, left, right).unwrap(), &xs));
    }
    let too_many = vec![Value::Unit; exact_plan::bytecode::MAX_LIST_STEPS as usize + 1];
    assert_eq!(
        call(Stdlib::Concat, empty, Value::list(too_many)),
        Err(Trap::IterationLimit { pc: 10 })
    );
}

#[test]
fn short_circuit_reads_only_the_needed_slots_without_binding_a_local() {
    let plan = contract::compile(
        r#"component App:
  state a = false
  state b = false
  derive both = a && b
  derive either = a || b
  view:
    text "Ready"
"#,
    )
    .unwrap();
    for (index, decisive) in [(0, false), (1, true)] {
        let code = plan.code(plan.derives[index].body);
        assert!(
            exact_plan::bytecode::instructions(code).all(|op| op.unwrap().op != Opcode::BindLocal)
        );
        let steps = lower(code).unwrap();
        let check = |slots| run(&steps, &plan, &mut TestScope::new(slots));
        use Value::Bool;
        assert_eq!(check(vec![Bool(decisive)]), Ok(Bool(decisive)));
        for b in [false, true] {
            assert_eq!(check(vec![Bool(!decisive), Bool(b)]), Ok(Bool(b)));
        }
    }
}

#[test]
fn map_measures_a_shared_row_once_and_charges_every_copy() {
    let (plan, ids, data) = test_plan();
    let mut wire = Asm::new();
    let end = wire.label();
    wire.load_slot(ids);
    let pc = wire.position() as usize;
    wire.each_item(Opcode::Map, end).load_slot(data).place(end);
    let steps = lower(&wire.finish()).unwrap();

    // Each row contributes 512 KiB of text, so 128 reach the 64 MiB limit.
    let page = Value::list(vec![Value::str(&"x".repeat(4096)); 64]);
    let row = Value::list(vec![page.clone(), page]);
    let map = |n| {
        let mut scope = TestScope::new(vec![Value::list(vec![Value::Unit; n]), row.clone()]);
        allocations::measure(|| run(&steps, &plan, &mut scope))
    };
    let (_, one, _, _) = map(1);
    let (result, many, _, _) = map(128);
    let Value::List(rows) = result.unwrap() else {
        panic!()
    };
    assert_eq!(rows.len(), 128);
    assert!(rows.iter().all(|v| exact_core_eval::same(v, &row)));
    assert_eq!(many, one);
    assert!(matches!(map(129).0, Err(Trap::ValueTooLarge {pc: at}) if at == pc));
}

#[test]
fn reusing_a_row_preserves_which_limit_fails_first() {
    let (plan, row, tail) = test_plan();
    let mut wire = Asm::new();
    wire.load_slot(row).list(1).load_slot(tail);
    let pc = wire.position() as usize;
    wire.call(Stdlib::Concat);

    // Three copies exceed the text limit inside a value that is also too deep.
    let shared = Value::list(vec![Value::str(&"x".repeat(512 * 1024)); 64]);
    let mut nested = Value::list(vec![shared.clone(); 3]);
    for _ in 0..62 {
        nested = Value::some(nested);
    }
    let mut scope = TestScope::new(vec![shared, Value::list(vec![nested])]);
    assert_eq!(
        run(&lower(&wire.finish()).unwrap(), &plan, &mut scope),
        Err(Trap::ValueTooLarge { pc })
    );
}

#[test]
fn retention_checks_numbers_inside_and_beside_a_measured_list() {
    let (plan, a, b) = test_plan();
    let mut wire = Asm::new();
    wire.load_slot(a).list(1).load_slot(b).list(2);
    let steps = lower(&wire.finish()).unwrap();
    let mut scratch = Scratch::default();
    let number = Value::Number(f64::from_bits(0xfff8_0000_0000_0001));
    let option = Value::some(number.clone());
    let zero = Value::Number(-0.0);
    for (inside, beside) in [
        (number, zero.clone()),
        (option.clone(), zero.clone()),
        (zero, option),
    ] {
        let mut scope = TestScope::new(vec![Value::list(vec![inside; 64]), beside]);
        let raw = scratch.run(&steps, &plan, &mut scope).unwrap();
        let retained = scratch.run_retained(&steps, &plan, &mut scope).unwrap();
        assert!(!equivalent(&raw, &retained));
        assert!(equivalent(&exact_core_eval::one_nan(raw), &retained));
    }
}

#[test]
fn adjacent_bindings_charge_the_same_list_without_a_second_visit_table() {
    let (plan, slot, _) = test_plan();
    let mut wire = Asm::new();
    wire.load_slot(slot).list(1);
    let steps = lower(&wire.finish()).unwrap();
    let mut scratch = Scratch::default();
    // Warm the stack with a larger collection that the next binding replaces.
    let mut scope = TestScope::new(vec![Value::list(vec![Value::Unit; 128])]);
    scratch.run(&steps, &plan, &mut scope).unwrap();
    let mut read = |value| {
        scope.slots[0] = value;
        let (answer, count, _, _) = allocations::measure(|| scratch.run(&steps, &plan, &mut scope));
        (answer, count)
    };
    let row = Value::list(vec![Value::Unit; 64]);
    let (first, cold) = read(row.clone());
    let (second, warm) = read(row);
    assert_eq!(first.unwrap(), second.unwrap());
    assert!(warm < cold);
    let page = Value::list(vec![Value::str(&"x".repeat(1024)); 1024]);
    read(page.clone()).0.unwrap();
    let large = Value::list(vec![page; 65]);
    assert_eq!(read(large).0, Err(Trap::ValueTooLarge { pc: 5 }));
}

fn callback_paths(code: &[u8]) -> [Vec<Step>; 2] {
    [
        lower(code).unwrap(),
        exact_core_eval::lower_linked(code, |op, _| exact_core_eval::handler(op)).unwrap(),
    ]
}

#[test]
fn a_measured_callback_preserves_retained_numbers_and_depth() {
    let (plan, slot, _) = test_plan();
    for op in [Opcode::Filter, Opcode::Map] {
        let mut wire = Asm::new();
        let end = wire.label();
        wire.load_slot(slot)
            .each_item(op, end)
            .load_local(0)
            .field(u16::from(op == Opcode::Filter))
            .place(end);
        let pc = wire.position() as usize;
        wire.list(1);
        let code = wire.finish();
        for steps in callback_paths(&code) {
            let check = |value| {
                let row = Value::record(vec![value, Value::Bool(true)]);
                TestScope::new(vec![Value::list(vec![row; 64])])
            };
            let mut scope = check(Value::Number(f64::from_bits(0xfff8_0000_0000_0001)));
            let raw = Scratch::default().run(&steps, &plan, &mut scope).unwrap();
            let retained = Scratch::default()
                .run_retained(&steps, &plan, &mut scope)
                .unwrap();
            assert!(!equivalent(&raw, &retained));
            assert!(equivalent(&exact_core_eval::one_nan(raw), &retained));

            let mut child = Value::Unit;
            for _ in 0..(63 - usize::from(op == Opcode::Filter)) {
                child = Value::some(child);
            }
            assert_eq!(
                Scratch::default().run(&steps, &plan, &mut check(child)),
                Err(Trap::ValueTooDeep { pc })
            );
        }
    }
}

#[test]
fn a_whole_unicode_slice_keeps_its_storage() {
    let (plan, _, slot) = test_plan();
    let mut wire = Asm::new();
    wire.load_slot(slot)
        .number(0.)
        .number(f64::MAX)
        .call(Stdlib::Slice);
    let text = Value::str("The whole text includes 漢 and 😀.");
    let mut scope = TestScope::new(vec![Value::Unit, text.clone()]);
    let result = run(&lower(&wire.finish()).unwrap(), &plan, &mut scope).unwrap();
    assert!(exact_core_eval::same(&result, &text));
}

#[test]
fn chained_callbacks_reuse_the_final_size_while_the_result_is_shared() {
    let (plan, slot, _) = test_plan();
    let mut wrap = Asm::new();
    wrap.load_slot(slot).list(1);
    let wrap = lower(&wrap.finish()).unwrap();
    let row = |keep| {
        let flag = Value::Bool(keep);
        let item = Value::record(vec![Value::Number(1.), flag.clone()]);
        Value::record(vec![item, flag])
    };
    let mut rows = vec![row(true); 64];
    rows.push(row(false));
    for ops in [[Opcode::Filter, Opcode::Map], [Opcode::Map, Opcode::Filter]] {
        let mut wire = Asm::new();
        wire.load_slot(slot);
        for op in ops {
            let end = wire.label();
            wire.each_item(op, end)
                .load_local(0)
                .field(u16::from(op == Opcode::Filter))
                .place(end);
        }
        let code = wire.finish();
        for steps in callback_paths(&code) {
            let mut scope = TestScope::new(vec![Value::list(rows.clone())]);
            let mut scratch = Scratch::default();
            let first = scratch.run(&steps, &plan, &mut scope).unwrap();
            let second = scratch.run(&steps, &plan, &mut scope).unwrap();
            // The first result still has a reader. Only the second needs a visit table.
            let mut charge = |value| {
                scope.slots[0] = value;
                allocations::measure(|| scratch.run(&wrap, &plan, &mut scope).unwrap()).1
            };
            let warm = charge(first);
            let cold = charge(second);
            assert!(warm < cold, "{ops:?}: {warm} vs {cold}");
        }
    }
}

#[test]
fn retention_replaces_nested_numbers_and_shares_the_clean_prefix_and_suffix() {
    use exact_core_eval::{one_nan, same, ONE_NAN};
    let dirty = Value::Number(f64::from_bits(0xfff8_0000_0000_0001));
    let clean = Value::list(vec![
        Value::Number(-0.),
        Value::Number(f64::from_bits(ONE_NAN)),
    ]);
    let nested = Value::some(Value::some(Value::record(vec![
        clean.clone(),
        dirty.clone(),
    ])));
    let original = Value::list(vec![
        clean.clone(),
        nested,
        clean.clone(),
        dirty,
        clean.clone(),
    ]);
    let normalized = one_nan(original);
    let expected = Value::Number(f64::from_bits(ONE_NAN));
    let Value::List(items) = &normalized else {
        panic!()
    };
    for i in [0, 2, 4] {
        assert!(same(&items[i], &clean));
    }
    let child = Value::some(Value::some(Value::record(vec![clean, expected.clone()])));
    assert!(equivalent(&items[1], &child));
    assert!(same(&items[3], &expected));
    assert!(same(&normalized, &one_nan(normalized.clone())));
}

#[test]
fn scratch_releases_a_new_list_after_each_binding() {
    let (plan, slot, _) = test_plan();
    let mut wire = Asm::new();
    for _ in 0..64 {
        wire.load_slot(slot);
    }
    wire.list(64);
    let steps = lower(&wire.finish()).unwrap();
    let mut scratch = Scratch::default();
    let mut scope = TestScope::new(vec![Value::Number(-0.)]);
    for run in [Scratch::run, Scratch::run_retained] {
        let Value::List(items) = run(&mut scratch, &steps, &plan, &mut scope).unwrap() else {
            panic!()
        };
        assert_eq!(exact_plan::Items::strong_count(&items), 1);
    }
}
