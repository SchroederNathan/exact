#[test]
fn large_bodies_compare_the_full_wire_without_a_deep_slice_pattern() {
    let mut source = String::from("component App:\n  state n = 0\n  action run:\n");
    source.push_str(&"    focus(\"inbox\")\n".repeat(2000));
    source.push_str("  view:\n    button press=run:\n      text n.toString()\n");
    let plan = contract::compile(&source).unwrap();
    let mut longest: &[u8] = &[];
    plan.each_code(&mut |row| {
        if row.len as usize > longest.len() {
            longest = plan.code(row);
        }
    });
    assert!(longest.len() > 18_000);
    let links = exact_core_link::emit_appkit(&plan, false, false, true, false).unwrap();
    let guard = |bytes: &[u8]| format!("_ if wire == b\"{}\" => ", bytes.escape_ascii());
    assert!(links.contains(&guard(longest)));
    let mut changed = longest.to_vec();
    *changed.last_mut().unwrap() ^= 1;
    assert!(!links.contains(&guard(&changed)));
    assert!(!links.contains(&format!("{longest:?} =>")));
}

#[test]
fn large_plans_index_the_exact_bytes_of_each_distinct_body_in_order() {
    use std::{collections::BTreeSet, fmt::Write};

    let mut source = String::from("component App:\n  state n = 0\n  action pick(v: number):\n    n = v\n  view:\n    column:\n");
    for i in (0..320).rev().chain([42, 42]) {
        writeln!(source, "      button \"Pick\" press=pick({i})").unwrap();
    }
    let plan = contract::compile(&source).unwrap();
    let mut bodies = BTreeSet::new();
    plan.each_code(&mut |row| {
        if row.len != 0 {
            bodies.insert(plan.code(row));
        }
    });
    assert!(bodies.len() >= 320);
    let links = exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap();
    let (_, rows) = links
        .split_once("static BODIES:")
        .expect("indexed release bodies");
    let (rows, tail) = rows.split_once("        ];").unwrap();
    let mut entries = rows.lines().skip(1);
    for bytes in bodies {
        let key = format!("(b\"{}\", &[", bytes.escape_ascii());
        assert_eq!(entries.next().map(str::trim), Some(key.as_str()));
        let code = exact_core_eval::linked_body(bytes).unwrap();
        for step in code.lines().skip(1).take_while(|line| *line != "]") {
            assert_eq!(entries.next(), Some(step));
        }
        assert_eq!(entries.next(), Some("]),"));
    }
    assert!(entries.next().is_none());
    assert!(tail.contains("binary_search_by"));
}
