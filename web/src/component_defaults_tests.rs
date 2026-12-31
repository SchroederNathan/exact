//! New rows of a component read their defaults from one copy of the state.
use super::component_dom::extract_scripts;

#[test]
fn new_rows_share_one_read_of_their_defaults() {
    let mut slots = String::new();
    let mut labels = String::new();
    for i in 0..64 {
        slots.push_str(&format!("  state n{i} = {i}\n"));
        labels.push_str(&format!("      text `${{n{i}}}`\n"));
    }
    let source = format!(
        r#"component App:
  state count = 0
{slots}  action show:
    count = count == 0 ? 40 : 0
  view:
    column:
      button "Show" press=show
      for n in range(count) key=n:
        Item(seed=n)
{labels}
component Item(seed: number):
  state base = seed
  state clicks = 0
  action add:
    clicks = clicks + 1
  view:
    button `${{base + clicks}}` press=add
"#
    );
    let js = extract_scripts(&crate::expr_tests::build(&source).unwrap());
    let js = js.replacen(
        "const read=()=>[",
        "globalThis.reads=0;const read=()=>++reads&&[",
        1,
    );
    // Refuse just after a row materializes its first default. A later
    // lookup outside view() must see a change to that same slot.
    let js = js.replace(
        "return routeLocals.get(identity);",
        "if(rejectRow && reads===1)throw {slot,key};return routeLocals.get(identity);",
    );
    let js = js.replacen(
        "const view=",
        r#"let rejectRow=false;
globalThis.afterRefusal=()=>{
  s0=1;
  reads=0;
  rejectRow=true;
  try { view() }
  catch ({slot,key}) {
    rejectRow=false;
    routeLocals.clear();
    const state=read();
    state[slot]=73;
    restore(state);
    return routeLocal(slot,key).value;
  }
};
const view="#,
        1,
    );
    super::component_dom::run(
        &js,
        r#"
const assert = require('node:assert/strict');
reads=0;
buttons(root)[0].onclick(ev());
// Snapshot, draft and the defaults shared by all 40 rows.
assert.ok(reads>0 && reads<=3, 'whole state reads: '+reads);
assert.equal(buttons(root).length,41);
buttons(root)[2].onclick(ev());
assert.deepEqual(walk(root).slice(0,4),['Show','0','2','2']);
buttons(root)[0].onclick(ev());
assert.equal(buttons(root).length,1);
reads=0;
buttons(root)[0].onclick(ev());
assert.equal(reads,3);
assert.deepEqual(walk(root).slice(0,4),['Show','0','1','2']);
buttons(root)[0].onclick(ev());
assert.equal(afterRefusal(),73);
"#,
    );
    let unrelated = source.replace(
        "        Item(seed=n)",
        "        text n.toString()\n      if count > 0:\n        Item(seed=0)",
    );
    let single = extract_scripts(&crate::expr_tests::build(&unrelated).unwrap());
    assert!(!single.contains("let defaults="));
}
