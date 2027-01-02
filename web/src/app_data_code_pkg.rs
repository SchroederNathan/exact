//! Device packages for compiled app code on the web: the generated service, and the `bytes` fields
//! that its arguments declare (LLP 1279).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use super::{decode_value_with_bytes, encode_value};
use crate::resource::quote;
use exact_plan::Plan;

/// The page's side of the calls that a compiled module makes: `refresh`, and its packages.
pub(in crate::app_data) fn host_object(plan: &crate::plan::Plan) -> String {
    let pkg_hooks = if plan.facts.modules.enabled() {
        let pkg_call = crate::test_hooks::operation_call(
            plan,
            "e",
            "a[0]",
            "h.call(e,op,a,s)".into(),
            "{imported:true}",
        );
        let pkg_sub = if plan.facts.test_hooks {
            "let real=false;return $testOperation(e,op,a[0],()=>{real=true;return h.call(e,op,a,s,undefined,fn)},{imported:true}).then(v=>{if(!real&&v!==undefined)fn(v);return v;})"
        } else {
            "return h.call(e,op,a,s,undefined,fn)"
        };
        format!(
            ",packageCall:(e,op,a,s)=>$modReady.then(h=>{pkg_call}),packageSubscribe:(e,op,a,s,fn)=>$modReady.then(h=>{{{pkg_sub}}})"
        )
    } else {
        String::new()
    };
    // A pushed screen and a `for` keep their rows in a family, which the resource's index names.
    // No name means every resource, as in the library's work record.
    let rows = (0u32..)
        .zip(plan.resources.iter())
        .filter(|(_, row)| crate::app_data::esm::resource(plan, row))
        .map(|(i, row)| format!("[{i},{}]", quote(plan.str(row.source))))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "const $appAborts=new Map(),$wasmHost={{refresh(names){{if(hidden)return;turn(()=>{{for(const [i,name]of[{rows}])if(!names.length||names.includes(name))forced.add(i);}});}}{pkg_hooks}}};"
    )
}

pub(super) enum BytesShape {
    Bytes,
    Option(Box<BytesShape>),
    List(Box<BytesShape>),
    Record(BTreeMap<String, BytesShape>),
    Other,
}

fn from_schema_ty(
    schema: &exact_module_schema::ModuleSchema,
    ty: &exact_module_schema::TypeRef,
    depth: usize,
) -> BytesShape {
    use exact_module_schema::TypeRef;
    if depth > 16 {
        return BytesShape::Other;
    }
    match ty {
        TypeRef::Bytes { .. } => BytesShape::Bytes,
        TypeRef::Option { inner } => {
            BytesShape::Option(Box::new(from_schema_ty(schema, inner, depth + 1)))
        }
        TypeRef::List { item, .. } => {
            BytesShape::List(Box::new(from_schema_ty(schema, item, depth + 1)))
        }
        TypeRef::Named { name } => schema
            .shapes
            .iter()
            .find(|s| s.name == *name)
            .map(|s| {
                BytesShape::Record(
                    s.fields
                        .iter()
                        .map(|f| {
                            let inner = from_schema_ty(schema, &f.ty, depth + 1);
                            let shape = if f.optional && !matches!(inner, BytesShape::Option(_)) {
                                BytesShape::Option(Box::new(inner))
                            } else {
                                inner
                            };
                            (f.name.clone(), shape)
                        })
                        .collect(),
                )
            })
            .unwrap_or(BytesShape::Other),
        _ => BytesShape::Other,
    }
}

fn from_json_wire(
    shapes: Option<&serde_json::Map<String, serde_json::Value>>,
    wire: &serde_json::Value,
    depth: usize,
) -> BytesShape {
    if depth > 16 {
        return BytesShape::Other;
    }
    match wire.get("kind").and_then(|v| v.as_str()) {
        Some("bytes") => BytesShape::Bytes,
        Some("option") => wire
            .get("inner")
            .map(|w| BytesShape::Option(Box::new(from_json_wire(shapes, w, depth + 1))))
            .unwrap_or(BytesShape::Other),
        Some("list") => wire
            .get("item")
            .map(|w| BytesShape::List(Box::new(from_json_wire(shapes, w, depth + 1))))
            .unwrap_or(BytesShape::Other),
        Some("named") => wire
            .get("name")
            .and_then(|v| v.as_str())
            .and_then(|name| shapes?.get(name)?.as_object())
            .map(|fields| from_json_fields(shapes, fields, depth + 1))
            .unwrap_or(BytesShape::Other),
        _ => BytesShape::Other,
    }
}

fn from_json_fields(
    shapes: Option<&serde_json::Map<String, serde_json::Value>>,
    fields: &serde_json::Map<String, serde_json::Value>,
    depth: usize,
) -> BytesShape {
    let mut map = BTreeMap::new();
    for (name, spec) in fields {
        let Some(wire) = spec.get("wire") else {
            continue;
        };
        let inner = from_json_wire(shapes, wire, depth);
        let opt = spec
            .get("optional")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let shape = if opt && !matches!(inner, BytesShape::Option(_)) {
            BytesShape::Option(Box::new(inner))
        } else {
            inner
        };
        map.insert(name.clone(), shape);
    }
    BytesShape::Record(map)
}

pub(super) fn pkg_args_bytes_shape(
    app: Option<&Path>,
    pkg: &str,
    decl: &str,
) -> Option<BytesShape> {
    if let Some(text) = exact_library_build::codegen_packages::declaration_json(pkg) {
        let json: serde_json::Value = serde_json::from_str(text).ok()?;
        let shapes = json.get("shapes").and_then(|v| v.as_object());
        let opts = json
            .get("operations")
            .and_then(|v| v.as_array())
            .and_then(|ops| {
                ops.iter()
                    .find(|o| o.get("name").and_then(|n| n.as_str()) == Some(decl))
            })
            .and_then(|o| o.get("options"))
            .or_else(|| json.get("streams")?.get(decl)?.get("options"))
            .and_then(|v| v.as_object())?;
        return Some(from_json_fields(shapes, opts, 0));
    }
    let schema = exact_module_schema::local::interface(app?, pkg).ok()?;
    let args = schema
        .operations
        .iter()
        .find(|o| o.name == decl)
        .map(|o| &o.args)
        .or_else(|| {
            schema
                .streams
                .iter()
                .find(|s| s.name == decl)
                .map(|s| &s.args)
        })?;
    let mut map = BTreeMap::new();
    for f in args {
        let inner = from_schema_ty(&schema, &f.ty, 0);
        let shape = if f.optional && !matches!(inner, BytesShape::Option(_)) {
            BytesShape::Option(Box::new(inner))
        } else {
            inner
        };
        map.insert(f.name.clone(), shape);
    }
    Some(BytesShape::Record(map))
}

/// Whether `pkg.decl` requires browser transient user activation on the web.
pub(super) fn pkg_op_requires_activation(app: Option<&Path>, pkg: &str, decl: &str) -> bool {
    if let Some(text) = exact_library_build::codegen_packages::declaration_json(pkg) {
        let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else {
            return false;
        };
        return json
            .get("operations")
            .and_then(|v| v.as_array())
            .and_then(|ops| {
                ops.iter()
                    .find(|o| o.get("name").and_then(|n| n.as_str()) == Some(decl))
            })
            .and_then(|o| o.get("activation"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
    }
    let Some(app) = app else {
        return false;
    };
    let Ok(schema) = exact_module_schema::local::interface(app, pkg) else {
        return false;
    };
    schema
        .operations
        .iter()
        .find(|o| o.name == decl)
        .is_some_and(|o| o.requires_user_activation)
}

pub(super) fn emit_pkg_service(
    app: Option<&Path>,
    plan: &Plan,
    pkg_rows: &[(&str, &str, &str, bool, &exact_plan::SourcesRow)],
    js: &mut String,
) -> Result<(), String> {
    if pkg_rows.is_empty() {
        js.push_str("const $pkgSvc=()=>({});\n");
        return Ok(());
    }
    js.push_str("const $PKGS={");
    for (idx, &(pkg, decl, ext, live, src)) in pkg_rows.iter().enumerate() {
        if idx > 0 {
            js.push(',');
        }
        let key = format!("{pkg}\0{decl}");
        let shape = pkg_args_bytes_shape(app, pkg, decl);
        let args_fn = if src.params.len == 0 {
            "()=>[]".to_owned()
        } else {
            let mut decs = Vec::with_capacity(src.params.len as usize);
            for pid in src.params.iter() {
                let ty = plan.source_params[pid.0 as usize].ty;
                decs.push(decode_value_with_bytes(plan, ty, shape.as_ref(), 0)?);
            }
            format!(
                "$r=>{{$r.t(6);const $n=$r.k();if($n!=={})throw $bad('package args');const $a=[{}];$r.end();return $a;}}",
                decs.len(),
                decs.join(",")
            )
        };
        let enc_ret = encode_value(plan, src.ty, "$v", 0)?;
        let needs_activation = !live && pkg_op_requires_activation(app, pkg, decl);
        write!(
            js,
            "{}:{{e:{},o:{},s:{},u:{},a:{args_fn},r:($w,$v)=>{{{enc_ret};}}}}",
            quote(&key),
            quote(ext),
            quote(decl),
            u8::from(live),
            u8::from(needs_activation),
        )
        .unwrap();
    }
    js.push_str("};\n");
    js.push_str(PKG_SVC_JS);
    Ok(())
}

const PKG_SVC_JS: &str = "\
function $pkgSvc(replies,pkgAborts,pkgSubs){\n\
return {\n\
packageCall(token,item){\n\
const entry=$PKGS[item.pkg+'\\0'+item.operation];\n\
if(!entry||typeof $h?.packageCall!=='function'){replies.givePackage(token,{ok:false,code:'E_UNAVAILABLE',message:'package '+item.pkg+'.'+item.operation+' is unavailable on this host'});return;}\n\
if(entry.u&&!(globalThis.navigator?.userActivation?.isActive&&!globalThis.document?.hidden)){replies.givePackage(token,{ok:false,code:'USER_ACTIVATION_REQUIRED',message:item.pkg+'.'+item.operation+' requires a press on the web'});return;}\n\
let args;try{args=entry.a(new $Rd(item.argsBytes,item.views));}catch(e){replies.givePackage(token,{ok:false,code:'E_INVALID',message:String(e?.message??e)});return;}\n\
const k=token.opening+':'+token.request,ac=new AbortController();pkgAborts.set(k,ac);\n\
$h.packageCall(entry.e,entry.o,args,ac.signal).then(val=>{\n\
if(!pkgAborts.delete(k))return;\n\
try{const w=new $Wr();entry.r(w,val);replies.givePackage(token,{ok:true,value:w.out(),views:[]});}\n\
catch(e){replies.givePackage(token,{ok:false,code:'E_PROTOCOL',message:String(e?.message??e)});}\n\
},e=>{\n\
if(!pkgAborts.delete(k))return;\n\
replies.givePackage(token,{ok:false,code:typeof e?.code==='string'?e.code:'E_UNAVAILABLE',message:String(e?.message??e)});\n\
});\n\
},\n\
packageSubscribe(opening,subId,item){\n\
const entry=$PKGS[item.pkg+'\\0'+item.event];\n\
if(!entry||typeof $h?.packageSubscribe!=='function'){replies.pushPackageEvent(opening,{subId,kind:3,code:'E_UNAVAILABLE',message:'package event '+item.pkg+'.'+item.event+' is unavailable on this host'});return;}\n\
let args;try{args=entry.a(new $Rd(item.argsBytes,item.views));}catch(e){replies.pushPackageEvent(opening,{subId,kind:3,code:'E_INVALID',message:String(e?.message??e)});return;}\n\
const k=opening+':'+subId,ac=new AbortController();pkgSubs.set(k,ac);\n\
$h.packageSubscribe(entry.e,entry.o,args,ac.signal,val=>{\n\
if(!pkgSubs.has(k))return;\n\
try{const w=new $Wr();entry.r(w,val);replies.pushPackageEvent(opening,{subId,kind:1,payload:w.out(),views:[]});}catch{}\n\
}).then(()=>{\n\
if(pkgSubs.delete(k))replies.pushPackageEvent(opening,{subId,kind:2});\n\
},e=>{\n\
if(pkgSubs.delete(k))replies.pushPackageEvent(opening,{subId,kind:3,code:typeof e?.code==='string'?e.code:'E_UNAVAILABLE',message:String(e?.message??e)});\n\
});\n\
},\n\
packageUnsubscribe(opening,subId){\n\
const k=opening+':'+subId,ac=pkgSubs.get(k);if(ac){pkgSubs.delete(k);ac.abort();}\n\
},\n\
};\n\
}\n";

#[cfg(test)]
mod tests {
    use super::super::{READER_JS, WRITER_JS};
    use super::PKG_SVC_JS;

    #[test]
    fn web_pkg_service_gates_activation_ops_on_browser_user_activation() {
        let script = format!(
            r#"
const $d = new TextDecoder('utf-8', {{ fatal: true, ignoreBOM: true }});
const $e = new TextEncoder();
const $K = ['a number','a bool','a string','unit','null','an option','an array','an object'];
{writer}
{reader}
const $PKGS = {{
  '@test/clipboard\0readText': {{ e: 'clipboard', o: 'readText', s: 0, u: 1, a: () => [], r: ($w, $v) => $w.s($v) }},
}};
let called = 0;
const $h = {{
  async packageCall(e, o, a, sig) {{ called++; return 'copied'; }}
}};
{pkg_svc}
let isActive = false;
Object.defineProperty(globalThis, 'navigator', {{ configurable: true, value: {{ userActivation: {{ get isActive() {{ return isActive; }} }} }} }});
Object.defineProperty(globalThis, 'document', {{ configurable: true, value: {{ hidden: false }} }});
const results = [];
const replies = {{ givePackage(_t, r) {{ results.push(r); }} }};
const svc = $pkgSvc(replies, new Map(), new Map());
// 1. Without a press, MUST refuse with USER_ACTIVATION_REQUIRED and NOT call provider.
svc.packageCall({{ opening: 1, request: 1 }}, {{ pkg: '@test/clipboard', operation: 'readText', argsBytes: new Uint8Array([6,0,0,0,0]), views: [] }});
await new Promise(r => setTimeout(r, 10));
// 2. Inside a press-started action, MUST call provider and succeed.
isActive = true;
svc.packageCall({{ opening: 1, request: 2 }}, {{ pkg: '@test/clipboard', operation: 'readText', argsBytes: new Uint8Array([6,0,0,0,0]), views: [] }});
await new Promise(r => setTimeout(r, 10));
console.log(JSON.stringify({{ called, first: results[0], secondOk: results[1]?.ok }}));
"#,
            writer = WRITER_JS,
            reader = READER_JS,
            pkg_svc = PKG_SVC_JS,
        );
        let got = crate::tests::run_js(&script);
        let out: serde_json::Value = serde_json::from_slice(&got).unwrap();
        assert_eq!(
            out["first"]["ok"], false,
            "activation op outside press must fail on Web (got {out})"
        );
        assert_eq!(
            out["first"]["code"], "USER_ACTIVATION_REQUIRED",
            "activation op outside press must fail with USER_ACTIVATION_REQUIRED (got {out})"
        );
        assert_eq!(out["called"], 1, "provider must only run when activated");
        assert_eq!(out["secondOk"], true);
    }
}
