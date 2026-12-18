use super::*;

fn excluded(plan: &Plan) -> Result<Vec<bool>, String> {
    let probe = Plan::new(plan);
    let mut private = vec![false; plan.actions.len()];
    for (site, node) in plan.nodes.iter().enumerate() {
        if !node.handlers.is_empty() && sensitive(&probe, site, &node) {
            for handler in node.handlers.iter() {
                private[plan.handler(handler).action.0 as usize] = true;
            }
        }
    }
    if !private.iter().any(|&value| value) {
        return Ok(Vec::new());
    }

    let mut graph = Graph::new(plan, false)?;
    let secret = graph.value([]);
    for (id, action) in plan
        .actions
        .iter()
        .enumerate()
        .filter(|(id, _)| private[*id])
    {
        for write in action.writes.iter() {
            graph.edge(secret, plan.write(write).slot.0 as usize);
        }
        let Action { params, frame, .. } = graph.actions[id];
        for param in params..frame {
            graph.edge(secret, param);
        }
    }
    graph.walk(plan)?;
    let mut marked = graph.close(&[secret]);
    marked.truncate(plan.slots.len());
    Ok(marked)
}

#[test]
fn credential_classification_bounds_eighteen_choices() {
    let mut source = String::from("component App\n  state draft = \"\"\n");
    for index in 0..18 {
        source.push_str(&format!("  state flag{index} = false\n"));
    }
    let alternatives = (0..18)
        .map(|index| format!(r#"(flag{index} ? "a" : "b")"#))
        .collect::<Vec<_>>()
        .join(" + ");
    source.push_str(&format!(
        r#"  action edit(value: string)
    draft = value
  view
    input autocomplete=({alternatives}) input=edit aria-label="Draft"
"#
    ));
    let raw = contract::compile(&source).unwrap();
    let (site, node) = raw
        .nodes
        .iter()
        .enumerate()
        .find(|(_, node)| address_payloads::control(node))
        .unwrap();
    let start = std::time::Instant::now();
    let is_credential = credential(&raw, &OnceCell::new(), site, &node);
    let elapsed = start.elapsed();
    eprintln!(
        "Eighteen credential choices: {:.3} ms",
        elapsed.as_secs_f64() * 1_000.
    );
    assert!(!is_credential);
    assert!(elapsed.as_millis() < 50, "{elapsed:?} exceeds 50 ms");
}

#[test]
fn seeded_visit_graph_follows_arguments_branches_and_continuations() {
    let source = r#"
type Reply = {
  value: string,
}
source write(value: string) -> Reply:
  url "https://routes.example/write"
  method "POST"
  body json
component App:
  state draft = ""
  state viaArgument = ""
  state viaBranch = ""
  state viaReply = ""
  state viaPaste = false
  state ordinary = ""
  mutation reply as shape Reply then finish
  action edit(value: string):
    draft = value
  action record(value: string):
    viaArgument = value
    if value.length > 0 && value != "":
      viaBranch = "filled"
    ordinary = "ordinary"
  action request:
    send reply = write(draft)
  action finish:
    viaReply = match reply { case some(answer) => answer.value, case none => "" }
  action pasted:
    viaPaste = true
  view:
    column:
      input type="password" input=edit paste=pasted aria-label="Password"
      button press=record(draft):
        text "Record"
      button press=request:
        text "Request"
"#;
    let read = |source| {
        let compiled = contract::compile(source).unwrap();
        let plan = Plan::new(&compiled);
        plan.slots
            .iter()
            .zip(excluded(&plan).unwrap())
            .filter(|(_, private)| *private)
            .map(|(slot, _)| plan.str(slot.name).to_owned())
            .collect::<Vec<_>>()
    };
    let expected = [
        "draft",
        "viaArgument",
        "viaBranch",
        "viaReply",
        "viaPaste",
        "reply",
    ];
    assert_eq!(read(source), expected);
    let seed = source.replace("send reply = write(draft)", "send reply = write(ordinary)");
    assert_ne!(seed, source);
    assert_eq!(
        read(&seed),
        ["draft", "viaArgument", "viaBranch", "viaPaste"]
    );
}

#[test]
fn seeded_unknown_type_keeps_path_protection_without_refusing_addresses() {
    let source = r#"
routes nav
  home "/"
    item "/items/:id"
component App
  state draft = ""
  state kind = "text"
  action edit(value: string)
    draft = value
  action next
    nav = push(nav, path("item", draft))
  view
    column
      input type="text" input=edit value=draft aria-label="Draft"
      text kind
      button press=next
        text "Next"
"#;
    let mut compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    let (site, node) = plan
        .nodes
        .iter()
        .enumerate()
        .find(|(_, node)| node.node_type == NodeType::TextInput as u8)
        .unwrap();
    let type_binding = node
        .bindings
        .iter()
        .find(|&id| plan.binding(id).id == PropId::Type as u16)
        .unwrap();
    assert!(props::binding(&plan, site, PropId::Autocomplete).is_none());
    assert_eq!(first_sensitive_field(&plan), None);
    let unknown = plan
        .bindings
        .iter()
        .find(|binding| {
            binding.id == PropId::Text as u16
                && exact_plan::bytecode::instructions(plan.code(binding.expr))
                    .flatten()
                    .any(|op| op.op == Opcode::LoadSlot)
        })
        .unwrap()
        .expr;
    compiled.bindings.to_mut()[type_binding.0 as usize].expr = unknown;
    let plan = Plan::new(&compiled);
    assert_eq!(first_sensitive_field(&plan), Some(site));
    assert!(addresses(&plan).unwrap().is_empty());

    let known = source.replace("type=\"text\"", "type=\"password\"");
    let compiled = contract::compile(&known).unwrap();
    assert_eq!(addresses(&Plan::new(&compiled)).unwrap().len(), 1);
}
