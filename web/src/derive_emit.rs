//! Share repeated derive bodies only when the emitted page shrinks.
use super::{BTreeMap, BTreeSet, Plan};
use std::collections::{HashMap, HashSet};

pub(super) const CALLEE_MARK: char = '\0';
const SLOT_MARK: char = '\x01';

#[derive(Default)]
pub(crate) struct CalleeCapture {
    pub(crate) self_id: u32,
    pub(crate) ambiguous: bool,
    pub(crate) callees: Vec<u32>,
    pub(crate) route_slots: Vec<usize>,
}

impl CalleeCapture {
    pub(crate) fn mark_route_slot(&mut self, slot_index: usize) -> String {
        let pos = self
            .route_slots
            .iter()
            .position(|&s| s == slot_index)
            .unwrap_or_else(|| {
                let p = self.route_slots.len();
                self.route_slots.push(slot_index);
                p
            });
        format!("{SLOT_MARK}{pos}{SLOT_MARK}")
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct StructuredDerive {
    pub(crate) params: Box<str>,
    pub(crate) guard: Box<str>,
    pub(crate) owned: bool,
    pub(crate) direct: bool,
    pub(crate) unsettled: bool,
    pub(crate) list_steps: bool,
    pub(crate) nested: bool,
    pub(crate) development: bool,
    pub(crate) check_fn: Option<&'static str>,
    pub(crate) label: Box<str>,
    pub(crate) deps_template: Box<str>,
    pub(crate) body_template: Box<str>,
    pub(crate) callees: Box<[u32]>,
    pub(crate) route_slots: Box<[usize]>,
    /// Ordered `routeLocal` declarations emitted before `derived(...)` (indices into `route_slots`).
    pub(crate) route_slot_decls: Box<[usize]>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum DeriveEntry {
    Raw(std::sync::Arc<str>),
    Structured(std::sync::Arc<StructuredDerive>),
}

#[inline]
fn digits_len(mut n: usize) -> usize {
    let mut len = 1;
    while n >= 10 {
        n /= 10;
        len += 1;
    }
    len
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CalleeMode {
    AllRaw,
    AllFactored,
    Mixed,
}

/// Extract `(prefix_inside_quotes, numeric_suffix)` from a JSON-quoted label like `"@argument:foo#17"`.
/// Rejects leading-zero suffixes (e.g. `#07`) so `"{prefix}#" + <num>` round-trips byte-identically.
fn split_numeric_label(quoted: &str) -> Option<(&str, &str)> {
    let inner = quoted.strip_prefix('"')?.strip_suffix('"')?;
    let hash = inner.rfind('#')?;
    let num = &inner[hash + 1..];
    if !num.bytes().all(|b| b.is_ascii_digit()) || num.parse::<u32>().is_err() {
        return None;
    }
    if num.len() > 1 && num.starts_with('0') {
        return None;
    }
    Some((&inner[..=hash], num))
}

fn callee_param_len(idx: usize, mode: CalleeMode) -> usize {
    let d = digits_len(idx);
    match mode {
        CalleeMode::AllRaw => 2 + d,
        CalleeMode::AllFactored => 6 + d,
        CalleeMode::Mixed => 34 + 3 * d,
    }
}

fn write_callee_param(out: &mut String, idx: usize, mode: CalleeMode) {
    use std::fmt::Write;
    match mode {
        CalleeMode::AllRaw => {
            let _ = write!(out, "$c{idx}");
        }
        CalleeMode::AllFactored => {
            let _ = write!(out, "$D[$c{idx}]");
        }
        CalleeMode::Mixed => {
            let _ = write!(out, "(typeof $c{idx}==='function'?$c{idx}:$D[$c{idx}])");
        }
    }
}

fn instantiated_len(
    template: &str,
    callees: &[u32],
    route_slots: &[usize],
    callee_modes: Option<&[CalleeMode]>,
) -> usize {
    let parameterized = callee_modes.is_some();
    if !template.contains(CALLEE_MARK) && !template.contains(SLOT_MARK) {
        return template.len();
    }
    let mut len = 0usize;
    let bytes = template.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == CALLEE_MARK as u8 || b == SLOT_MARK as u8 {
            let start = i + 1;
            let end = bytes[start..]
                .iter()
                .position(|&c| c == b)
                .expect("closing sentinel")
                + start;
            let idx: usize = template[start..end].parse().expect("slot index");
            len += if b == CALLEE_MARK as u8 {
                match callee_modes {
                    Some(modes) => callee_param_len(idx, modes[idx]),
                    None => 1 + digits_len(callees[idx] as usize),
                }
            } else if parameterized {
                2 + digits_len(idx)
            } else {
                1 + digits_len(route_slots[idx])
            };
            i = end + 1;
        } else {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != CALLEE_MARK as u8 && bytes[i] != SLOT_MARK as u8 {
                i += 1;
            }
            len += i - start;
        }
    }
    len
}

fn write_instantiated(
    out: &mut String,
    template: &str,
    callees: &[u32],
    route_slots: &[usize],
    callee_modes: Option<&[CalleeMode]>,
) {
    use std::fmt::Write;
    let parameterized = callee_modes.is_some();
    if !template.contains(CALLEE_MARK) && !template.contains(SLOT_MARK) {
        out.push_str(template);
        return;
    }
    let bytes = template.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == CALLEE_MARK as u8 || b == SLOT_MARK as u8 {
            let start = i + 1;
            let end = bytes[start..]
                .iter()
                .position(|&c| c == b)
                .expect("closing sentinel")
                + start;
            let idx: usize = template[start..end].parse().expect("slot index");
            if b == CALLEE_MARK as u8 {
                match callee_modes {
                    Some(modes) => write_callee_param(out, idx, modes[idx]),
                    None => {
                        let _ = write!(out, "d{}", callees[idx]);
                    }
                }
            } else if parameterized {
                let _ = write!(out, "$r{idx}");
            } else {
                let _ = write!(out, "s{}", route_slots[idx]);
            }
            i = end + 1;
        } else {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != CALLEE_MARK as u8 && bytes[i] != SLOT_MARK as u8 {
                i += 1;
            }
            out.push_str(&template[start..i]);
        }
    }
}

pub(super) fn instantiate_callees(
    template: &str,
    callees: &[u32],
    route_slots: &[usize],
) -> String {
    let mut out = String::with_capacity(instantiated_len(template, callees, route_slots, None));
    write_instantiated(&mut out, template, callees, route_slots, None);
    out
}

// The step counter follows the group flag even if the page never shares groups.
pub(super) fn call_end(nested: bool, steps: bool) -> &'static str {
    match (nested, steps) {
        (true, true) => ",1,$run));}",
        (false, true) => ",0,$run));}",
        (true, false) => ",1);}",
        (false, false) => ");}",
    }
}

pub(super) fn return_prefix(steps: bool, unsettled: bool) -> &'static str {
    match (steps, unsettled) {
        (true, true) => "return $derive(true,$run=>",
        (true, false) => "return $derive(false,$run=>",
        (false, _) => "return ",
    }
}

// A root has one entry even when a row calls it. Owned derives also need the row path.
pub(super) fn key_end(owned: bool) -> &'static str {
    if owned {
        "|'+k,"
    } else {
        "|',"
    }
}

impl StructuredDerive {
    fn raw_len(&self, id: u32) -> usize {
        let id_len = digits_len(id as usize);
        let mut len = "function d".len() + id_len + "(k".len();
        if !self.params.is_empty() {
            len += 1 + self.params.len();
        }
        len += "){".len();
        if self.direct {
            len += "const $input=".len()
                + instantiated_len(&self.body_template, &self.callees, &self.route_slots, None)
                + 1;
        }
        for &pos in self.route_slot_decls.iter() {
            let sl = digits_len(self.route_slots[pos]);
            len += "const s".len() + sl + "=routeLocal(".len() + sl + ",k).value;".len();
        }
        len += self.guard.len() + return_prefix(self.list_steps, self.unsettled).len();
        len += "derived('d|".len()
            + id_len
            + key_end(self.owned).len()
            + instantiated_len(&self.deps_template, &self.callees, &self.route_slots, None)
            + ",()=>".len();
        if self.development {
            len += "($wd(),".len() + id_len;
        }
        if let Some(check) = self.check_fn {
            len += check.len() + 1;
        }
        len += if self.direct {
            "$input".len()
        } else {
            instantiated_len(&self.body_template, &self.callees, &self.route_slots, None)
        };
        if self.check_fn.is_some() {
            len += 1 + self.label.len() + 1;
        }
        if self.development {
            len += 1;
        }
        len += call_end(self.nested, self.list_steps).len();
        len
    }

    fn write_raw(&self, id: u32, out: &mut String) {
        use std::fmt::Write;
        let comma = if self.params.is_empty() { "" } else { "," };
        let _ = write!(out, "function d{id}(k{comma}{}){{", self.params);
        if self.direct {
            out.push_str("const $input=");
            write_instantiated(
                out,
                &self.body_template,
                &self.callees,
                &self.route_slots,
                None,
            );
            out.push(';');
        }
        for &pos in self.route_slot_decls.iter() {
            let s = self.route_slots[pos];
            let _ = write!(out, "const s{s}=routeLocal({s},k).value;");
        }
        out.push_str(&self.guard);
        out.push_str(return_prefix(self.list_steps, self.unsettled));
        let _ = write!(out, "derived('d|{id}{}", key_end(self.owned));
        write_instantiated(
            out,
            &self.deps_template,
            &self.callees,
            &self.route_slots,
            None,
        );
        out.push_str(",()=>");
        if self.development {
            let _ = write!(out, "($wd({id}),");
        }
        if let Some(check) = self.check_fn {
            out.push_str(check);
            out.push('(');
        }
        if self.direct {
            out.push_str("$input");
        } else {
            write_instantiated(
                out,
                &self.body_template,
                &self.callees,
                &self.route_slots,
                None,
            );
        }
        if self.check_fn.is_some() {
            out.push(',');
            out.push_str(&self.label);
            out.push(')');
        }
        if self.development {
            out.push(')');
        }
        out.push_str(call_end(self.nested, self.list_steps));
    }

    fn template_len(
        &self,
        tpl_idx: usize,
        label_prefix: Option<&str>,
        callee_modes: &[CalleeMode],
    ) -> usize {
        let name_len = 3 + digits_len(tpl_idx);
        let mut params_len = "$id,k".len();
        if !self.params.is_empty() {
            params_len += 1 + self.params.len();
        }
        if self.check_fn.is_some() {
            params_len += ",$lbl".len();
        }
        for i in 0..self.callees.len() {
            params_len += 3 + digits_len(i);
        }
        for i in 0..self.route_slots.len() {
            params_len += 3 + digits_len(i);
        }
        let mut len = "function ".len() + name_len + 1 + params_len + "){".len();
        if self.direct {
            len += "const $input=".len()
                + instantiated_len(
                    &self.body_template,
                    &self.callees,
                    &self.route_slots,
                    Some(callee_modes),
                )
                + 1;
        }
        for &pos in self.route_slot_decls.iter() {
            let pl = digits_len(pos);
            len += "const $r".len() + pl + "=routeLocal($s".len() + pl + ",k).value;".len();
        }
        len += self.guard.len() + return_prefix(self.list_steps, self.unsettled).len();
        len += "derived('d|'+$id+'".len()
            + key_end(self.owned).len()
            + instantiated_len(
                &self.deps_template,
                &self.callees,
                &self.route_slots,
                Some(callee_modes),
            )
            + ",()=>".len();
        if self.development {
            len += "($wd($id),".len();
        }
        if let Some(check) = self.check_fn {
            len += check.len() + 1;
        }
        len += if self.direct {
            "$input".len()
        } else {
            instantiated_len(
                &self.body_template,
                &self.callees,
                &self.route_slots,
                Some(callee_modes),
            )
        };
        if self.check_fn.is_some() {
            len += match label_prefix {
                Some(pfx) => 1 + 1 + pfx.len() + 1 + "+$lbl)".len(),
                None => ",$lbl)".len(),
            };
        }
        if self.development {
            len += 1;
        }
        len += call_end(self.nested, self.list_steps).len();
        len
    }

    fn write_template(
        &self,
        tpl_idx: usize,
        label_prefix: Option<&str>,
        callee_modes: &[CalleeMode],
        out: &mut String,
    ) {
        use std::fmt::Write;
        let _ = write!(out, "function $df{tpl_idx}($id,k");
        if !self.params.is_empty() {
            out.push(',');
            out.push_str(&self.params);
        }
        if self.check_fn.is_some() {
            out.push_str(",$lbl");
        }
        for i in 0..self.callees.len() {
            let _ = write!(out, ",$c{i}");
        }
        for i in 0..self.route_slots.len() {
            let _ = write!(out, ",$s{i}");
        }
        out.push_str("){");
        if self.direct {
            out.push_str("const $input=");
            write_instantiated(
                out,
                &self.body_template,
                &self.callees,
                &self.route_slots,
                Some(callee_modes),
            );
            out.push(';');
        }
        for &pos in self.route_slot_decls.iter() {
            let _ = write!(out, "const $r{pos}=routeLocal($s{pos},k).value;");
        }
        out.push_str(&self.guard);
        out.push_str(return_prefix(self.list_steps, self.unsettled));
        out.push_str("derived('d|'+$id+'");
        out.push_str(key_end(self.owned));
        write_instantiated(
            out,
            &self.deps_template,
            &self.callees,
            &self.route_slots,
            Some(callee_modes),
        );
        out.push_str(",()=>");
        if self.development {
            out.push_str("($wd($id),");
        }
        if let Some(check) = self.check_fn {
            out.push_str(check);
            out.push('(');
        }
        if self.direct {
            out.push_str("$input");
        } else {
            write_instantiated(
                out,
                &self.body_template,
                &self.callees,
                &self.route_slots,
                Some(callee_modes),
            );
        }
        if self.check_fn.is_some() {
            match label_prefix {
                Some(pfx) => {
                    let _ = write!(out, r#","{pfx}"+$lbl)"#);
                }
                None => out.push_str(",$lbl)"),
            }
        }
        if self.development {
            out.push(')');
        }
        out.push_str(call_end(self.nested, self.list_steps));
    }

    fn label_arg<'a>(&'a self, label_prefix: Option<&str>) -> &'a str {
        if label_prefix.is_some() {
            split_numeric_label(&self.label).expect("verified prefix").1
        } else {
            &self.label
        }
    }

    fn write_callee_arg(c: u32, tabled_ids: &HashSet<u32>, out: &mut String) {
        use std::fmt::Write;
        out.push(',');
        if tabled_ids.contains(&c) {
            let _ = write!(out, "{c}");
        } else {
            let _ = write!(out, "d{c}");
        }
    }

    // Tables and wrappers both name the derive, pass its ID and append the same
    // arguments. Count each callee as dN until we know which use a table.
    fn row_len(&self, id: u32, label_prefix: Option<&str>) -> usize {
        let mut len = 2 * digits_len(id as usize);
        if self.check_fn.is_some() {
            len += 1 + self.label_arg(label_prefix).len();
        }
        for &c in self.callees.iter() {
            len += 2 + digits_len(c as usize);
        }
        for &s in self.route_slots.iter() {
            len += 1 + digits_len(s);
        }
        len
    }

    fn write_wrapper(
        &self,
        id: u32,
        tpl_idx: usize,
        label_prefix: Option<&str>,
        tabled_ids: &HashSet<u32>,
        out: &mut String,
    ) {
        use std::fmt::Write;
        let comma = if self.params.is_empty() { "" } else { "," };
        let _ = write!(
            out,
            "function d{id}(k{comma}{}){{return $df{tpl_idx}({id},k",
            self.params
        );
        if !self.params.is_empty() {
            out.push(',');
            out.push_str(&self.params);
        }
        if self.check_fn.is_some() {
            out.push(',');
            out.push_str(self.label_arg(label_prefix));
        }
        for &c in self.callees.iter() {
            Self::write_callee_arg(c, tabled_ids, out);
        }
        for &s in self.route_slots.iter() {
            let _ = write!(out, ",{s}");
        }
        out.push_str(");}");
    }

    /// Fixed-arity extra-arg count passed through `$dt` flat table (excluding `$id` and `k,<params>`).
    fn extra_arg_count(&self) -> usize {
        usize::from(self.check_fn.is_some()) + self.callees.len() + self.route_slots.len()
    }
}

impl DeriveEntry {
    pub(crate) fn raw_len(&self, id: u32) -> usize {
        match self {
            Self::Raw(s) => s.len(),
            Self::Structured(t) => t.raw_len(id),
        }
    }

    pub(crate) fn write_raw(&self, id: u32, out: &mut String) {
        match self {
            Self::Raw(s) => out.push_str(s),
            Self::Structured(t) => t.write_raw(id, out),
        }
    }

    #[cfg(test)]
    pub(crate) fn render_raw(&self, id: u32) -> String {
        let mut out = String::with_capacity(self.raw_len(id));
        self.write_raw(id, &mut out);
        out
    }
}

/// Emit a specialized, zero-spread, zero-row-array flat-stride table factory `$dt{p}_{e}`.
/// `param_arity`: number of user params after `k` (0 for `(k)`, 1 for `(k,items)`, etc.).
/// `extra_arity`: number of per-instance metadata args after `id` (label + callees + route_slots).
fn write_dt_helper(param_arity: usize, extra_arity: usize, out: &mut String) {
    use std::fmt::Write;
    let stride = 1 + extra_arity;
    let _ = write!(
        out,
        "function $dt{param_arity}_{extra_arity}(f,r){{const o=[];for(let i=0;i<r.length;i+={stride}){{const x0=r[i]"
    );
    for j in 1..stride {
        let _ = write!(out, ",x{j}=r[i+{j}]");
    }
    out.push_str(";o.push($D[x0]=(k");
    for p in 0..param_arity {
        let _ = write!(out, ",p{p}");
    }
    out.push_str(")=>f(x0,k");
    for p in 0..param_arity {
        let _ = write!(out, ",p{p}");
    }
    for j in 1..stride {
        let _ = write!(out, ",x{j}");
    }
    out.push_str("));}return o;}");
}

fn dt_helper_len(param_arity: usize, extra_arity: usize) -> usize {
    let mut s = String::new();
    write_dt_helper(param_arity, extra_arity, &mut s);
    s.len()
}

pub(crate) fn derive_id(name: &str) -> Option<u32> {
    let digits = name.strip_prefix('d')?;
    if digits.len() > 1 && digits.starts_with('0') {
        return None;
    }
    digits.parse().ok()
}

// Test hooks and filtered rows read the cache with the key of a derive outside rows, 'd|id|'.
fn cached_id(call: &str) -> Option<u32> {
    let (key, _) = call.strip_prefix("deriveCache.get(")?.split_once(')')?;
    key.strip_prefix("'d|")?.strip_suffix("|'")?.parse().ok()
}

/// Generated JavaScript reserves standalone dN identifiers for derives. A property or
/// an object key can have the same spelling. Comments can separate either from punctuation.
pub(super) fn collect_derive_ident_refs(
    script: &str,
    out: &mut BTreeSet<u32>,
    cache: Option<&BTreeMap<u32, DeriveEntry>>,
) {
    let bytes = script.as_bytes();
    let ident = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$') || !b.is_ascii();
    let mut previous = 0;
    let mut possible_key = None;
    crate::expr::fns::scan_js_code(script, |start, end| {
        let mut i = start;
        while i < end {
            let at = i;
            let b = bytes[i];
            i += 1;
            if b.is_ascii_whitespace() {
                continue;
            }
            if let Some(id) = possible_key.take() {
                if b != b':' {
                    out.insert(id);
                }
            }
            if b == b'.' && bytes[i..end].starts_with(b"..") {
                i += 2;
                previous = 0;
                continue;
            }
            let before = previous;
            previous = b;
            if b != b'd' || before == b'.' || (at > start && ident(bytes[at - 1])) {
                continue;
            }
            while i < end && ident(bytes[i]) {
                i += 1;
            }
            let name = &script[at..i];
            if let Some(id) = derive_id(name) {
                if matches!(before, b'{' | b',') {
                    possible_key = Some(id);
                } else {
                    out.insert(id);
                }
            } else if name == "deriveCache" {
                if let Some(id) = cached_id(&script[at..]) {
                    if cache.is_some_and(|entries| entries.contains_key(&id)) {
                        out.insert(id);
                    }
                }
            }
        }
    });
    out.extend(possible_key);
}

pub(crate) fn emit_definitions(plan: &Plan) -> String {
    emit_definitions_filtered(plan, None)
}

pub(crate) fn emit_reachable_definitions_checked(
    plan: &Plan,
    root_scripts: &[&str],
    split_regions: bool,
) -> Result<String, String> {
    let entries = plan.facts.derive_functions.borrow();
    let mut pending = BTreeSet::new();
    for script in root_scripts {
        collect_derive_ident_refs(script, &mut pending, Some(&entries));
    }
    // A sibling template can call any definition the opening script supplies.
    let keep_all = split_regions || plan.facts.tx_split;
    if keep_all {
        pending.extend(entries.keys().copied());
    }
    let mut live = BTreeSet::new();
    let mut missing = Vec::new();
    while let Some(id) = pending.pop_first() {
        if !live.insert(id) {
            continue;
        }
        match entries.get(&id) {
            Some(DeriveEntry::Structured(t)) => {
                pending.extend(t.callees.iter().copied());
                collect_derive_ident_refs(&t.body_template, &mut pending, Some(&entries));
                collect_derive_ident_refs(&t.deps_template, &mut pending, Some(&entries));
            }
            Some(DeriveEntry::Raw(s)) => collect_derive_ident_refs(s, &mut pending, Some(&entries)),
            None if (id as usize) < plan.derives.len() => missing.push(format!("d{id}")),
            None => {}
        }
    }
    if !missing.is_empty() {
        return Err(format!(
            "Web script refers to missing derive functions {}. Include their definitions before publishing.",
            missing.join(", ")
        ));
    }
    Ok(emit_definitions_filtered(
        plan,
        (!keep_all).then_some(&live),
    ))
}

fn wrappers_len(rows: usize, count: usize, tpl_idx: usize, params: &str) -> usize {
    let params = if params.is_empty() {
        0
    } else {
        1 + params.len()
    };
    rows + count * ("function d(k){return $df(,k);}".len() + digits_len(tpl_idx) + 2 * params)
}

// A table has two comma-separated lists, one for the dN names and one for the arguments.
fn table_len(
    rows: usize,
    count: usize,
    tpl_idx: usize,
    param_arity: usize,
    extra_arity: usize,
) -> usize {
    rows + count * "d".len()
        + 2 * (count - 1)
        + "var []=$dt_($df,[]);".len()
        + digits_len(param_arity)
        + digits_len(extra_arity)
        + digits_len(tpl_idx)
}

type Member<'a> = (u32, &'a StructuredDerive);

fn compute_callee_modes(
    members: &[Member<'_>],
    callee_count: usize,
    tabled_ids: &HashSet<u32>,
) -> (Vec<CalleeMode>, usize) {
    if callee_count == 0 || tabled_ids.is_empty() {
        return (vec![CalleeMode::AllRaw; callee_count], 0);
    }
    let mut counts = vec![0; callee_count];
    for &(_, t) in members {
        for (count, callee) in counts.iter_mut().zip(t.callees.iter()) {
            *count += usize::from(tabled_ids.contains(callee));
        }
    }
    let numeric = counts.iter().sum();
    let modes = counts
        .into_iter()
        .map(|n| match n {
            0 => CalleeMode::AllRaw,
            _ if n == members.len() => CalleeMode::AllFactored,
            _ => CalleeMode::Mixed,
        })
        .collect();
    (modes, numeric)
}

fn emit_definitions_filtered(plan: &Plan, live: Option<&BTreeSet<u32>>) -> String {
    use std::fmt::Write;
    let entries = plan.facts.derive_functions.borrow();
    // Start with the unshared size and subtract only the savings that survive selection.
    let mut predicted_len = 0;
    enum Members<'a> {
        One(Member<'a>),
        Many(Vec<Member<'a>>),
    }
    let mut groups: HashMap<_, (Members, usize)> = HashMap::with_capacity(entries.len() / 4);
    for (&id, entry) in entries.iter() {
        if live.is_some_and(|set| !set.contains(&id)) {
            continue;
        }
        let len = entry.raw_len(id);
        predicted_len += len;
        if let DeriveEntry::Structured(t) = entry {
            let key = (
                (&t.params, &t.guard),
                t.owned,
                t.direct,
                t.unsettled,
                t.list_steps,
                t.nested,
                t.development,
                t.check_fn,
                &t.deps_template,
                &t.body_template,
                (t.callees.len(), t.route_slots.len()),
                &t.route_slot_decls,
            );
            // A single derive needs no group allocation.
            let (members, raw) = groups.entry(key).or_insert((Members::One((id, t)), 0));
            *raw += len;
            match members {
                Members::One(first) if first.0 == id => {}
                Members::One(first) => *members = Members::Many(vec![*first, (id, t)]),
                Members::Many(group) => group.push((id, t)),
            }
        }
    }
    let mut multi: Vec<_> = groups
        .into_values()
        .filter_map(|(members, raw)| match members {
            Members::One(_) => None,
            Members::Many(group) => Some((group, raw)),
        })
        .collect();
    multi.sort_unstable_by_key(|(members, _)| members[0].0);

    struct FactoredGroup<'a> {
        tpl_idx: usize,
        members: Vec<Member<'a>>,
        raw_bytes: usize,
        row_bytes: usize,
        emitted_bytes: usize,
        label_prefix: Option<&'a str>,
        use_table: bool,
        param_arity: usize,
        extra_arity: usize,
        callee_modes: Vec<CalleeMode>,
    }

    let mut selected: Vec<FactoredGroup<'_>> = Vec::new();
    for (members, raw_bytes) in multi {
        let (_, first) = members[0];
        let label_prefix = if first.check_fn.is_some() {
            split_numeric_label(&first.label).and_then(|(pfx, _)| {
                members
                    .iter()
                    .all(|&(_, t)| split_numeric_label(&t.label).is_some_and(|(p, _)| p == pfx))
                    .then_some(pfx)
            })
        } else {
            None
        };
        let mut row_bytes = 0;
        for &(id, t) in &members {
            row_bytes += t.row_len(id, label_prefix);
        }
        let param_arity = if first.params.is_empty() {
            0
        } else {
            first.params.split(',').count()
        };
        let extra_arity = first.extra_arg_count();
        let can_table = param_arity <= 2 && extra_arity <= 6;
        let ti = selected.len();
        let raw_modes = vec![CalleeMode::AllRaw; first.callees.len()];
        let tpl_bytes = first.template_len(ti, label_prefix, &raw_modes);
        let wrap_bytes = wrappers_len(row_bytes, members.len(), ti, &first.params);
        let dt_bytes = if can_table {
            table_len(row_bytes, members.len(), ti, param_arity, extra_arity)
        } else {
            usize::MAX
        };
        if tpl_bytes + wrap_bytes.min(dt_bytes) >= raw_bytes {
            continue;
        }
        selected.push(FactoredGroup {
            tpl_idx: ti,
            members,
            raw_bytes,
            row_bytes,
            emitted_bytes: 0,
            label_prefix,
            use_table: dt_bytes < wrap_bytes,
            param_arity,
            extra_arity,
            callee_modes: raw_modes,
        });
    }

    // Monotonic fixed-point pass: groups only transition `tabled -> unbatched -> raw`.
    let mut tabled_ids = HashSet::new();
    loop {
        for (ti, g) in selected.iter_mut().enumerate() {
            g.tpl_idx = ti;
        }
        tabled_ids.clear();
        for g in &selected {
            if g.use_table {
                tabled_ids.extend(g.members.iter().map(|&(id, _)| id));
            }
        }
        let mut changed = false;
        let mut save_by_arity: HashMap<(usize, usize), usize> = HashMap::new();
        for g in &mut selected {
            let (_, first) = g.members[0];
            let (modes, numeric) =
                compute_callee_modes(&g.members, first.callees.len(), &tabled_ids);
            g.callee_modes = modes;
            // A tabled callee contributes its numeric ID without the leading d.
            let rows = g.row_bytes - numeric;
            let template = first.template_len(g.tpl_idx, g.label_prefix, &g.callee_modes);
            let wrap_bytes = wrappers_len(rows, g.members.len(), g.tpl_idx, &first.params);
            g.emitted_bytes = template + wrap_bytes;
            if g.use_table {
                let dt_bytes = table_len(
                    rows,
                    g.members.len(),
                    g.tpl_idx,
                    g.param_arity,
                    g.extra_arity,
                );
                if dt_bytes >= wrap_bytes {
                    g.use_table = false;
                    changed = true;
                } else {
                    // A group can always keep its original definitions. Charge shared
                    // helpers only against savings that beat both alternatives.
                    g.emitted_bytes = template + dt_bytes;
                    let alternative = wrap_bytes.min(g.raw_bytes.saturating_sub(template));
                    *save_by_arity
                        .entry((g.param_arity, g.extra_arity))
                        .or_insert(0) += alternative.saturating_sub(dt_bytes);
                }
            }
        }
        let mut net_after_helpers = 0usize;
        save_by_arity.retain(|&(pa, ea), saved| {
            let h = dt_helper_len(pa, ea);
            net_after_helpers += saved.saturating_sub(h);
            *saved > h
        });
        let disable_all_tables = net_after_helpers <= "const $D={};".len();
        for g in &mut selected {
            let arity = (g.param_arity, g.extra_arity);
            if g.use_table && (disable_all_tables || !save_by_arity.contains_key(&arity)) {
                g.use_table = false;
                changed = true;
            }
        }
        if changed {
            continue;
        }
        let before = selected.len();
        selected.retain(|g| g.emitted_bytes < g.raw_bytes);
        if selected.len() == before {
            break;
        }
    }

    let mut needed_helpers: BTreeSet<(usize, usize)> = BTreeSet::new();
    let wrapper_count = selected.iter().map(|g| g.members.len()).sum();
    let mut wrapper_lookup = HashMap::with_capacity(wrapper_count);
    for (gi, g) in selected.iter().enumerate() {
        predicted_len -= g.raw_bytes - g.emitted_bytes;
        if g.use_table {
            needed_helpers.insert((g.param_arity, g.extra_arity));
        }
        for &(id, _) in &g.members {
            wrapper_lookup.insert(id, gi);
        }
    }

    if !needed_helpers.is_empty() {
        predicted_len += "const $D={};".len()
            + needed_helpers
                .iter()
                .map(|&(pa, ea)| dt_helper_len(pa, ea))
                .sum::<usize>();
    }

    let mut out = String::with_capacity(predicted_len);
    if !needed_helpers.is_empty() {
        out.push_str("const $D={};");
        for &(pa, ea) in &needed_helpers {
            write_dt_helper(pa, ea, &mut out);
        }
    }
    for (&id, entry) in entries.iter() {
        if live.is_some_and(|set| !set.contains(&id)) {
            continue;
        }
        if let Some(&gi) = wrapper_lookup.get(&id) {
            let g = &selected[gi];
            let DeriveEntry::Structured(t) = entry else {
                unreachable!()
            };
            if g.members[0].0 == id {
                t.write_template(g.tpl_idx, g.label_prefix, &g.callee_modes, &mut out);
                if g.use_table {
                    out.push_str("var [");
                    for (idx, &(mid, _)) in g.members.iter().enumerate() {
                        if idx > 0 {
                            out.push(',');
                        }
                        let _ = write!(out, "d{mid}");
                    }
                    let _ = write!(
                        out,
                        "]=$dt{}_{}($df{},[",
                        g.param_arity, g.extra_arity, g.tpl_idx
                    );
                    for (idx, &(mid, mt)) in g.members.iter().enumerate() {
                        if idx > 0 {
                            out.push(',');
                        }
                        let _ = write!(out, "{mid}");
                        if mt.check_fn.is_some() {
                            out.push(',');
                            out.push_str(mt.label_arg(g.label_prefix));
                        }
                        for &c in mt.callees.iter() {
                            StructuredDerive::write_callee_arg(c, &tabled_ids, &mut out);
                        }
                        for &s in mt.route_slots.iter() {
                            let _ = write!(out, ",{s}");
                        }
                    }
                    out.push_str("]);");
                } else {
                    t.write_wrapper(id, g.tpl_idx, g.label_prefix, &tabled_ids, &mut out);
                }
            } else if !g.use_table {
                t.write_wrapper(id, g.tpl_idx, g.label_prefix, &tabled_ids, &mut out);
            }
        } else {
            entry.write_raw(id, &mut out);
        }
    }
    debug_assert_eq!(
        out.len(),
        predicted_len,
        "derive emit_definitions byte-length accounting drift"
    );
    out
}
