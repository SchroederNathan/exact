//! What the functions of `app.ts` take and answer, with every alias and generic resolved.
use crate::{check, snapshot, BuildError, Tools};
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    BindingPattern, Declaration, PropertyKey, Statement, TSLiteral, TSSignature, TSTupleElement,
    TSType,
};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType};
use std::collections::{BTreeMap, BTreeSet};
use std::{fs, path::Path, process::Command};

/// A TypeScript type as Contract sees it.
#[derive(Clone, Debug, PartialEq)]
pub enum Type {
    Number,
    String,
    Bool,
    /// A union of string literals.
    Enum(Vec<String>),
    /// `T | null`.
    Option(Box<Type>),
    List(Box<Type>),
    Record(Vec<Field>),
    /// `any` or `unknown`, which says nothing about the value.
    Any,
    /// A type without a counterpart in Contract, as TypeScript writes it.
    Other(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    /// Whether the field may be missing.
    pub optional: bool,
    /// Whether the field is always there but its value can be `undefined`.
    pub undefined: bool,
    pub ty: Type,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Signature {
    /// The line and column of its export, as a type error of the function names them.
    pub at: (u32, u32),
    pub params: Vec<Type>,
    /// The awaited answer, or one value of an async iterator.
    pub answer: Type,
}

/// The declaration of each result has its type written out, because the call infers it. A
/// branded string, such as an ID of a table, becomes `string`.
const HARNESS: &str = r#"
type Value<R> = R extends AsyncIterator<infer V> ? V : Awaited<R>;
type Flat<T, Input extends boolean = false> = 0 extends 1 & T ? T
  : T extends string ? ({} extends { [K in T]: 1 } ? string : T)
  : T extends number | boolean | bigint | null | undefined | ArrayBuffer | ((...args: any) => any) ? T
  : T extends readonly (infer U)[] ? Input extends true
    ? U[] extends T ? Flat<U, true>[] : T
    : T extends U[] ? Flat<U>[] : T
  : T extends object ? { [K in keyof T]: Flat<T[K], Input> } : T;
type Signature<F> = F extends (...args: infer A) => infer R
  ? { params: { [K in keyof A]: Flat<A[K], true> }; answer: Flat<Value<R>> } : never;
declare const signature: <F>(source: F) => Signature<F>;
"#;
const ENTRY: &str = "__exact_signatures.ts";
const OUT: &str = "__exact_signatures";

/// The signatures of `names` that the `app.ts` in `app` exports, or none if it does not run
/// `@exact/convex`. It reports no type error: a type that has one is [`Type::Any`].
pub fn convex_signatures(
    app: &Path,
    names: &BTreeSet<String>,
) -> Result<Option<BTreeMap<String, Signature>>, BuildError> {
    let mut roots = snapshot::PackageRoots::default();
    let snapshot = snapshot::stage(app, "app.ts", None, Some(&mut roots), None)?;
    if !snapshot.work.convex {
        return Ok(None);
    }
    let checker = Tools::resolve_checker()?;
    let bun = check::is_bun(&checker);
    let stage = snapshot.path().canonicalize()?;
    let source = fs::read_to_string(stage.join("app.ts"))?;
    let names: Vec<_> = names
        .iter()
        .filter(|name| check::export_offset(&source, name).is_some())
        .collect();
    if names.is_empty() {
        return Ok(Some(BTreeMap::new()));
    }
    let mut types = String::from("export {};\n");
    for (name, declarations) in [
        ("exact-http.d.ts", crate::ACTOR_HTTP_TYPES),
        ("exact-secrets.d.ts", include_str!("exact-secrets.d.ts")),
    ] {
        fs::write(stage.join(name), declarations)?;
        types.insert_str(0, &format!("/// <reference path=\"./{name}\" />\n"));
    }
    let settings = snapshot.work.env_reads.iter().cloned();
    crate::define::declare_settings(&mut types, &settings.map(|key| (key, None)).collect());
    fs::write(stage.join("app.contract.d.ts"), types)?;
    let mut harness = format!("import * as app from \"./app\";{HARNESS}");
    for (i, name) in names.iter().enumerate() {
        let key = serde_json::json!(name);
        harness.push_str(&format!("export const s{i} = signature(app[{key}]);\n"));
        if bun {
            // Bun writes no declarations. A tuple makes it print the index and type in
            // one diagnostic, even when a non-function export has signature `never`.
            harness.push_str(&format!("const s{i}_: never = [{i}, s{i}] as const;\n"));
        }
    }
    fs::write(stage.join(ENTRY), harness)?;
    let mut config = check::config(&snapshot.work, &["app.contract.d.ts", ENTRY]);
    config["compilerOptions"]["noErrorTruncation"] = true.into();
    if !bun {
        let options = config["compilerOptions"].as_object_mut().expect("options");
        options.remove("noEmit");
        options.extend(
            [
                ("declaration", serde_json::json!(true)),
                ("emitDeclarationOnly", true.into()),
                ("rootDir", ".".into()),
                ("outDir", OUT.into()),
            ]
            .map(|(key, value)| (key.to_owned(), value)),
        );
    }
    fs::write(stage.join("__exact_tsconfig.json"), config.to_string())?;
    let mut command = Command::new(&checker);
    if bun {
        command.args(["check", "--no-script", "--all", "--no-pretty"]);
    }
    command.args(["-p", "__exact_tsconfig.json"]);
    let ran = command.current_dir(&stage).output();
    let ran = ran.map_err(|error| crate::cannot_start(&checker, error))?;
    let text = if bun {
        printed(&String::from_utf8_lossy(&ran.stdout), names.len()).ok_or_else(|| {
            let why = String::from_utf8_lossy(&ran.stderr);
            let reason = format!(
                "Could not read Convex signatures from `bun check` (requires Bun 1.4.5 or later). {}",
                why.trim()
            );
            check::checker_refusal("toolchain.execute", reason.trim_end())
        })?
    } else {
        let out = stage.join(OUT).join(ENTRY).with_extension("d.ts");
        fs::read_to_string(out)?
    };
    let mut read = declared(&text);
    Ok(Some(
        names
            .into_iter()
            .enumerate()
            .filter_map(|(i, name)| {
                let (params, answer) = read.remove(&format!("s{i}"))?;
                let at = check::export_position(&source, Some(name));
                let signature = Signature { at, params, answer };
                Some((name.clone(), signature))
            })
            .collect(),
    ))
}

/// Require one result for every export. A missing or changed diagnostic cannot silently
/// leave a shape unchecked.
fn printed(errors: &str, count: usize) -> Option<String> {
    let mut types = vec![None; count];
    for line in errors.lines() {
        let Some((place, text)) = line.split_once(": error TS2322: Type '[") else {
            continue;
        };
        if place.split_once('(').map(|(file, _)| file) != Some(ENTRY) {
            continue;
        }
        let text = text.strip_suffix("]' is not assignable to type 'never'.")?;
        let (index, ty) = text.split_once(", ")?;
        *types.get_mut(index.parse::<usize>().ok()?)? = Some(ty);
    }
    let mut declarations = String::new();
    for (i, ty) in types.into_iter().enumerate() {
        declarations.push_str(&format!("export declare const s{i}: {};\n", ty?));
    }
    Some(declarations)
}

/// The parameters and the answer of each `declare const` in `text`.
fn declared(text: &str) -> BTreeMap<String, (Vec<Type>, Type)> {
    let arena = Allocator::default();
    let parsed = Parser::new(&arena, text, SourceType::d_ts()).parse();
    let mut found = BTreeMap::new();
    for statement in &parsed.program.body {
        let Statement::ExportDeclaration(export) = statement else {
            continue;
        };
        let Declaration::VariableDeclaration(variables) = &export.declaration else {
            continue;
        };
        for variable in &variables.declarations {
            let (BindingPattern::BindingIdentifier(name), Some(written)) =
                (&variable.id, &variable.type_annotation)
            else {
                continue;
            };
            let TSType::TSTypeLiteral(signature) = &written.type_annotation else {
                continue;
            };
            let (mut params, mut answer) = (Vec::new(), Type::Any);
            for member in &signature.members {
                let TSSignature::TSPropertySignature(member) = member else {
                    continue;
                };
                let Some(ty) = &member.type_annotation else {
                    continue;
                };
                match (&member.key, &ty.type_annotation) {
                    (PropertyKey::StaticIdentifier(key), TSType::TSTupleType(list))
                        if key.name == "params" =>
                    {
                        params = list
                            .element_types
                            .iter()
                            .map(|e| element(e, text))
                            .collect();
                    }
                    (PropertyKey::StaticIdentifier(key), ty) if key.name == "answer" => {
                        answer = read(ty, text);
                    }
                    _ => {}
                }
            }
            found.insert(name.name.to_string(), (params, answer));
        }
    }
    found
}

fn element(element: &TSTupleElement<'_>, text: &str) -> Type {
    match element {
        TSTupleElement::TSNamedTupleMember(named) => self::element(&named.element_type, text),
        TSTupleElement::TSOptionalType(optional) => defined(&optional.type_annotation, text).0,
        TSTupleElement::TSRestType(rest) => Type::Other(rest.span.source_text(text).into()),
        other => defined(other.to_ts_type(), text).0,
    }
}

fn read(ty: &TSType<'_>, text: &str) -> Type {
    match defined(ty, text) {
        (ty, false) => ty,
        (_, true) => Type::Other(ty.span().source_text(text).into()),
    }
}

/// The type without `undefined`, and whether that was a part of it.
fn defined(ty: &TSType<'_>, text: &str) -> (Type, bool) {
    let mut undefined = false;
    let other = || Type::Other(ty.span().source_text(text).into());
    let found = match ty {
        TSType::TSStringKeyword(_) => Type::String,
        TSType::TSNumberKeyword(_) => Type::Number,
        TSType::TSBooleanKeyword(_) => Type::Bool,
        TSType::TSAnyKeyword(_) | TSType::TSUnknownKeyword(_) => Type::Any,
        TSType::TSParenthesizedType(inner) => read(&inner.type_annotation, text),
        TSType::TSArrayType(list) => Type::List(Box::new(read(&list.element_type, text))),
        TSType::TSLiteralType(literal) => match &literal.literal {
            TSLiteral::StringLiteral(word) => Type::Enum(vec![word.value.display().to_string()]),
            TSLiteral::BooleanLiteral(_) => Type::Bool,
            TSLiteral::NumericLiteral(_) | TSLiteral::UnaryExpression(_) => Type::Number,
            _ => other(),
        },
        TSType::TSTypeLiteral(record) => record
            .members
            .iter()
            .map(|member| {
                let TSSignature::TSPropertySignature(field) = member else {
                    return None;
                };
                let (ty, undefined) =
                    defined(&field.type_annotation.as_ref()?.type_annotation, text);
                Some(Field {
                    name: field.key.static_name()?.as_str()?.to_owned(),
                    optional: field.optional,
                    undefined: undefined && !field.optional,
                    ty,
                })
            })
            .collect::<Option<_>>()
            .map_or_else(other, Type::Record),
        TSType::TSUnionType(union) => {
            let null = |ty: &&TSType<'_>| matches!(ty, TSType::TSNullKeyword(_));
            let absent = |ty: &&TSType<'_>| matches!(ty, TSType::TSUndefinedKeyword(_));
            undefined = union.types.iter().any(|ty| absent(&ty));
            let parts = union.types.iter().filter(|ty| !null(ty) && !absent(ty));
            let joined = parts.map(|ty| read(ty, text)).reduce(|a, b| match (a, b) {
                (Type::Enum(mut words), Type::Enum(more)) => {
                    words.extend(more);
                    Type::Enum(words)
                }
                (Type::String, Type::Enum(_) | Type::String) | (Type::Enum(_), Type::String) => {
                    Type::String
                }
                (a, b) if a == b && matches!(a, Type::Bool | Type::Number) => a,
                _ => other(),
            });
            match joined {
                None => other(),
                Some(Type::Other(_)) => other(),
                Some(ty) if union.types.iter().any(|ty| null(&ty)) => Type::Option(Box::new(ty)),
                Some(ty) => ty,
            }
        }
        _ => other(),
    };
    (found, undefined)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bun_must_report_every_signature() {
        let one = "__exact_signatures.ts(1,7): error TS2322: Type '[0, never]' is not assignable to type 'never'.";
        assert_eq!(
            printed(one, 1).unwrap(),
            "export declare const s0: never;\n"
        );
        for output in ["", "check failed", one] {
            assert!(printed(output, 2).is_none());
        }
    }

    #[test]
    fn a_declaration_reads_as_contract_types() {
        let text = r#"export declare const s0: {
    params: [channel: string, limit?: number | undefined];
    answer: {
        "_id": string; kind: "b" | "a"; note?: string | null | undefined; tags: string[];
        by: { at: 1 | 2 } | null; seen: boolean; extra: any;
        map: { [x: string]: number }; later: string | undefined;
        both: (number | undefined)[]; either: { a: 1 } | { b: 2 }; bytes: ArrayBuffer;
    }[];
};
export declare const s1: { params: []; answer: null };"#;
        let mut read = declared(text);
        let (params, answer) = read.remove("s0").unwrap();
        assert_eq!(params, [Type::String, Type::Number]);
        let field = |name: &str, optional, ty| Field {
            name: name.into(),
            optional,
            undefined: name == "later",
            ty,
        };
        let other = |text: &str| Type::Other(text.into());
        let by = Type::Record(vec![field("at", false, Type::Number)]);
        assert_eq!(
            answer,
            Type::List(Box::new(Type::Record(vec![
                field("_id", false, Type::String),
                field("kind", false, Type::Enum(vec!["b".into(), "a".into()])),
                field("note", true, Type::Option(Box::new(Type::String))),
                field("tags", false, Type::List(Box::new(Type::String))),
                field("by", false, Type::Option(Box::new(by))),
                field("seen", false, Type::Bool),
                field("extra", false, Type::Any),
                field("map", false, other("{ [x: string]: number }")),
                field("later", false, Type::String),
                field(
                    "both",
                    false,
                    Type::List(Box::new(other("number | undefined")))
                ),
                field("either", false, other("{ a: 1 } | { b: 2 }")),
                field("bytes", false, other("ArrayBuffer")),
            ])))
        );
        assert_eq!(read["s1"], (vec![], other("null")));
    }
}
