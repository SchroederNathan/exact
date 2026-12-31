//! A shared value contributes its full extent at each occurrence.
use super::{Trap, Value};
use alloc::collections::BTreeMap;
use exact_plan::bytecode::{MAX_STRING, MAX_VALUE_DEPTH, MAX_VALUE_NODES};
use exact_plan::Items;

#[derive(Clone, Copy)]
pub struct Size {
    nodes: u64,
    bytes: usize,
    depth: usize,
}
impl Size {
    pub fn container() -> Self {
        Self {
            nodes: 1,
            bytes: 0,
            depth: 0,
        }
    }
    pub fn remaining(&self) -> (u64, usize) {
        (MAX_VALUE_NODES - self.nodes, MAX_STRING - self.bytes)
    }
    pub fn add_value(&mut self, child: &Value, pc: usize) -> Result<(), Trap> {
        Sizes::default().charge(self, child, pc)
    }
    pub fn add(&mut self, child: Size, pc: usize) -> Result<(), Trap> {
        self.nodes += child.nodes;
        self.bytes = self.bytes.saturating_add(child.bytes);
        self.depth = self.depth.max(child.depth + 1);
        if self.depth > MAX_VALUE_DEPTH as usize {
            return Err(Trap::ValueTooDeep { pc });
        }
        if self.nodes > MAX_VALUE_NODES || self.bytes > MAX_STRING {
            return Err(Trap::ValueTooLarge { pc });
        }
        Ok(())
    }
}

/// Prefer the largest shared container to a newly constructed value.
/// Holding the allocation prevents a later value from reusing its address.
#[derive(Default)]
pub(super) struct Sizes {
    largest: Option<(Items, Size)>,
    saw_nan: bool,
    pub(super) provisional: bool,
}

impl Sizes {
    const SHARE_AT: u64 = 64;

    // The mark for a NaN is kept as long as the measurement, so a NaN in an
    // earlier binding also makes us fall back.
    pub(super) fn clean(&self) -> Option<&Items> {
        self.largest
            .as_ref()
            .filter(|_| !self.saw_nan)
            .map(|(items, _)| items)
    }

    // Release a discarded input before testing whether another reader
    // still holds it. Map and filter have charged every item they kept.
    pub(super) fn finish_list(&mut self, value: &Value, size: Size) {
        self.remember(value, size, false);
    }

    fn remember(&mut self, value: &Value, size: Size, provisional: bool) {
        if size.nodes >= Self::SHARE_AT
            && self
                .largest
                .as_ref()
                .is_none_or(|(held, _)| Items::strong_count(held) == 1)
        {
            if let Value::List(items) | Value::Record(items) = value {
                self.provisional = provisional;
                self.largest = Some((items.clone(), size));
            }
        }
    }

    fn scalar(&mut self, v: &Value) -> Size {
        if let Value::Number(n) = v {
            self.saw_nan |= n.is_nan();
        }
        Size {
            nodes: 1,
            bytes: v.text_len(),
            depth: 0,
        }
    }

    pub(super) fn check(&mut self, value: &Value, pc: usize) -> Result<(), Trap> {
        let size = self.size(value, pc)?;
        // The only owner of a fresh result can be the expression building it.
        // Yield its slot to a shared child even when the child is smaller.
        self.remember(value, size, true);
        Ok(())
    }
    pub(super) fn charge(
        &mut self,
        total: &mut Size,
        value: &Value,
        pc: usize,
    ) -> Result<(), Trap> {
        total.add(self.size(value, pc)?, pc)
    }
    fn size(&mut self, value: &Value, pc: usize) -> Result<Size, Trap> {
        match value {
            Value::Option(Some(_)) | Value::List(_) | Value::Record(_) => {
                let warm = self.largest.is_some();
                let result = self.measure(value, 0, false, &mut BTreeMap::new(), pc);
                // A hit can skip entries in the local map. If two limits
                // fail, the original walk determines which one to report.
                if warm && result.is_err() {
                    self.largest = None;
                    return self.measure(value, 0, false, &mut BTreeMap::new(), pc);
                }
                result
            }
            v => Ok(self.scalar(v)),
        }
    }

    // Count the immediate children only when they cannot need a cache entry.
    // A present option adds a level, but only its payload adds a node.
    fn shallow(&mut self, value: &Value, level: usize) -> Option<Size> {
        if level + 2 > MAX_VALUE_DEPTH as usize {
            return None;
        }
        let mut size = Size::container();
        let children = match value {
            Value::List(xs) | Value::Record(xs) if xs.len() as u64 + 1 < Self::SHARE_AT => {
                size.nodes += xs.len() as u64;
                xs.as_slice()
            }
            Value::Option(Some(v)) => core::slice::from_ref(v.as_ref()),
            _ => return None,
        };
        size.depth = usize::from(!children.is_empty());
        for child in children {
            match child {
                Value::Option(Some(_)) | Value::List(_) | Value::Record(_) => return None,
                Value::Number(n) => self.saw_nan |= n.is_nan(),
                Value::Bool(_) | Value::Unit | Value::Option(None) => {}
                _ => size.bytes = size.bytes.saturating_add(child.text_len()),
            }
        }
        Some(size)
    }

    fn measure(
        &mut self,
        v: &Value,
        level: usize,
        through_option: bool,
        seen: &mut BTreeMap<usize, Size>,
        pc: usize,
    ) -> Result<Size, Trap> {
        if level > MAX_VALUE_DEPTH as usize {
            return Err(Trap::ValueTooDeep { pc });
        }
        let mut out = Size::container();
        match v {
            Value::Option(Some(inner)) => {
                out.nodes = 0;
                out.add(self.measure(inner, level + 1, true, seen, pc)?, pc)?;
            }
            Value::List(xs) | Value::Record(xs) => {
                if let Some((held, size)) = &self.largest {
                    if Items::ptr_eq(held, xs) && level + size.depth <= MAX_VALUE_DEPTH as usize {
                        return Ok(*size);
                    }
                }
                if let Some(size) = seen.get(&xs.addr()) {
                    return Ok(*size);
                }
                if !xs.is_empty() && level == MAX_VALUE_DEPTH as usize {
                    return Err(Trap::ValueTooDeep { pc });
                }
                // Scalar children all have depth zero. Check the byte limit only
                // where bytes can increase, and keep the original refusal order.
                out.depth = usize::from(!xs.is_empty());
                for item in xs.iter() {
                    match item {
                        Value::Option(Some(_)) | Value::List(_) | Value::Record(_) => {
                            let size = match self.shallow(item, level) {
                                Some(size) => size,
                                None => self.measure(item, level + 1, false, seen, pc)?,
                            };
                            out.add(size, pc)?;
                            continue;
                        }
                        Value::Number(n) => self.saw_nan |= n.is_nan(),
                        Value::Bool(_) | Value::Unit | Value::Option(None) => {}
                        _ => {
                            out.bytes = out.bytes.saturating_add(item.text_len());
                            if out.bytes > MAX_STRING {
                                return Err(Trap::ValueTooLarge { pc });
                            }
                        }
                    }
                    out.nodes += 1;
                    if out.nodes > MAX_VALUE_NODES {
                        return Err(Trap::ValueTooLarge { pc });
                    }
                }
                // A repeated parent reuses its own size. An option can share
                // its contents without increasing the child's reference count.
                if out.nodes >= Self::SHARE_AT && (through_option || Items::strong_count(xs) > 1) {
                    if self.largest.as_ref().is_none_or(|(held, old)| {
                        self.provisional || old.nodes < out.nodes || Items::strong_count(held) == 1
                    }) {
                        self.provisional = false;
                        self.largest = Some((xs.clone(), out));
                    }
                    if level != 0 {
                        seen.insert(xs.addr(), out);
                    }
                }
            }
            v => return Ok(self.scalar(v)),
        }
        Ok(out)
    }
}

#[test]
fn a_new_list_keeps_its_measurement_until_a_shared_value_needs_it() {
    let mut sizes = Sizes::default();
    let large = Value::list(alloc::vec![Value::Unit; 128]);
    sizes.check(&large, 0).unwrap();
    let Value::List(items) = &large else {
        unreachable!()
    };
    assert!(Items::ptr_eq(sizes.clean().unwrap(), items));

    let small = Value::list(alloc::vec![Value::Unit; 64]);
    let wrapper = Value::Record([small.clone()].into());
    sizes.check(&wrapper, 1).unwrap();
    let Value::List(child) = &small else {
        unreachable!()
    };
    assert!(Items::ptr_eq(sizes.clean().unwrap(), child));
}

#[test]
fn a_shallow_field_with_nan_prevents_skipping_normalization() {
    for number in [-0.0, f64::NAN] {
        for field in [
            Value::some(Value::Number(number)),
            Value::list(alloc::vec![Value::Number(number)]),
            Value::record(alloc::vec![Value::Number(number)]),
        ] {
            let row = Value::record(alloc::vec![field; 64]);
            let mut sizes = Sizes::default();
            sizes.check(&row, 7).unwrap();
            assert_eq!(sizes.clean().is_some(), !number.is_nan());
        }
    }
}
