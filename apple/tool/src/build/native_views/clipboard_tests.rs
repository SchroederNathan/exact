use super::*;

#[test]
fn only_an_app_that_reads_links_the_clipboard_reader() {
    let fixture = root().join("modules/packages/clipboard/tests/paste");
    let source = fs::read_to_string(fixture.join("app.contract")).unwrap();
    assert_eq!(source.matches("send pasted = readText()").count(), 2);
    let writes = source.replace("send pasted = readText()", "writeText(text=\"copied\")");
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    let compile = |source: &str, target: Target| {
        fs::write(&entry, source).unwrap();
        let compiled = contract::compile_path_ported_for_target(&entry, target.as_str()).unwrap();
        let contract::PortCompiled::Ordinary(plan, _) = compiled else {
            panic!("expected an ordinary app")
        };
        assert!(exact_core_plan::clipboard_writer_required(&plan));
        plan
    };
    for target in [Target::Ios, Target::Macos] {
        let manifest = app.path().join("app.json");
        fs::copy(fixture.join("app.json"), &manifest).unwrap();
        let (writer, plan) = (compile(&writes, target), compile(&source, target));
        assert!(!resolve(&writer, app.path(), target).unwrap().selected());
        let packages = resolve(&plan, app.path(), target).unwrap();
        let [reader] = &packages.providers[..] else {
            panic!("expected one provider")
        };
        assert!(reader.sources.len() == 1 && reader.sources[0].ends_with("swift/ReadText.swift"));
        // The generated interface leaves the writes to the host.
        assert!(reader.bindings.contains("readText") && !reader.bindings.contains("writeText"));

        let granted = fs::read_to_string(&manifest).unwrap();
        fs::write(&manifest, granted.replace(r#""clipboard.read", "#, "")).unwrap();
        assert!(resolve(&writer, app.path(), target).is_ok());
        let refusal = resolve(&plan, app.path(), target).err().unwrap();
        assert!(refusal.contains("clipboard.read"), "{refusal}");
    }
    // An app with collections has no Swift that answers a call.
    fs::copy(fixture.join("app.json"), app.path().join("app.json")).unwrap();
    let (writer, plan) = (compile(&writes, Target::Ios), compile(&source, Target::Ios));
    let refuses_the_read = |plan| {
        let refusals = crate::admit_ios_plan(plan, app.path(), true).unwrap_err();
        refusals.iter().any(|r| r.message.contains("readText"))
    };
    assert!(refuses_the_read(&plan) && !refuses_the_read(&writer));
}
