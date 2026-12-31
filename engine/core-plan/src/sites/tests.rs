use super::*;

#[test]
fn open_styles_search_the_strings_once() {
    let plan = contract::compile(
        r#"component App:
  state space = 1
  view:
    text "Probe" padding=(space+1)
"#,
    )
    .unwrap();
    let visits = core::cell::Cell::new(0);
    let test = word_test(&plan, |word| {
        visits.set(visits.get() + usize::from(word == "Probe"));
        false
    });
    let styles = plan
        .bindings
        .iter()
        .filter(|b| b.kind == BindingKind::Style);
    let open = styles.filter(|b| {
        assert!(!test(b));
        crate::binding_closed_values(&plan, b, |_| Some(())).is_none()
    });
    assert_eq!(open.count(), 4, "one for each side");
    assert_eq!(visits.get(), 1);
}

#[test]
fn a_literal_property_is_the_last_binding_of_its_own_node() {
    use exact_plan::{asm::Asm, builder::PlanBuilder};
    let mut b = PlanBuilder::new(0, 1);
    let [first, last, width] =
        ["template@2x", "template@3x", "-exact-grouped-symbol-width"].map(|word| {
            let word = b.str(word);
            let mut code = Asm::new();
            code.str(word);
            b.code(code)
        });
    let mut computed = Asm::new();
    let word = b.str("computed");
    computed.str(word).str(word).simple(Opcode::Concat);
    let computed = b.code(computed);
    let tag = |expr| BindingsRow {
        kind: BindingKind::Prop,
        id: PropId::SemanticTag as u16,
        expr,
        written: true,
    };
    let style = BindingsRow {
        kind: BindingKind::Style,
        ..tag(last)
    };
    for bindings in [
        &[tag(first), tag(last), style][..],
        &[style],
        &[tag(first), tag(computed)],
        &[],
        &[tag(first)],
    ] {
        b.node(NodeType::View as u8, None, None, 0, bindings, &[], None);
    }
    let symbol = BindingsRow {
        id: StyleId::Width as u16,
        expr: width,
        written: false,
        ..style
    };
    b.node(
        NodeType::Image as u8,
        None,
        None,
        0,
        &[tag(first), symbol],
        &[],
        None,
    );
    let plan = b.plan();
    let tags: Vec<_> = plan
        .nodes
        .iter()
        .map(|node| literal_text(plan, &node, PropId::SemanticTag))
        .collect();
    assert_eq!(
        tags,
        [
            Some("template@3x"),
            None,
            None,
            None,
            Some("template@2x"),
            Some("template@2x")
        ]
    );

    #[cfg(not(exact_core_no_std))]
    for (host, symbol) in [
        (crate::AdmissionHost::UIKit, 8),
        (crate::AdmissionHost::AppKit, 2 << 14),
    ] {
        let rows = crate::presentation::resolve_for(plan, None, host);
        let edges: Vec<_> = rows
            .iter()
            .map(|(id, row)| (*id, row.grouped_edges))
            .collect();
        assert_eq!(edges, [(0, 3 << 14), (4, 2 << 14), (5, symbol)]);
    }
}
