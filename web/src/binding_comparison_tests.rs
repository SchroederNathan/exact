use super::*;

#[test]
fn a_list_tracks_the_result_of_a_mode_test() {
    let raw = contract::compile(
        r#"type Settings = { mode: string, stamp: number, note: string? }
type Panel = { settings: Settings, caption: string }
component App:
  state mode = "small"
  state settings = Settings(mode="small", stamp=0, note=none)
  state tag: string? = none
  state panel = Panel(settings=settings, caption="Home")
  derive detail = mode == "detail"
  derive plain = mode != "detail"
  derive large = mode == "large"
  derive label = mode
  derive full = settings.mode == "detail"
  derive caption = settings.mode
  derive group = settings
  derive shown = ["detail", "large"].includes(mode)
  derive folded = !["detail", "large"].includes(mode)
  derive field = ["detail", "large"].includes(settings.mode)
  derive other = ["large", "small"].includes(mode)
  derive position = ["detail", "large"].indexOf(mode)
  derive names = [label, "large"].includes(mode)
  derive phrase = "detail".includes(mode)
  derive many = ["a","b","c","d","e"].includes(mode)
  derive blank = tag == none
  derive tagged = tag != none
  derive name = tag ?? ""
  derive noted = settings.note != none
  derive message = settings.note ?? ""
  derive title = panel.settings.mode
  derive stamp = panel.settings.stamp
  derive both = panel.settings
  derive tiny = mode != "tiny"
  derive narrow = mode == "narrow"
  derive wide = settings.mode != "wide"
  derive prefix = mode.startsWith("detail")
  derive suffix = settings.mode.endsWith("tail")
  derive ending = mode.endsWith("detail")
  action show:
    panel = panel with { settings: settings }
    mode = "detail"
    settings = Settings(mode="detail", stamp=1, note=some("Note"))
    tag = some("Tag")
  view:
    column:
      button "Show" press=show
      for item in [1,2] key=item:
        if detail:
          text label
"#,
    )
    .unwrap();
    let plan = Plan::new(&raw);
    let read = |ids: &[usize]| {
        let scope = Scope::default();
        let bodies = ids.iter().map(|&i| plan.derives[i].body).collect();
        let view = inputs(&plan, bodies, &scope).unwrap();
        let guard = vec![plan.derives[ids[0]].body];
        let members =
            version_inputs(&plan, guard, &scope, Version::Membership(&view), false).unwrap();
        // Only the first test decides which rows a covered list has.
        assert_eq!(members.values, &view[..1]);
        view
    };
    assert_eq!(read(&[0, 1]), [r#"s0==="detail""#]);
    let [detail, large, tiny] = ["detail", "large", "tiny"].map(|s| format!("s0==={s:?}"));
    assert_eq!(read(&[0, 2]), [&*detail, &large]);
    assert_eq!(read(&[0, 2, 23]), [&*detail, &large, &tiny]);
    assert_eq!(read(&[0, 2, 23, 24]), ["s0"]);
    assert_eq!(read(&[0, 2, 3]), ["s0"]);
    assert_eq!(
        read(&[4, 25]),
        [r#"s1?.[0]==="detail""#, r#"s1?.[0]==="wide""#]
    );
    assert_eq!(read(&[0, 3]), ["s0"]);
    assert_eq!(read(&[4]), [r#"s1?.[0]==="detail""#]);
    assert_eq!(read(&[4, 5]), ["s1?.[0]"]);
    assert_eq!(read(&[4, 6]), ["s1"]);
    assert_eq!(read(&[7, 8]), [r#"["detail","large"].indexOf(s0)"#]);
    assert_eq!(read(&[9]), [r#"["detail","large"].indexOf(s1?.[0])"#]);
    assert_eq!(read(&[7, 0]), ["s0"]);
    assert_eq!(read(&[7, 3]), ["s0"]);
    assert_eq!(read(&[7, 10]), ["s0"]);
    assert_eq!(read(&[9, 5]), ["s1?.[0]"]);
    assert_eq!(read(&[7, 11]), read(&[7]));
    assert_eq!(read(&[15, 16]), ["s2===null"]);
    assert_eq!(read(&[15, 17]), ["s2"]);
    assert_eq!(read(&[18]), ["s1?.[2]===null"]);
    assert_eq!(read(&[18, 19]), ["s1?.[2]"]);
    assert_eq!(read(&[18, 6]), ["s1"]);
    assert_eq!(read(&[20]), ["s3?.[0]?.[0]"]);
    assert_eq!(read(&[21]), ["s3?.[0]?.[1]"]);
    for shared in [[20, 21], [22, 20], [20, 22]] {
        assert_eq!(read(&shared), ["s3?.[0]"]);
    }
    for direct in [12, 13, 14] {
        assert_eq!(read(&[direct]), ["s0"]);
    }
    assert_eq!(read(&[26, 26]), [r#"s0.startsWith("detail")"#]);
    assert_eq!(read(&[27]), [r#"s1?.[0].endsWith("tail")"#]);
    assert_eq!(read(&[26, 28]), ["s0"]);
    assert_eq!(read(&[0, 26]), ["s0"]);
    assert_eq!(read(&[26, 3]), ["s0"]);
    assert_eq!(read(&[27, 5]), ["s1?.[0]"]);
    assert_eq!(read(&[27, 6]), ["s1"]);
}

#[test]
fn numeric_tests_keep_the_boundary_until_another_read_needs_the_value() {
    let raw = contract::compile(
        r#"component App:
  state stock = 9
  state enabled = true
  view:
    column:
      text (stock <= 5 ? "Low" : "Ready")
      text (enabled && stock <= 5 ? "Order" : "Wait")
      text (stock > 8 ? "Full" : "Refill")
      text `${stock}`
"#,
    )
    .unwrap();
    let plan = Plan::new(&raw);
    let reads: Vec<_> = plan
        .bindings
        .iter()
        .filter(|b| {
            b.kind == exact_plan::BindingKind::Prop
                && b.id == exact_kernel_style::PropId::Text as u16
        })
        .map(|b| b.expr)
        .collect();
    let keys = |a, b| inputs(&plan, vec![reads[a], reads[b]], &Scope::default()).unwrap();
    assert_eq!(keys(0, 1), ["s0<=5", "s1"]);
    assert_eq!(keys(0, 2), ["s0"]);
    assert_eq!(keys(0, 3), ["s0"]);
}

#[test]
fn an_inline_selection_keeps_other_rows_and_the_other_reads_of_its_expression() {
    use crate::component_factories::component_dom;
    let page = crate::expr_tests::build(
        r#"type Track = { id: number }
component App:
  state picked = 0
  state volume = 2
  action play(id: number):
    picked = id
  action louder:
    volume = volume + 1
  view:
    column:
      button "Louder" press=louder
      for track, i in [Track(id=0), Track(id=1), Track(id=2)] key=track.id:
        button press=play(track.id) aria-pressed=(picked == track.id):
          if i == picked:
            text "Now"
          text (track.id != picked ? "Play" : `Level ${volume}`)
"#,
    )
    .unwrap();
    component_dom::run(
        &component_dom::extract_scripts(&page),
        r#"
const assert = require('node:assert/strict');
const [louder, , second, third] = buttons(root);
const before = third._row;
assert.ok(before);
second.onclick(ev());
assert.deepEqual(walk(root), ['Louder', 'Play', 'Now', 'Level 2', 'Play']);
assert.equal(buttons(root)[3]._row, before);
louder.onclick(ev());
assert.deepEqual(walk(root), ['Louder', 'Play', 'Now', 'Level 3', 'Play']);
"#,
    );
}

#[test]
fn rows_keep_one_label_comparison_until_a_read_needs_the_value() {
    let compiled = contract::compile(
        r#"component App:
  state note = ""
  derive code = note.toLowerCase()
  derive sale = code == "sale"
  derive regular = code != "sale"
  derive sample = code == "sample"
  derive label = sale ? "Sale" : code
  view:
    column:
      input bind=note aria-label="Note"
      text label
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let scope = Scope::default();
    let read = |ids: &[usize]| {
        let codes = || ids.iter().map(|&i| plan.derives[i].body).collect();
        let view = inputs(&plan, codes(), &scope).unwrap();
        let text = version_inputs(&plan, codes(), &scope, Version::Text, false).unwrap();
        assert_eq!(text.values, view);
        let guard = vec![plan.derives[1].body];
        let members =
            version_inputs(&plan, guard, &scope, Version::Membership(&view), false).unwrap();
        assert_eq!(members.values, view);
        view
    };
    assert_eq!(read(&[1, 2]), [r#""sale"===d0('')"#]);
    assert_eq!(read(&[1, 3]), ["d0('')"]);
    assert_eq!(read(&[1, 4]), ["d0('')"]);
    assert_eq!(read(&[4, 2]), ["d0('')"]);
}
