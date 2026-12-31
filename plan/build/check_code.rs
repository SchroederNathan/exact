//! Generates `Plan::check_code` for bytecode framing and index-operand validation.

use super::{parse_codec, Codec, Opcode};
use std::fmt::Write as _;

pub(super) fn write_check_code(w: &mut String, opcodes: &[Opcode]) {
    w.push_str(
        r#"
    /// Validate one body, including its operands and final return.
    pub fn check_code(&self, c: Code) -> Result<(), CodeError> {
        self.check_code_in(&mut self.code.reader(), c)
    }
    pub(crate) fn check_code_in(&self, code: &mut crate::code_pool::CodeReader<'_>, c: Code) -> Result<(), CodeError> {
        self.check_code_admitted_in::<{ table_id::ALL_MASK }>(code, c, &mut Default::default())
    }
    fn check_code_admitted_in<const ADMITTED: u128>(&self, code: &mut crate::code_pool::CodeReader<'_>, c: Code, scratch: &mut JumpChecks) -> Result<(), CodeError> {
        // Only page support affects operands. The two calls are not generic, so the
        // loader, the engine and the product's crate share one copy of this loop.
        if ADMITTED & table_id::PAGINATED_MASK == 0 {
            self.check_ordinary_code_in(code, c, scratch)
        } else {
            self.check_paged_code_in(code, c, scratch)
        }
    }
    fn check_ordinary_code_in(&self, code: &mut crate::code_pool::CodeReader<'_>, c: Code, scratch: &mut JumpChecks) -> Result<(), CodeError> {
        self.check_instructions_in::<false>(code, c, scratch)
    }
    fn check_paged_code_in(&self, code: &mut crate::code_pool::CodeReader<'_>, c: Code, scratch: &mut JumpChecks) -> Result<(), CodeError> {
        self.check_instructions_in::<true>(code, c, scratch)
    }
    fn check_instructions_in<const PAGES: bool>(&self, code: &mut crate::code_pool::CodeReader<'_>, c: Code, scratch: &mut JumpChecks) -> Result<(), CodeError> {
        // Check the whole range before fetching its pages. Zero marks an unused
        // entry and must still go through the empty body check.
        let key = (u64::from(c.offset) << 32) | u64::from(c.len);
        let hash = key.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let slot = (hash >> 55) as usize;
        let validated = &mut scratch.validated;
        #[cfg(not(any(exact_flat_code, exact_text_root)))]
        let (validated, slot) = if scratch.wide.is_empty() {
            (&mut validated[..], slot)
        } else {
            let slot = validation_slot(&scratch.wide, key, hash);
            (&mut scratch.wide[..], slot)
        };
        if key != 0 && validated[slot] == key {
            return Ok(());
        }
        let bytes = code.get(c).ok_or(CodeError::Truncated { pc: 0 })?;
        let bytes = bytes.as_slice();
        if bytes.is_empty() { return Err(CodeError::Empty); }
        let mut at = 0usize;
        let mut last = 0;
        #[cfg(exact_send_keys)]
        let mut keyed = None;
        #[cfg(test)]
        { scratch.scans += 1; }
        let JumpChecks { boundaries, jumps, bodies, .. } = scratch;
        jumps.clear();
        bodies.clear();
        boundaries.clear();
        while let Some(&b) = bytes.get(at) {
            last = b;
            let pc = at;
            at += 1;
            #[cfg(exact_count_scalars)]
            if b == Opcode::CountScalars as u8 && self.scalar_counts.is_empty() {
                return Err(CodeError::BadIndex { pc, table: "scalar_counts", index: 0 });
            }
            #[cfg(exact_send_keys)]
            if let Some(index) = keyed {
                if b != Opcode::Send as u8 {
                    Opcode::from_wire(b).ok_or(CodeError::UnknownOpcode { pc, byte: b })?;
                    return Err(CodeError::BadIndex { pc, table: "send_keys", index });
                }
            }
            // Read in wire order so an invalid index before a missing
            // operand still reports the index error first.
            macro_rules! read {
                ($kind:ident) => {{
                    let value = bytes[at..].first_chunk().ok_or(CodeError::Truncated { pc })?;
                    at += value.len();
                    $kind::from_le_bytes(*value)
                }};
            }
            match b {
"#,
    );
    // Emit only linked wire bytes. The schema gives each operand its
    // type and table, so the reader never dispatches on a table name.
    for op in opcodes {
        let _ = writeln!(w, "                {} => {{", op.wire_id);
        for operand in &op.operands {
            write_operand(w, op, parse_codec(operand));
        }
        w.push_str("                }\n");
    }
    w.push_str(
        r#"                _ => return Err(CodeError::UnknownOpcode { pc, byte: b }),
            }
            // A forward jump can only target instruction ends from here on.
            // A branch must not enter the send after skipping its key.
            #[cfg(exact_send_keys)]
            if keyed.is_some() {
                continue;
            }
            if let Some(word) = boundaries.get_mut(at / 64) {
                *word |= 1 << (at % 64);
            }
        }
        if last != Opcode::Return as u8 { return Err(CodeError::NoReturn); }
        for &(pc, target) in jumps.iter() {
            let t = target as usize;
            if target <= pc || t > bytes.len() || boundaries[t / 64] & (1 << (t % 64)) == 0 {
                return Err(CodeError::BadJump { pc: pc as usize, target });
            }
        }
        check_callbacks(jumps, bodies)?;
        validated[slot] = key;
        Ok(())
    }
"#,
    );
}

fn write_operand(w: &mut String, op: &Opcode, codec: Codec) {
    let name = op.name.as_str();
    match codec {
        Codec::U8 => w.push_str("                    let _ = read!(u8);\n"),
        Codec::U16 if name == "CallActionProp" => w.push_str(r#"                    let count = read!(u16);
                    if self.actions[index as usize].params.len != u32::from(count) {
                        return Err(CodeError::BadIndex { pc, table: "action arguments", index: u32::from(count) });
                    }
"#),
        Codec::U16 => w.push_str("                    let _ = read!(u16);\n"),
        Codec::U32 if matches!(name, "Jump" | "JumpIfFalse" | "JumpIfNone" | "Map" | "Filter") => {
            w.push_str(r#"                    let target = read!(u32);
                    if boundaries.is_empty() { boundaries.resize(bytes.len() / 64 + 1, 0); }
                    jumps.push((pc as u32, target));
"#);
            if matches!(name, "Map" | "Filter") {
                w.push_str("                    bodies.push(jumps.len());\n");
            }
        }
        Codec::U32 => w.push_str("                    let _ = read!(u32);\n"),
        Codec::F64 => w.push_str("                    if !read!(f64).is_finite() { return Err(CodeError::NonFinite { pc }); }\n"),
        Codec::Enum(kind) => {
            let _ = writeln!(w, r#"                    let value = read!(u8);
                    if {kind}::from_wire(value).is_none() {{
                        return Err(CodeError::BadEnum {{ pc, name: "{kind}", value }});
                    }}"#);
        }
        Codec::Str => write_index(w, "strings"),
        Codec::Idx(table) => {
            write_index(w, &table);
            match name {
                "SendKey" | "PendingKey" | "Send" => {
                    let _ = writeln!(w, r#"                    #[cfg(exact_send_keys)]
                    {{
                        let op = Opcode::{name};
                        let needed = self.send_key_type(MutationsId(index)).map(|_| index);
                        if op == Opcode::Send {{
                            if keyed.take() != needed {{
                                return Err(CodeError::BadIndex {{ pc, table: "send_keys", index }});
                            }}
                        }} else if needed.is_none() {{
                            return Err(CodeError::BadIndex {{ pc, table: "send_keys", index }});
                        }} else if op == Opcode::SendKey {{
                            keyed = needed;
                        }}
                    }}"#);
                }
                _ if op.format_extension.as_deref() == Some("resource_pages") => {
                    w.push_str(r#"                    if !PAGES || self.pagination(ResourcesId(index)).is_none() {
                        return Err(CodeError::BadIndex { pc, table: "resource_pages", index });
                    }
"#);
                }
                _ => {}
            }
        }
        _ => unreachable!("unsupported opcode operand"),
    }
}

fn write_index(w: &mut String, table: &str) {
    let _ = writeln!(
        w,
        r#"                    let index = read!(u32);
                    if index as usize >= self.{table}.len() {{
                        return Err(CodeError::BadIndex {{ pc, table: "{table}", index }});
                    }}"#
    );
}
