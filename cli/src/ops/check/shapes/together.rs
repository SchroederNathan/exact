//! One shape for all the functions that use it.

use super::*;

/// What one function has for a shape.
#[derive(Clone, PartialEq)]
pub(super) struct Use {
    pub(super) source: String,
    pub(super) argument: bool,
    fields: Vec<Field>,
}

/// A field that two functions have differently.
#[derive(Clone)]
pub(super) struct Apart {
    pub(super) text: String,
    pub(super) sources: [String; 2],
    path: String,
    /// Whether both have the field, with types that no field holds.
    types: bool,
}

/// What the declared shape has for a field, or none if it lacks the field.
#[derive(Clone, Copy)]
struct Declared {
    /// Whether an answer can leave the field out.
    default: bool,
    /// Whether its record has a declaration, which is compared by itself.
    shape: bool,
}

impl Shapes {
    /// Collect what a function has for each shape in `written`.
    pub(super) fn collect(&mut self, written: &TypeExpr, ty: &Type, at: &At) {
        match (written, ty) {
            (TypeExpr::Option(written, _), Type::Option(ty))
            | (TypeExpr::List(written, _) | TypeExpr::BoundedList(written, ..), Type::List(ty)) => {
                self.collect(written, ty, at)
            }
            (TypeExpr::Option(written, _), ty) => self.collect(written, ty, at),
            (written, Type::Option(ty)) => self.collect(written, ty, at),
            (TypeExpr::Named(name, _), Type::Record(fields)) if !primitive(name) => {
                let Some((file, found)) = self.find(at.file, name) else {
                    return;
                };
                let shape = found.map(|i| self.files[file].file.shapes[i].clone());
                let name = shape.as_ref().map_or(name, |shape| &shape.name);
                let used = Use {
                    source: at.sources[0].clone(),
                    argument: at.argument,
                    fields: fields.clone(),
                };
                let uses = self.uses.entry((file, name.clone())).or_default();
                if uses.contains(&used) {
                    return;
                }
                uses.push(used);
                let at = At { file, ..at.clone() };
                for old in shape.iter().flat_map(|shape| &shape.fields) {
                    if let Some(field) = fields.iter().find(|field| field.name == old.name) {
                        self.collect(&old.ty, &field.ty, &at);
                    }
                }
            }
            _ => {}
        }
    }

    /// Contract takes one shape for one function. When several files miss the shape of a
    /// function, the one that uses none of the others declares it for them.
    pub(super) fn share(&mut self) {
        let mut missing: BTreeSet<_> = self
            .uses
            .keys()
            .filter(|(file, name)| {
                self.unknown.contains(name) && matches!(self.find(*file, name), Some((_, None)))
            })
            .cloned()
            .collect();
        while let Some(key) = missing.pop_first() {
            // A component using two queries connects the files that use either query.
            let mut group = vec![key];
            let mut i = 0;
            while let Some(key) = group.get(i) {
                let same = |other: &(usize, String)| {
                    other.1 == key.1
                        && self.uses[key].iter().any(|used| {
                            self.uses[other]
                                .iter()
                                .any(|u| u.source == used.source && u.argument == used.argument)
                        })
                };
                let more: Vec<_> = missing.extract_if(.., same).collect();
                group.extend(more);
                i += 1;
            }
            let last = |(file, _): &&(usize, String)| {
                !group
                    .iter()
                    .any(|(other, _)| other != file && self.reaches(*file, *other))
            };
            if let Some((home, _)) = group.iter().find(last) {
                for key in group.iter().filter(|key| key.0 != *home) {
                    self.homes.insert(key.clone(), *home);
                }
            }
        }
        // The uses keep the order of the calls, in which the answers come first.
        for (key, home) in self.homes.clone() {
            let moved = self.uses.remove(&key).unwrap_or_default();
            let uses = self.uses.entry((home, key.1)).or_default();
            uses.extend(moved);
            uses.sort_by_key(|used| used.argument);
            let mut seen: Vec<Use> = Vec::new();
            uses.retain(|used| {
                let new = !seen.contains(used);
                seen.push(used.clone());
                new
            });
        }
    }

    /// Whether `file` uses `other`, itself or through another file.
    fn reaches(&self, file: usize, other: usize) -> bool {
        let mut seen = BTreeSet::from([file]);
        let mut next = vec![file];
        while let Some(at) = next.pop() {
            let folder = self.files[at].path.parent();
            for used in &self.files[at].file.uses {
                let path = folder.and_then(|dir| dir.join(&used.path).canonicalize().ok());
                let file = self
                    .files
                    .iter()
                    .position(|f| Some(&f.path) == path.as_ref());
                next.extend(file.filter(|file| seen.insert(*file)));
            }
        }
        seen.contains(&other)
    }

    /// The fields that one shape needs for all of `uses`, and where two functions disagree.
    /// A shape has one direction: the answers set its fields, and an argument only has to take them.
    pub(super) fn join(
        &self,
        uses: &[Use],
        file: usize,
        shape: Option<&ShapeDecl>,
    ) -> (Option<Vec<Field>>, Vec<Apart>) {
        let Some((first, rest)) = uses.split_first() else {
            return (None, Vec::new());
        };
        let declared = |name: &str| {
            let shape = shape?;
            let field = shape.fields.iter().find(|field| field.name == name)?;
            let mut ty = &field.ty;
            while let TypeExpr::Option(inner, _)
            | TypeExpr::List(inner, _)
            | TypeExpr::BoundedList(inner, ..) = ty
            {
                ty = inner;
            }
            let record = match ty {
                TypeExpr::Named(name, _) => matches!(self.find(file, name), Some((_, Some(_)))),
                _ => false,
            };
            let key = (shape.name.clone(), name.to_owned());
            let defaults = self.files[file].file.vnext().map(|v| &v.field_defaults);
            Some(Declared {
                default: defaults.is_some_and(|defaults| defaults.contains_key(&key)),
                shape: record,
            })
        };
        let compare = |first: &Use, next: &Use, fields: &[Field]| {
            let mut apart = Vec::new();
            let mut pair = Pair {
                first,
                next,
                apart: &mut apart,
            };
            let joined = if next.argument == first.argument {
                Some(pair.join(fields, &next.fields, "", &declared))
            } else {
                pair.passes(fields, &declared);
                None
            };
            (joined, apart)
        };
        let mut apart = Vec::new();
        let mut fields = first.fields.clone();
        for (i, next) in rest.iter().enumerate() {
            let (joined, mut found) = compare(first, next, &fields);
            fields = joined.unwrap_or(fields);
            // A join can add or drop a field. Attribute each difference to an actual pair.
            if i > 0 && !found.is_empty() {
                let pairs: Vec<_> = uses[..=i]
                    .iter()
                    .filter(|used| used.argument == first.argument)
                    .flat_map(|used| compare(used, next, &used.fields).1)
                    .collect();
                for diff in &mut found {
                    if let Some(pair) = pairs
                        .iter()
                        .filter(|pair| pair.path == diff.path)
                        .min_by_key(|pair| pair.types != diff.types)
                    {
                        *diff = pair.clone();
                    }
                }
            }
            apart.extend(found);
        }
        (Some(fields), apart)
    }
}

/// Two functions, and what they disagree on.
struct Pair<'a> {
    first: &'a Use,
    next: &'a Use,
    apart: &'a mut Vec<Apart>,
}

impl Pair<'_> {
    fn differ(&mut self, path: &str, first: Option<&Field>, next: Option<&Field>) {
        let place = |used: &Use| {
            let verb = if used.argument { "takes" } else { "answers" };
            format!("what `{}` {verb}", used.source)
        };
        let (a, b) = (place(self.first), place(self.next));
        let text = match (first, next) {
            (Some(first), Some(next)) => {
                let (first, next) = (field_text(first), field_text(next));
                format!("`{path}` is `{first}` in {a} and `{next}` in {b}")
            }
            (Some(_), None) => format!("`{path}` is in {a}, but not in {b}"),
            _ => format!("`{path}` is in {b}, but not in {a}"),
        };
        self.apart.push(Apart {
            text,
            sources: [self.first.source.clone(), self.next.source.clone()],
            path: path.to_owned(),
            types: first.is_some() && next.is_some(),
        });
    }

    fn join(
        &mut self,
        first: &[Field],
        next: &[Field],
        path: &str,
        declared: &dyn Fn(&str) -> Option<Declared>,
    ) -> Vec<Field> {
        let argument = self.first.argument;
        let mut joined = Vec::new();
        for a in first {
            let path = format!("{path}{}", a.name);
            let kept = declared(&a.name);
            let Some(b) = next.iter().find(|b| b.name == a.name) else {
                self.alone(a, true, &path, kept, &mut joined);
                continue;
            };
            let ty = match kept {
                Some(Declared { shape: true, .. }) if records(&a.ty, &b.ty) => Some(a.ty.clone()),
                _ => self.ty(&a.ty, &b.ty, &path),
            };
            match ty {
                Some(ty) => joined.push(Field {
                    name: a.name.clone(),
                    optional: match argument {
                        true => a.optional && b.optional,
                        false => a.optional || b.optional,
                    },
                    undefined: a.undefined || b.undefined,
                    ty,
                }),
                None => self.differ(&path, Some(a), Some(b)),
            }
        }
        for b in next {
            if !first.iter().any(|a| a.name == b.name) {
                let path = format!("{path}{}", b.name);
                self.alone(b, false, &path, declared(&b.name), &mut joined);
            }
        }
        joined
    }

    /// Join a field that only one of the functions has.
    fn alone(
        &mut self,
        field: &Field,
        first: bool,
        path: &str,
        kept: Option<Declared>,
        joined: &mut Vec<Field>,
    ) {
        // The type checker refuses an answer with a field that the shape lacks, but not such an
        // argument.
        let (fits, keep) = match self.first.argument {
            true => (kept.is_some() || field.optional, kept.is_some()),
            false => (
                field.optional || field.undefined || kept.is_some_and(|kept| kept.default),
                true,
            ),
        };
        if keep {
            joined.push(field.clone());
        }
        if !fits {
            let (a, b) = if first {
                (Some(field), None)
            } else {
                (None, Some(field))
            };
            self.differ(path, a, b);
        }
    }

    /// The type that holds what both answer, or that both take.
    fn ty(&mut self, a: &Type, b: &Type, path: &str) -> Option<Type> {
        let argument = self.first.argument;
        let option = |ty: Type| Type::Option(Box::new(ty));
        let nullable = |ty: Type| if argument { ty } else { option(ty) };
        Some(match (a, b) {
            _ if a == b => a.clone(),
            (Type::Any, ty) | (ty, Type::Any) => ty.clone(),
            (Type::Option(a), Type::Option(b)) => option(self.ty(a, b, path)?),
            (Type::Option(a), b) => nullable(self.ty(a, b, path)?),
            (a, Type::Option(b)) => nullable(self.ty(a, b, path)?),
            (Type::List(a), Type::List(b)) => Type::List(Box::new(self.ty(a, b, path)?)),
            (Type::Enum(a), Type::Enum(b)) => {
                let words: Vec<_> = if argument {
                    a.iter().filter(|word| b.contains(word)).cloned().collect()
                } else {
                    let more = b.iter().filter(|word| !a.contains(word));
                    a.iter().chain(more).cloned().collect()
                };
                (!words.is_empty()).then_some(Type::Enum(words))?
            }
            (Type::String, Type::Enum(words)) | (Type::Enum(words), Type::String) => {
                if argument {
                    Type::Enum(words.clone())
                } else {
                    Type::String
                }
            }
            (Type::Record(a), Type::Record(b)) => {
                Type::Record(self.join(a, b, &format!("{path}."), &|_| None))
            }
            _ => return None,
        })
    }

    /// Find the fields of an argument that a shape with the answered `fields` cannot give.
    fn passes(&mut self, fields: &[Field], declared: &dyn Fn(&str) -> Option<Declared>) {
        for wanted in &self.next.fields {
            let field = fields.iter().find(|field| field.name == wanted.name);
            let fits = match field {
                Some(field) => {
                    let missing = (field.optional || field.undefined) && !wanted.optional;
                    !missing && passes(&field.ty, &wanted.ty)
                }
                None => wanted.optional || declared(&wanted.name).is_some_and(|kept| kept.default),
            };
            if !fits {
                self.differ(&wanted.name, field, Some(wanted));
            }
        }
    }
}

/// Whether both types are records, as they are or in the same lists.
fn records(a: &Type, b: &Type) -> bool {
    match (a, b) {
        (Type::Option(a), b) => records(a, b),
        (a, Type::Option(b)) => records(a, b),
        (Type::List(a), Type::List(b)) => records(a, b),
        (Type::Record(_), Type::Record(_)) => true,
        _ => false,
    }
}

/// Whether a function that takes `wanted` takes every `ty`. The type checker compares what this
/// cannot: records, which have shapes of their own, and types that Contract does not have.
fn passes(ty: &Type, wanted: &Type) -> bool {
    match (ty, wanted) {
        (Type::Any | Type::Other(_), _) | (_, Type::Any | Type::Other(_)) => true,
        (Type::Option(ty), Type::Option(wanted)) => passes(ty, wanted),
        (ty, Type::Option(wanted)) => passes(ty, wanted),
        (Type::List(ty), Type::List(wanted)) => passes(ty, wanted),
        (Type::Enum(words), Type::Enum(taken)) => words.iter().all(|word| taken.contains(word)),
        (Type::Enum(_), Type::String) | (Type::Record(_), Type::Record(_)) => true,
        _ => ty == wanted,
    }
}

fn field_text(field: &Field) -> String {
    let ty = type_text(&field.ty);
    match (field.optional || field.undefined) && !ty.ends_with('?') {
        true => ty + "?",
        false => ty,
    }
}

/// `ty` in Contract's spelling, without the fields of a record.
fn type_text(ty: &Type) -> String {
    match ty {
        Type::Number => "number".into(),
        Type::String => "string".into(),
        Type::Bool => "bool".into(),
        Type::Enum(words) => {
            let words: Vec<_> = words.iter().map(|word| json!(word).to_string()).collect();
            format!("enum<{}>", words.join(", "))
        }
        Type::Option(ty) => type_text(ty) + "?",
        Type::List(ty) => list(type_text(ty)),
        Type::Record(_) => "{ … }".into(),
        Type::Any => "any".into(),
        Type::Other(text) => text.split_whitespace().collect::<Vec<_>>().join(" "),
    }
}
