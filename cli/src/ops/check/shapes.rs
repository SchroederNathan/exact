//! The shapes of a Convex app follow its backend. When a command refuses the app's types, this
//! compares each shape that names an answer or an argument of `app.ts` with the function's own
//! TypeScript type, and writes the shape that is missing or old. The types come from
//! `convex/_generated`, offline.

mod draft;
mod together;

use super::*;
use contract_syntax::ast::{Param, UseName};
use contract_syntax::lex_raw::{scan_raw, RawKind, RawToken};
use contract_syntax::{Expr, File, IdCarrier, ShapeDecl, Stmt, TypeExpr};
use draft::{drafts, errors, repaired, reports, Place};
use exact_js_ts_build::signatures::{convex_signatures, Field, Signature, Type};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use together::Use;

const TYPE_CHECK: &str = "TypeScript type check failed:";

/// Explain the refusal of the app whose Contract is `entry` by its shapes. Returns whether that
/// changed the findings, which name files as `cwd` sees them.
pub(in crate::ops) fn explain(
    cwd: &Path,
    entry: &Path,
    host: Option<&str>,
    findings: &mut Vec<Diagnostic>,
) -> bool {
    let Some(root) = entry.parent().filter(|root| root.join("app.ts").is_file()) else {
        return false;
    };
    if entry.file_name().is_none_or(|name| name != "app.contract") || !findings.iter().any(refused)
    {
        return false;
    }
    // The package needs a session actor.
    if contract::Manifest::read(root).map_or(true, |app| app.data_actor().is_empty()) {
        return false;
    }
    let mut shapes = Shapes::read(cwd, entry, host);
    // A command can stop at the first error, so its findings do not name every missing shape.
    shapes.errors = errors(entry, host, &shapes.files);
    let errors = shapes.errors.iter();
    shapes.unknown = errors.filter_map(|e| unknown(&e.message)).collect();
    let calls = shapes.calls();
    let names = calls.iter().map(|call| call.source.clone()).collect();
    // The command itself reports missing tools and a folder that cannot be read.
    let Ok(Some(signatures)) = convex_signatures(root, &names) else {
        return false;
    };
    for call in &calls {
        if let Some((ty, at)) = call.value(&signatures) {
            shapes.collect(&call.ty, ty, &at);
        }
    }
    shapes.share();
    for call in &calls {
        if let Some((ty, at)) = call.value(&signatures) {
            shapes.compare(call, ty, &at);
        }
    }
    shapes.report(cwd, entry, host, &signatures, findings)
}

/// Explain the refusals of `exact test`, which can run the tests of several apps. Each app is
/// explained by itself, because two of them can have an error in the same place.
pub(in crate::ops) fn explain_tests(request: &Request, findings: &mut Vec<Diagnostic>) {
    if !findings.iter().any(refused) {
        return;
    }
    let cwd = &request.cwd;
    let targets = request.strings("target");
    let app = |d: &Diagnostic| {
        // The type checker names the file in full, and the contract compiler in a range.
        let mut lines = d.message.lines();
        let folder = match lines.find_map(|line| Some(line.split_once("app.ts(")?.0)) {
            Some(folder) => PathBuf::from(folder),
            None => cwd.join(&d.range.as_ref()?.file).parent()?.to_owned(),
        };
        let mut entries = folder.ancestors().map(|folder| folder.join("app.contract"));
        entries.find(|entry| entry.is_file())
    };
    let same = |a: &Path, b: &Path| a == b || a.canonicalize().ok() == b.canonicalize().ok();
    let mut apps: Vec<(PathBuf, Option<&str>, Vec<Diagnostic>)> = Vec::new();
    let mut rest = Vec::new();
    for d in std::mem::take(findings) {
        let Some(entry) = app(&d) else {
            rest.push(d);
            continue;
        };
        // The test runner prefixes each targeted finding with the platform it ran on.
        let host = request.host.or_else(|| {
            let (name, _) = d.message.split_once(": ")?;
            targets
                .iter()
                .find(|target| *target == name)
                .map(String::as_str)
        });
        match apps
            .iter_mut()
            .find(|(known, target, _)| *target == host && same(known, &entry))
        {
            Some((_, _, found)) => found.push(d),
            None => apps.push((entry, host, vec![d])),
        }
    }
    for (entry, host, mut found) in apps {
        explain(cwd, &entry, host, &mut found);
        findings.append(&mut found);
    }
    findings.append(&mut rest);
}

/// Whether `d` can be about a shape. A build is also refused for its signing or a missing tool,
/// and a test for what the app does.
fn refused(d: &Diagnostic) -> bool {
    d.severity == exact_diag::Severity::Error
        && (matches!(d.id.as_str(), "check.finding" | "web.input-invalid")
            || refuses_types(&d.message))
}

/// Whether `message` is of the TypeScript checker, or of the contract compiler about a type.
pub(in crate::ops) fn refuses_types(message: &str) -> bool {
    message.contains(TYPE_CHECK) || message.contains("[type-")
}

/// One place where Contract gives a type to what a function answers or takes.
struct Call {
    file: usize,
    source: String,
    /// The parameter, or none for the answer.
    param: Option<usize>,
    ty: TypeExpr,
}

impl Call {
    /// The function's own type for the value, and where that is.
    fn value<'a>(&self, signatures: &'a BTreeMap<String, Signature>) -> Option<(&'a Type, At)> {
        let signature = signatures.get(&self.source)?;
        let ty = match self.param {
            None => &signature.answer,
            Some(i) => signature.params.get(i)?,
        };
        let at = At {
            sources: vec![self.source.clone()],
            argument: self.param.is_some(),
            file: self.file,
            path: self.source.clone(),
            name: String::new(),
        };
        Some((ty, at))
    }
}

struct Source {
    path: PathBuf,
    shown: String,
    text: String,
    file: File,
    /// Whether the app owns the file, so that a fix may edit it.
    own: bool,
    /// The declarations to add, and the edits of those that are there.
    added: Vec<String>,
    edits: Vec<Replacement>,
}

#[derive(Default)]
struct Shapes {
    files: Vec<Source>,
    /// The names that the contract compiler does not know. Others can be built in.
    unknown: BTreeSet<String>,
    /// The errors of the contract compiler.
    errors: Vec<Place>,
    /// What the functions have for each shape, by the file that declares it or has to.
    uses: BTreeMap<(usize, String), Vec<Use>>,
    /// For a name that several files miss, the one that declares it for the others.
    homes: BTreeMap<(usize, String), usize>,
    seen: BTreeSet<(usize, String)>,
    problems: Vec<Problem>,
    /// Reads of a renamed field are updated by the author after the declaration changes.
    renamed: Vec<(String, String)>,
}

struct Problem {
    /// The functions whose type errors it explains.
    sources: Vec<String>,
    /// The name of a missing shape, and the files that miss it.
    missing: Option<(Vec<usize>, String)>,
    message: String,
    range: Option<Range>,
    fixed: bool,
}

/// Where a comparison is: the functions that have the value, whether it goes into them, the file
/// and the path of the value as a person would write it.
#[derive(Clone)]
struct At {
    sources: Vec<String>,
    argument: bool,
    file: usize,
    path: String,
    /// The name for a shape that has none yet.
    name: String,
}

impl At {
    fn inside(&self, field: &str, name: &str) -> At {
        At {
            path: format!("{}.{field}", self.path),
            name: format!("{name}{}", pascal(field)),
            ..self.clone()
        }
    }
}

fn pascal(field: &str) -> String {
    let words = field.split('_').filter(|word| !word.is_empty());
    words
        .map(|word| {
            let mut letters = word.chars();
            let first = letters.next().into_iter().flat_map(char::to_uppercase);
            first.chain(letters).collect::<String>()
        })
        .collect()
}

impl Shapes {
    fn read(cwd: &Path, entry: &Path, host: Option<&str>) -> Shapes {
        let graph = contract::CompileSession::for_target(host).source_graph(entry);
        let files = graph.sources.iter().filter_map(|source| {
            let text = std::fs::read_to_string(&source.path).ok()?;
            // A style can inherit from a base that only the merged program knows.
            let mut file = contract_syntax::parse_source(&text, 0)
                .or_else(|_| contract_syntax::parse_source_partial_raw(&text, 0))
                .ok()?;
            if let Some(target) = host {
                let dir = source.path.parent()?;
                for used in file.uses.iter_mut().filter(|u| u.by_platform) {
                    // Follow the sibling only when the compiler loaded it for this target.
                    let Some(stem) = used.path.strip_suffix(".contract") else {
                        continue;
                    };
                    let sibling = format!("{stem}.{target}.contract");
                    if dir
                        .join(&sibling)
                        .canonicalize()
                        .is_ok_and(|p| graph.sources.iter().any(|s| s.path == p))
                    {
                        used.path = sibling;
                    }
                }
            }
            Some(Source {
                shown: rel_display(cwd, &source.path.to_string_lossy()),
                file,
                own: source.origin == contract::Origin::App,
                path: source.path.clone(),
                text,
                added: Vec::new(),
                edits: Vec::new(),
            })
        });
        Shapes {
            files: files.collect(),
            ..Shapes::default()
        }
    }

    /// Answers come first: a shape that is also an argument follows what the backend answers.
    fn calls(&self) -> Vec<Call> {
        let (mut calls, mut arguments) = (Vec::new(), Vec::new());
        for (file, source) in self.files.iter().enumerate() {
            for component in &source.file.components {
                let mut take = |name: &str, args: &[Expr], known: &[&[Param]]| {
                    for (i, arg) in args.iter().enumerate() {
                        if let Some(ty) = argument(arg, known) {
                            arguments.push(Call {
                                file,
                                source: name.to_owned(),
                                param: Some(i),
                                ty,
                            });
                        }
                    }
                };
                for resource in &component.resources {
                    take(&resource.source, &resource.args, &[&component.props]);
                    calls.push(Call {
                        file,
                        source: resource.source.clone(),
                        param: None,
                        ty: resource.shape.clone(),
                    });
                }
                for action in &component.actions {
                    let mut blocks = vec![&action.body[..]];
                    while let Some(block) = blocks.pop() {
                        for statement in block {
                            blocks.extend(statement.blocks());
                            let Stmt::Send {
                                target,
                                source,
                                args,
                                ..
                            } = statement
                            else {
                                continue;
                            };
                            take(source, args, &[&action.params, &component.props]);
                            let replies = component.mutations.iter().filter(|m| m.name == *target);
                            calls.extend(replies.map(|mutation| Call {
                                file,
                                source: source.clone(),
                                param: None,
                                ty: mutation.shape.clone(),
                            }));
                        }
                    }
                }
            }
        }
        calls.extend(arguments);
        calls
    }

    fn compare(&mut self, call: &Call, ty: &Type, at: &At) {
        let Ok(Some(new)) = self.fit(&call.ty, ty, at) else {
            return;
        };
        let source = &self.files[call.file];
        let range =
            contract::edits::diagnostic_ranges(source.shown.clone(), &source.text)(call.ty.span());
        self.problems.push(Problem {
            sources: at.sources.clone(),
            missing: None,
            message: format!(
                "{} `{new}`, not the type here.",
                have(&at.sources, at.argument)
            ),
            range,
            fixed: false,
        });
    }

    /// The type to write in place of `written` for a value of type `ty`, or none if it fits.
    /// It fails if Contract has no such type, which is then one of the problems.
    fn fit(&mut self, written: &TypeExpr, ty: &Type, at: &At) -> Result<Option<String>, ()> {
        let wrap = |inner: Option<String>, suffix: &str| inner.map(|inner| inner + suffix);
        Ok(match (written, ty) {
            (_, Type::Any) | (TypeExpr::Infer(_), _) => None,
            (TypeExpr::Option(written, _), Type::Option(ty)) => {
                wrap(self.fit(written, ty, at)?, "?")
            }
            (TypeExpr::Option(written, _), ty) if !at.argument => {
                wrap(self.fit(written, ty, at)?, "?")
            }
            (written, Type::Option(ty)) => {
                let new = self.fit(written, ty, at)?;
                match at.argument {
                    true => new,
                    false => Some(new.unwrap_or_else(|| written.to_string()) + "?"),
                }
            }
            (TypeExpr::List(written, _) | TypeExpr::BoundedList(written, ..), Type::List(ty)) => {
                self.fit(written, ty, at)?.map(list)
            }
            (TypeExpr::Id(_, IdCarrier::String, _), Type::String)
            | (TypeExpr::Id(_, IdCarrier::Number, _), Type::Number) => None,
            (TypeExpr::Enum(written, _), Type::Enum(words)) => {
                let (from, to) = if at.argument {
                    (written, words)
                } else {
                    (words, written)
                };
                match from.iter().all(|word| to.contains(word)) {
                    true => None,
                    false => Some(self.write(ty, at)?),
                }
            }
            (TypeExpr::Named(name, _), Type::Record(fields)) if !primitive(name) => {
                self.shape(name, fields, at)?;
                None
            }
            // A union of records can fit a declared shape. The type checker decides that.
            (TypeExpr::Named(name, _), Type::Other(_))
                if !primitive(name) && !self.unknown.contains(name) =>
            {
                None
            }
            (TypeExpr::Named(name, _), ty) => match (name.as_str(), ty) {
                ("number", Type::Number) | ("string", Type::String) | ("bool", Type::Bool) => None,
                ("string", Type::Enum(_)) if !at.argument => None,
                // A named enum of the app is no shape.
                (name, Type::String | Type::Enum(_)) if !primitive(name) => None,
                _ => Some(self.write(ty, at)?),
            },
            _ => Some(self.write(ty, at)?),
        })
    }

    /// `ty` in Contract's spelling. A record gets a shape named after its place.
    fn write(&mut self, ty: &Type, at: &At) -> Result<String, ()> {
        Ok(match ty {
            Type::Number => "number".into(),
            Type::String => "string".into(),
            Type::Bool => "bool".into(),
            Type::Enum(words) => {
                let words: Vec<_> = words.iter().map(|word| json!(word).to_string()).collect();
                format!("enum<{}>", words.join(", "))
            }
            Type::Option(ty) => self.write(ty, at)? + "?",
            Type::List(ty) => list(self.write(ty, at)?),
            Type::Record(fields) => {
                if at.name.is_empty() {
                    return Err(());
                }
                let name = self.name(fields, at);
                match self.find(at.file, &name) {
                    Some((_, Some(_))) => self.shape(&name, fields, at)?,
                    _ => drop(self.new_shape(&name, fields, at)?),
                }
                name
            }
            Type::Any => return self.refuse("any", at),
            Type::Other(text) => return self.refuse(text, at),
        })
    }

    fn refuse<T>(&mut self, ty: &str, at: &At) -> Result<T, ()> {
        let ty = ty.split_whitespace().collect::<Vec<_>>().join(" ");
        self.problems.push(Problem {
            sources: at.sources[..1].to_vec(),
            missing: None,
            message: format!(
                "A Contract shape cannot hold `{}`, which is `{ty}`. In app.ts, convert it to a type that Contract has.",
                at.path
            ),
            range: None,
            fixed: false,
        });
        Err(())
    }

    /// The file and the index of the shape that `file` calls `name`. The index is none if the
    /// file has no such name, and the whole is none if the name is no shape of the app.
    fn find(&self, file: usize, name: &str) -> Option<(usize, Option<usize>)> {
        let source = &self.files[file];
        let position = |file: &File, name: &str| file.shapes.iter().position(|s| s.name == name);
        if let Some(at) = position(&source.file, name) {
            return Some((file, Some(at)));
        }
        if source.file.enums.iter().any(|e| e.name == name) {
            return None;
        }
        for used in &source.file.uses {
            let brought = |n: &&UseName| n.alias.as_deref().unwrap_or(&n.name) == name;
            if let Some(brought) = used.names.iter().find(brought) {
                let path = source.path.parent()?.join(&used.path).canonicalize().ok()?;
                let file = self.files.iter().position(|source| source.path == path)?;
                return Some((file, Some(position(&self.files[file].file, &brought.name)?)));
            }
        }
        let home = self.homes.get(&(file, name.to_owned()));
        Some((*home.unwrap_or(&file), None))
    }

    /// Compare the shape that the file calls `name`, or write it.
    fn shape(&mut self, name: &str, fields: &[Field], at: &At) -> Result<(), ()> {
        let Some((file, found)) = self.find(at.file, name) else {
            return Ok(());
        };
        let shape = found.map(|i| self.files[file].file.shapes[i].clone());
        let name = shape.as_ref().map_or(name, |shape| &shape.name).to_owned();
        let name = name.as_str();
        let key = (file, name.to_owned());
        if !self.files[file].own || !self.seen.insert(key.clone()) {
            return Ok(());
        }
        if shape.is_none() && !self.unknown.contains(name) {
            return Ok(());
        }
        let uses = self.uses.remove(&key).unwrap_or_default();
        let (joined, apart) = self.join(&uses, file, shape.as_ref());
        let fields = joined.as_deref().unwrap_or(fields);
        let mut sources: Vec<String> = Vec::new();
        for used in uses.iter().filter(|used| used.argument == at.argument) {
            if !sources.contains(&used.source) {
                sources.push(used.source.clone());
            }
        }
        if sources.is_empty() {
            sources.clone_from(&at.sources);
        }
        let at = &At {
            file,
            sources,
            ..at.clone()
        };
        // The files that miss the name, for the errors that say so.
        let missing = shape.is_none().then(|| {
            let homes = self
                .homes
                .iter()
                .filter(|(k, home)| k.1 == name && **home == file);
            let mut files: Vec<_> = homes.map(|((file, _), _)| *file).collect();
            files.push(file);
            (files, name.to_owned())
        });
        let explained = self.problems.len();
        if !apart.is_empty() {
            let range = shape
                .as_ref()
                .and_then(|shape| self.range(file, shape.span));
            let mut names: Vec<String> = Vec::new();
            for source in apart.iter().flat_map(|apart| &apart.sources) {
                if !names.contains(source) {
                    names.push(source.clone());
                }
            }
            let texts: Vec<_> = apart.into_iter().map(|apart| apart.text).collect();
            // The type checker compares every function with the declared shape.
            let mut sources = names.clone();
            sources.extend(uses.iter().map(|used| used.source.clone()));
            self.problems.push(Problem {
                message: format!(
                    "One `{name}` cannot fit {}. {}. Give one of them a shape of its own.",
                    listed(&names),
                    texts.join(". ")
                ),
                sources,
                missing,
                range,
                fixed: false,
            });
            return Err(());
        }
        let done = match shape {
            Some(shape) => self.changed_shape(&shape, fields, at),
            None => self.missing_shape(name, fields, at, missing),
        };
        // The fix also repairs what the other functions have for the shape.
        for problem in &mut self.problems[explained..] {
            if problem.fixed && problem.sources == at.sources {
                problem
                    .sources
                    .extend(uses.iter().map(|used| used.source.clone()));
            }
        }
        done
    }

    fn range(&self, file: usize, span: contract_syntax::Span) -> Option<Range> {
        let source = &self.files[file];
        contract::edits::diagnostic_ranges(source.shown.clone(), &source.text)(span)
    }

    fn missing_shape(
        &mut self,
        name: &str,
        fields: &[Field],
        at: &At,
        missing: Option<(Vec<usize>, String)>,
    ) -> Result<(), ()> {
        let rows = self.new_shape(name, fields, at)?;
        self.problems.push(Problem {
            sources: at.sources.clone(),
            missing,
            message: format!(
                "Declare `{name}`, which {}, with {}.",
                have(&at.sources, at.argument),
                rows.join(", ")
            ),
            range: None,
            fixed: true,
        });
        Ok(())
    }

    fn changed_shape(&mut self, shape: &ShapeDecl, fields: &[Field], at: &At) -> Result<(), ()> {
        let file = at.file;
        let added = self.files[file].added.len();
        let compared = self.compare_shape(shape, fields, at);
        // Nothing uses the new shapes if this one stays as it is.
        if compared != Ok(true) {
            self.files[file].added.truncate(added);
        }
        compared.map(drop)
    }

    /// Add a declaration and return its fields. Those of its own fields follow it.
    fn new_shape(&mut self, name: &str, fields: &[Field], at: &At) -> Result<Vec<String>, ()> {
        let place = self.files[at.file].added.len();
        self.files[at.file].added.push(format!("type {name} = "));
        let rows: Result<Vec<_>, ()> = fields
            .iter()
            .filter(|field| !(at.argument && field.optional))
            .map(|field| self.field(field, name, at))
            .collect();
        let added = &mut self.files[at.file].added;
        match &rows {
            Ok(rows) => {
                let line = format!("type {name} = {{ {} }}\n", rows.join(", "));
                added[place] = if line.len() <= 80 {
                    line
                } else {
                    format!("type {name} = {{\n  {},\n}}\n", rows.join(",\n  "))
                };
            }
            Err(()) => added.truncate(place),
        }
        rows
    }

    /// A name for a record at `at` that no other declaration has, or the name of the shape there
    /// if it has the same fields.
    fn name(&self, fields: &[Field], at: &At) -> String {
        let source = &self.files[at.file];
        let same = |shape: &ShapeDecl| {
            let known = |field: &Field| shape.fields.iter().any(|old| old.name == field.name);
            shape.fields.len() == fields.len() && fields.iter().all(known)
        };
        let free = |name: &String| {
            let mut used = source.file.uses.iter().flat_map(|used| &used.names);
            let written = format!("type {name} = ");
            !used.any(|used| used.alias.as_ref().unwrap_or(&used.name) == name)
                && !source.file.enums.iter().any(|known| known.name == *name)
                && !source
                    .file
                    .vnext()
                    .is_some_and(|v| v.enum_vocabs.contains_key(name))
                && !source
                    .file
                    .components
                    .iter()
                    .any(|known| known.name == *name)
                && !source.added.iter().any(|added| added.starts_with(&written))
                && source
                    .file
                    .shapes
                    .iter()
                    .all(|shape| shape.name != *name || same(shape))
        };
        let numbered = (2..).map(|n| format!("{}{n}", at.name));
        let mut names = std::iter::once(at.name.clone()).chain(numbered);
        names.find(free).expect("numbers do not end")
    }

    /// The row for a field that the shape `owner` does not have yet.
    fn field(&mut self, field: &Field, owner: &str, at: &At) -> Result<String, ()> {
        let at = at.inside(&field.name, owner);
        let sample = format!("type A = {{ {}: string }}\n", field.name);
        if contract_syntax::parse(&sample).is_err() {
            return self.refuse(
                &format!("a field that Contract cannot name, {:?}", field.name),
                &at,
            );
        }
        let ty = self.write(&field.ty, &at)?;
        Ok(row(field, &ty, left_out(field, &at)))
    }

    /// Compare a declared shape. Returns whether the fix can write what it lacks.
    fn compare_shape(&mut self, shape: &ShapeDecl, fields: &[Field], at: &At) -> Result<bool, ()> {
        let name = &shape.name;
        let written = Written::of(&self.files[at.file], shape);
        let default = |field: &str| {
            let defaults = &self.files[at.file].file.vnext()?.field_defaults;
            let default = defaults.get(&(name.clone(), field.to_owned()))?;
            Some(default.literal == contract_syntax::FieldLiteral::None)
        };
        let defaults: Vec<_> = shape
            .fields
            .iter()
            .map(|field| default(&field.name))
            .collect();
        let mut fresh = Vec::new();
        for field in fields {
            let known = shape.fields.iter().any(|old| old.name == field.name);
            if !known && !(at.argument && field.optional) {
                fresh.push((field, self.field(field, name, at)?));
            }
        }
        let (mut rows, mut changes, mut place) = (Vec::new(), Vec::new(), None);
        for (i, old) in shape.fields.iter().enumerate() {
            let row = written.as_ref().map_or("", |written| &written.rows[i]);
            let Some(field) = fields.iter().find(|field| field.name == old.name) else {
                // A new field of the same type is this one under another name.
                let ty = |row: &str| Some(row.split_once(':')?.1.trim().to_owned());
                let renamed = fresh
                    .iter()
                    .position(|(_, new)| ty(row).is_some() && ty(new) == ty(row));
                // The app fills a field with a default itself.
                if renamed.is_none() && defaults[i].is_some() {
                    rows.push(row.to_owned());
                    continue;
                }
                place.get_or_insert(old.span);
                changes.push(match renamed.map(|at| fresh.remove(at).1) {
                    Some(new) => {
                        self.renamed.push((name.clone(), old.name.clone()));
                        rows.push(new.clone());
                        format!("`{}` is now `{new}`", old.name)
                    }
                    None => format!("`{}` is gone", old.name),
                });
                continue;
            };
            let new = self.fit(&old.ty, &field.ty, &at.inside(&field.name, name))?;
            let optional = left_out(field, at);
            let new = match new {
                Some(ty) => Some(self::row(field, &ty, optional || defaults[i] == Some(true))),
                None if optional && defaults[i].is_none() => Some(self.field(field, name, at)?),
                None => None,
            };
            if let Some(new) = &new {
                place.get_or_insert(old.span);
                changes.push(format!("`{}` is now `{new}`", old.name));
            }
            rows.push(new.unwrap_or_else(|| row.to_owned()));
        }
        for (field, new) in fresh {
            changes.push(format!("`{}` is new, as `{new}`", field.name));
            rows.push(new);
        }
        if changes.is_empty() {
            return Ok(true);
        }
        let range = self.range(at.file, place.unwrap_or(shape.span));
        let source = &mut self.files[at.file];
        let fixed = written.is_some();
        if let Some(written) = written {
            source.edits.push(written.replace(&rows));
        }
        self.problems.push(Problem {
            sources: at.sources.clone(),
            missing: None,
            message: format!(
                "`{name}` is old. In what {}, {}.",
                have(&at.sources, at.argument),
                changes.join(", ")
            ),
            range,
            fixed,
        });
        Ok(fixed)
    }

    fn report(
        mut self,
        cwd: &Path,
        entry: &Path,
        host: Option<&str>,
        signatures: &BTreeMap<String, Signature>,
        findings: &mut Vec<Diagnostic>,
    ) -> bool {
        if self.problems.is_empty() {
            return false;
        }
        // Apple previews can name the same source by its absolute path.
        for range in findings.iter_mut().filter_map(|d| d.range.as_mut()) {
            if Path::new(&range.file).is_absolute() {
                range.file = rel_display(cwd, &range.file);
            }
        }
        let problems = std::mem::take(&mut self.problems);
        let mut drafts = drafts(&mut self.files);
        let repaired = repaired(entry, host, &self, &mut drafts);
        // One fix has every shape, because a shape can need another one.
        let fix = Fix::edit(
            "Write the shapes that app.ts has",
            Applicability::MachineApplicable,
            drafts
                .into_iter()
                .map(|(file, draft)| FileEdit {
                    file: self.files[file].shown.clone(),
                    revision: exact_diag::revision(self.files[file].text.as_bytes()),
                    replacements: draft,
                })
                .collect(),
        );
        let mut found = Vec::new();
        for problem in problems {
            for source in &problem.sources {
                for d in findings.iter_mut() {
                    d.message = without(&d.message, source, signatures[source].at);
                }
            }
            if let Some((files, name)) = problem.missing {
                let misses = |error: &&Place| {
                    files.contains(&error.file) && unknown(&error.message).as_ref() == Some(&name)
                };
                for error in self.errors.iter().filter(misses) {
                    let message = format!("{} {}", problem.message, error.message);
                    let mut reported = false;
                    for d in findings.iter_mut().filter(|d| reports(d, error)) {
                        d.message = format!("{} {}", problem.message, d.message);
                        reported = true;
                    }
                    if !reported {
                        let mut own = Diagnostic::new(ids::CHECK_FINDING, message);
                        own.range = error.range.clone();
                        findings.push(own);
                    }
                }
                continue;
            }
            let mut own = Diagnostic::new(ids::CHECK_FINDING, problem.message);
            let function = signatures[&problem.sources[0]].at;
            own.range = problem.range.or_else(|| position(cwd, entry, function));
            if problem.fixed && repaired.is_some() {
                own = own.fix(fix.clone());
            }
            found.push(own);
        }
        if let Some((clean, fixed)) = repaired {
            for d in findings.iter_mut() {
                let edits = |fix: &Fix| matches!(fix.action, exact_diag::Action::Edit { .. });
                // A preview also reports list errors that the checker groups with an unknown type.
                let list = clean
                    && d.message.contains("[type-each-list]")
                    && d.range
                        .as_ref()
                        .is_some_and(|r| self.files.iter().any(|f| f.shown == r.file));
                if !d.fixes.iter().any(edits)
                    && (list || fixed.iter().any(|error| reports(d, error)))
                {
                    d.fixes.insert(0, fix.clone());
                }
            }
        }
        // A type check is empty now if every error of it is explained here.
        let checks = findings.len();
        findings.retain(|d| !d.message.ends_with(TYPE_CHECK));
        if findings.len() < checks {
            // `exact test` refers from a later test to the errors of the first one.
            let again = |d: &Diagnostic| {
                let rest = d
                    .message
                    .split_once(TYPE_CHECK)
                    .map(|(_, rest)| rest.trim());
                rest.is_some_and(|rest| rest.starts_with("The rest is the same"))
            };
            findings.retain(|d| !again(d));
        }
        findings.splice(0..0, found);
        true
    }
}

/// Where `app.ts` exports a function.
fn position(cwd: &Path, entry: &Path, (line, column): (u32, u32)) -> Option<Range> {
    let app = entry.with_file_name("app.ts");
    let text = std::fs::read_to_string(&app).ok()?;
    let before = text.split_inclusive('\n').take(line as usize - 1);
    let at = before.map(str::len).sum::<usize>() + column as usize - 1;
    let shown = rel_display(cwd, &app.to_string_lossy());
    Some(Range::in_text(shown, &text, at, at))
}

/// The type or the record that the contract compiler does not know, if `message` says so.
fn unknown(message: &str) -> Option<String> {
    if let Some((_, rest)) = message.split_once("unknown type `") {
        return Some(rest.split_once('`')?.0.to_owned());
    }
    let (before, _) = message.split_once("` is not in the stdlib roster")?;
    Some(before.rsplit_once('`')?.1.to_owned())
}

/// What `sources` do with a value, as in "`a` and `b` answer".
fn have(sources: &[String], argument: bool) -> String {
    let verb = match (argument, sources.len()) {
        (true, 1) => "takes",
        (true, _) => "take",
        (false, 1) => "answers",
        (false, _) => "answer",
    };
    format!("{} {verb}", listed(sources))
}

fn listed(names: &[String]) -> String {
    let names: Vec<_> = names.iter().map(|name| format!("`{name}`")).collect();
    match names.split_last() {
        Some((last, before)) if !before.is_empty() => format!("{} and {last}", before.join(", ")),
        _ => names.concat(),
    }
}

/// A field in Contract. The default of an optional one stands for an answer that leaves it out.
fn row(field: &Field, ty: &str, optional: bool) -> String {
    let default = match (optional, ty.ends_with('?')) {
        (false, _) => "",
        (true, true) => " = none",
        (true, false) => "? = none",
    };
    format!("{}: {ty}{default}", field.name)
}

/// Whether an answer can leave the field out. JSON has no `undefined`.
fn left_out(field: &Field, at: &At) -> bool {
    !at.argument && (field.optional || field.undefined)
}

/// The list type of `item`. Contract has no `T?[]`: a `?` comes after the brackets.
fn list(item: String) -> String {
    match item.strip_suffix('?') {
        Some(item) => format!("option<{item}>[]"),
        None => item + "[]",
    }
}

fn primitive(name: &str) -> bool {
    matches!(name, "number" | "string" | "bool")
}

/// The type of an argument that is a record, as far as the call shows it.
fn argument(arg: &Expr, known: &[&[Param]]) -> Option<TypeExpr> {
    match arg {
        Expr::Call(name, args, span)
            if !args.is_empty() && args.iter().all(|arg| matches!(arg, Expr::NamedArg(..))) =>
        {
            Some(TypeExpr::Named(name.clone(), *span))
        }
        Expr::List(items, span) => {
            let item = argument(items.first()?, known)?;
            Some(TypeExpr::List(Box::new(item), *span))
        }
        Expr::Ident(name, _) => {
            let mut params = known.iter().flat_map(|params| params.iter());
            params.find(|param| param.name == *name)?.ty.clone()
        }
        _ => None,
    }
}

/// The type errors of `message` but those at `place` in `app.ts`, where it exports `source`.
fn without(message: &str, source: &str, place: (u32, u32)) -> String {
    let site = format!("app.ts({},{}) TS", place.0, place.1);
    let hint = format!("Check `{source}`. ");
    let mut dropped = false;
    let kept = message.lines().filter(|line| {
        // What explains an error is indented below it.
        dropped = line.contains(&site) || dropped && line.starts_with(' ');
        !dropped && !line.starts_with(&hint)
    });
    kept.collect::<Vec<_>>().join("\n")
}

/// Where a file's declarations begin: after its last `use`, or at its first line.
fn declarations(text: &str, file: &File) -> usize {
    let Some(last) = file.uses.iter().map(|used| used.span.line).max() else {
        return 0;
    };
    // The path is the only string token of a use, including a grouped one.
    let path = scan_raw(text)
        .into_iter()
        .find(|t| t.line >= last && t.kind == RawKind::Str);
    let Some(path) = path else {
        return text.len();
    };
    let start = path.end as usize;
    let mut rest = text[start..].split_inclusive('\n');
    let end = start + rest.next().map_or(0, str::len);
    end + rest
        .next()
        .filter(|line| line.trim().is_empty())
        .map_or(0, str::len)
}

/// A shape's fields as the file spells them.
struct Written {
    start: usize,
    end: usize,
    rows: Vec<String>,
    lines: bool,
}

impl Written {
    /// None for a declaration with a comment, which a rewrite would lose, or without braces.
    fn of(source: &Source, shape: &ShapeDecl) -> Option<Written> {
        let text = &source.text;
        let mut offsets = contract::edits::span_ranges(text);
        let start = offsets(shape.span)?.0;
        let tokens = scan_raw(&text[start..]);
        let brace = |brace| {
            move |token: &RawToken| {
                token.kind == RawKind::Punct && token.text(&text[start..]) == brace
            }
        };
        let open = tokens.iter().position(brace("{"))?;
        let close = open + tokens[open..].iter().position(brace("}"))?;
        if tokens[open..close]
            .iter()
            .any(|t| matches!(t.kind, RawKind::Comment | RawKind::Slashdash))
        {
            return None;
        }
        let end = start + tokens[close].start as usize;
        let start = start + tokens[open].end as usize;
        let body = &text[start..end];
        let starts: Option<Vec<_>> = shape
            .fields
            .iter()
            .map(|f| Some(offsets(f.span)?.0))
            .collect();
        let starts = starts?;
        if starts.iter().any(|at| !(start..end).contains(at)) {
            return None;
        }
        let ends = starts.iter().skip(1).chain([&end]);
        let rows = starts.iter().zip(ends).map(|(from, to)| {
            let row = text[*from..*to].trim_end();
            row.trim_end_matches([',', ';']).trim_end().to_owned()
        });
        Some(Written {
            start,
            end,
            rows: rows.collect(),
            lines: body.contains('\n'),
        })
    }

    fn replace(&self, rows: &[String]) -> Replacement {
        let text = if self.lines {
            format!("\n  {},\n", rows.join(",\n  "))
        } else {
            format!(" {} ", rows.join(", "))
        };
        Replacement {
            start: self.start,
            end: self.end,
            text,
        }
    }
}
