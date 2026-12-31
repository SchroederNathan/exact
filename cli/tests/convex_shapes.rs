//! `exact check` and `exact fix` write the shapes of a Convex app from the types of its backend.
//! The `convex` package here has only the types that `@exact/convex` and the app use.

use exact_op::{Envelope, Verdict};
use std::fs;
use tempfile::TempDir;

const PACKAGE: &str = r#"{"name":"convex","version":"1.0.0","exports":{"./browser":"./index.js","./server":"./index.js","./values":"./index.js"}}"#;
const TYPES: &str = r#"export type FunctionReference<K, V = "public", A = any, R = any> = { _type: K; _visibility: V; _args: A; _returnType: R }
export type FunctionArgs<F extends FunctionReference<any>> = F["_args"]
export type FunctionReturnType<F extends FunctionReference<any>> = F["_returnType"]
export type PaginationOptions = { numItems: number; cursor: string | null }
export type PaginationResult<T> = {
  page: T[]; isDone: boolean; continueCursor: string
  splitCursor?: string | null; pageStatus?: "SplitRecommended" | "SplitRequired" | null
}
export type GenericId<T extends string> = string & { __tableName: T }
export type Value = any
export declare function convexToJson(value: Value): any
export type ConvexClientOptions = { unsavedChangesWarning?: boolean; webSocketConstructor?: any; initialAuthTokenReuse?: any }
export declare class ConvexClient {
  constructor(url: string, options?: ConvexClientOptions)
  closed: boolean
  onUpdate(query: any, args: any, show: (answer: any) => void, fail?: (error: Error) => void): () => void
  query(query: any, args: any): Promise<any>
  mutation(mutation: any, args: any): Promise<any>
  action(action: any, args: any): Promise<any>
  setAuth(fetch: (options: { forceRefreshToken: boolean }) => any, change?: (signedIn: boolean) => void): void
  close(): Promise<void>
  [name: string]: any
}
export declare const anyApi: any"#;
const GUIDE: &str = include_str!("../../docs/site/pages/typescript.md");

/// The block `name` of the guide's section `heading`.
fn guide(heading: &str, name: &str) -> &'static str {
    let (_, section) = GUIDE.split_once(&format!("# {heading}\n")).unwrap();
    let (_, block) = section.split_once(&format!(" {name}\n")).unwrap();
    block.split_once("```").unwrap().0
}

/// An app of the guide with `api`, the types of its backend.
fn app(ts: &str, contract: &str, sources: &str, api: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("node_modules/convex")).unwrap();
    fs::create_dir_all(root.join("convex/_generated")).unwrap();
    let package = |name: &str, text| fs::write(root.join("node_modules/convex").join(name), text);
    package("package.json", PACKAGE).unwrap();
    package("index.d.ts", TYPES).unwrap();
    package(
        "index.js",
        "export class ConvexClient {}\nexport const anyApi = {}\nexport const convexToJson = value => value",
    )
    .unwrap();
    let json = format!(
        r#"{{"app":{{"id":"com.example.tasks","name":"Tasks"}},"modules":["app-sources"],"env":["CONVEX_URL"],"dataActor":{{"scope":"session-reset","sources":[{sources}]}}}}"#
    );
    fs::write(root.join("app.json"), json).unwrap();
    fs::write(root.join("app.ts"), ts).unwrap();
    fs::write(root.join("app.contract"), contract).unwrap();
    backend(&dir, api);
    dir
}

fn backend(app: &TempDir, api: &str) {
    let text = format!(
        "import {{ anyApi, type FunctionReference as F }} from \"convex/server\"\n\
         type Id<T extends string> = string & {{ __tableName: T }}\n\
         export const api = anyApi as {{ {api} }}\n"
    );
    fs::write(app.path().join("convex/_generated/api.ts"), text).unwrap();
}

fn check(app: &TempDir) -> Envelope {
    exact_cli::run(&["check".into(), "web".into()], app.path())
}

/// Apply what the check found. Returns the app's Contract.
fn fix(app: &TempDir, found: &Envelope) -> String {
    let (fixed, written) = apply(app, found);
    assert_eq!(fixed.verdict, Verdict::Pass, "{}", fixed.text);
    written
}

/// The same for a check with findings that have no edit, which `exact fix` reports again.
fn apply(app: &TempDir, found: &Envelope) -> (Envelope, String) {
    let records = serde_json::to_string(&found.findings).unwrap();
    fs::write(app.path().join("check.json"), records).unwrap();
    let fixed = exact_cli::run(&["fix".into(), "check.json".into()], app.path());
    let written = fs::read_to_string(app.path().join("app.contract")).unwrap();
    (fixed, written)
}

fn said(envelope: &Envelope) -> String {
    let messages = envelope.findings.iter().map(|d| d.message.as_str());
    messages.collect::<Vec<_>>().join("\n")
}

/// `contract` from its component on, as a person starts it.
fn component(contract: &str) -> String {
    format!(
        "component App:{}",
        contract.split_once("component App:").unwrap().1
    )
}

const TASKS: &str = r#"tasks: {
  list: F<"query", "public", {}, { _creationTime: number; _id: Id<"tasks">; done: boolean; due?: number; kind: "home" | "work"; text: string }[]>
  add: F<"mutation", "public", { task: { kind: "home" | "work"; text: string; due?: number } }, null>
}"#;

fn tasks(contract: &str) -> TempDir {
    let ts = guide("Let Exact write the shapes", "app.ts");
    app(ts, contract, r#""tasks","add""#, TASKS)
}

#[test]
fn the_guides_shapes_are_the_ones_that_exact_writes() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let first = guide("Use Convex", "app.contract");
    let messages = r#"messages: {
  list: F<"query", "public", { channel: string }, string[]>
  send: F<"mutation", "public", { channel: string }, null>
}"#;
    let second = guide("Let Exact write the shapes", "app.contract");
    for (app, want) in [
        (
            app(
                guide("Use Convex", "app.ts"),
                &component(first),
                r#""messages","send","connection""#,
                messages,
            ),
            first,
        ),
        (tasks(&component(second)), second),
    ] {
        let found = check(&app);
        assert!(said(&found).contains("Declare `"), "{}", said(&found));
        assert_eq!(fix(&app, &found), want);
        let after = check(&app);
        assert_eq!(after.verdict, Verdict::Pass, "{}", said(&after));
    }
}

#[test]
fn bun_infers_the_guides_shapes_without_tsc() {
    use std::process::Command;

    if Command::new("bun").arg("--version").output().is_err() {
        eprintln!("SKIP Convex with Bun: no Bun on PATH");
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let app = tasks(&component(guide));
    let output = Command::new(env!("CARGO_BIN_EXE_exact"))
        .args(["check", "web", "--json"])
        .env("EXACT_TS_CHECKER", "bun")
        .env("EXACT_TS_BUNDLER", "bun")
        .env("EXACT_TS_TOOLS_DIR", app.path().join("empty"))
        .current_dir(app.path())
        .output()
        .unwrap();
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let findings = report["findings"].to_string();
    for shape in ["Task", "NewTask"] {
        assert!(
            findings.contains(&format!("Declare `{shape}`")),
            "{findings}"
        );
    }
}

#[test]
fn a_backend_change_names_the_field_and_the_fix_follows_it() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let app = tasks(guide);
    let renamed = TASKS.replacen("text: string", "title: string", 1);
    backend(
        &app,
        &renamed.replacen(
            "done: boolean",
            "done: boolean; owner: { _id: Id<\"users\"> } | null",
            1,
        ),
    );
    let found = check(&app);
    assert_eq!(
        said(&found),
        "`Task` is old. In what `tasks` answers, `text` is now `title: string`, `owner` is new, as `owner: TaskOwner?`."
    );
    let range = found.findings[0].range.as_ref().unwrap();
    assert_eq!(&guide[range.start..range.end], "text");
    let written = fix(&app, &found);
    assert!(
        written.contains("\n  title: string,\n  owner: TaskOwner?,\n}"),
        "{written}"
    );
    assert!(
        written.starts_with("type TaskOwner = { _id: string }\n\n"),
        "{written}"
    );
    // What is left is the app's own use of the old name.
    assert!(said(&check(&app)).contains("`Task` has no field `text`"));
}

#[test]
fn a_field_without_a_contract_type_is_refused_by_name() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let app = tasks(&component(guide(
        "Let Exact write the shapes",
        "app.contract",
    )));
    backend(
        &app,
        &TASKS.replacen("done: boolean", "scores: Record<string, number>", 1),
    );
    let found = said(&check(&app));
    assert!(
        found.contains(
            "A Contract shape cannot hold `tasks.scores`, which is `{ [x: string]: number; }`."
        ),
        "{found}"
    );
}

#[test]
fn a_declaration_with_a_comment_is_left_as_it_is() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let app = tasks(&guide.replacen("  done: bool,", "  done: bool, // today", 1));
    backend(
        &app,
        &TASKS.replacen("done: boolean", "owner: { name: string }", 1),
    );
    let found = check(&app);
    assert_eq!(
        said(&found),
        "`Task` is old. In what `tasks` answers, `done` is gone, `owner` is new, as `owner: TaskOwner`."
    );
    assert!(found.findings[0].fixes.is_empty());
}

#[test]
fn an_app_without_the_package_is_checked_as_before() {
    let app = tasks(&component(guide(
        "Let Exact write the shapes",
        "app.contract",
    )));
    let ts = "export const tasks = () => [{ _id: \"a\", text: \"b\" }]\nexport const add = (task: { text: string }) => task.text\n";
    fs::write(app.path().join("app.ts"), ts).unwrap();
    let found = check(&app);
    assert!(found.findings[0]
        .message
        .starts_with("[type-unknown] unknown type `Task`"));
    assert!(
        found.findings.iter().all(|d| d.fixes.is_empty()),
        "{}",
        said(&found)
    );
}

#[test]
fn a_built_in_record_is_never_declared() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let app = tasks(&guide.replace(
        "  mutation added",
        "  resource failed = last() as shape Failure\n  mutation added",
    ));
    let last = "\nexport const last = () => ({ code: \"\", message: \"\", reason: \"\" })\n";
    let ts = fs::read_to_string(app.path().join("app.ts")).unwrap();
    fs::write(app.path().join("app.ts"), ts + last).unwrap();
    backend(&app, &TASKS.replacen("text: string", "title: string", 1));
    let written = fix(&app, &check(&app));
    assert!(
        written.contains("title: string") && !written.contains("type Failure"),
        "{written}"
    );
}

#[test]
fn a_wrong_field_of_a_built_in_record_does_not_declare_it() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let app = tasks(
        &guide
            .replace(
                "  mutation added",
                "  resource failed = last() as shape Failure else empty(code=\"\", message=\"\", reason=\"\")\n  mutation added",
            )
            .replace("text task.text", "text `${task.text} ${failed.nothing}`"),
    );
    let last = "\nexport const last = () => ({ code: \"\", message: \"\", reason: \"\" })\n";
    let ts = fs::read_to_string(app.path().join("app.ts")).unwrap();
    fs::write(app.path().join("app.ts"), ts + last).unwrap();
    let found = check(&app);
    assert!(
        said(&found).contains("[type-unknown-field] `Failure` has no field `nothing`"),
        "{}",
        said(&found)
    );
    assert!(!said(&found).contains("Declare `"), "{}", said(&found));
}

#[test]
fn a_list_of_values_that_can_be_null_is_written() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let nullable = "done: boolean; marks: (string | null)[]; owners: ({ name: string } | null)[]";
    let api = TASKS.replacen("done: boolean", nullable, 1);
    for contract in [
        component(guide),
        guide.to_owned(),
        guide.replacen("done: bool,", "done: bool,\n  marks: string[],", 1),
    ] {
        let app = tasks(&contract);
        backend(&app, &api);
        let written = fix(&app, &check(&app));
        assert!(
            written.contains("marks: option<string>[]")
                && written.contains("owners: option<TaskOwners>[]"),
            "{written}"
        );
        let after = check(&app);
        assert_eq!(after.verdict, Verdict::Pass, "{}", said(&after));
    }
}

#[test]
fn a_string_with_a_brace_a_quote_or_slashes_is_part_of_its_field() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let (_, rest) = guide.split_once("type NewTask").unwrap();
    for text in [r#""\"}""#, r#""https://example.com""#] {
        let link = format!("  link: string = {text},\n");
        let app = tasks(&guide.replacen("  done: bool,\n", &format!("  done: bool,\n{link}"), 1));
        backend(
            &app,
            &TASKS.replacen("done: boolean", "done: boolean; owner: string", 1),
        );
        let written = fix(&app, &check(&app));
        assert!(
            written.contains(&link)
                && written.contains("  owner: string,\n}\n")
                && written.ends_with(rest),
            "{written}"
        );
        let after = check(&app);
        assert_eq!(after.verdict, Verdict::Pass, "{}", said(&after));
    }
}

#[test]
fn an_answer_that_no_shape_can_hold_is_refused() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let app = tasks(&component(guide(
        "Let Exact write the shapes",
        "app.contract",
    )));
    let (_, add) = TASKS.split_once("\n  add").unwrap();
    for (answer, named) in [
        (
            "({ a: number } | { b: string })[]",
            "`{ a: number; } | { b: string; }`",
        ),
        ("Record<string, number>[]", "`{ [x: string]: number; }`"),
        ("bigint[]", "`bigint`"),
    ] {
        let list = format!("tasks: {{ list: F<\"query\", \"public\", {{}}, {answer}>\n  add{add}");
        backend(&app, &list);
        let found = said(&check(&app));
        assert!(
            found.contains(&format!(
                "A Contract shape cannot hold `tasks`, which is {named}."
            )),
            "{found}"
        );
    }
}

#[test]
fn declarations_follow_a_grouped_use() {
    check_theme("{\n  Base,\n}", "", "Base");
}

#[test]
fn a_style_with_an_imported_base_keeps_the_shapes_in_scope() {
    check_theme("Base", "style Child = Base with:\n  padding=12\n", "Child");
}

fn check_theme(names: &str, style: &str, class: &str) {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let body = component(guide("Let Exact write the shapes", "app.contract"));
    let body = body.replace("column:", &format!("column class={class}:"));
    let import = format!("use {names} from \"./theme.contract\"\n");
    let app = tasks(&format!("{import}{style}{body}"));
    fs::write(
        app.path().join("theme.contract"),
        "style Base:\n  width=120\n",
    )
    .unwrap();
    let written = fix(&app, &check(&app));
    assert!(
        written.starts_with(&format!("{import}\ntype Task = {{")),
        "{written}"
    );
    let after = check(&app);
    assert_eq!(after.verdict, Verdict::Pass, "{}", said(&after));
}

#[test]
fn a_missing_shape_does_not_repair_an_unrelated_placeholder() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let body = component(guide("Let Exact write the shapes", "app.contract"));
    let body = body.replace(
        "  mutation added",
        "  resource status = last() as shape Status else empty(code=\"bad\")\n  mutation added",
    );
    let app = tasks(&format!("type Status = {{ code: number }}\n{body}"));
    let ts = guide("Let Exact write the shapes", "app.ts");
    fs::write(
        app.path().join("app.ts"),
        format!("{ts}\nexport const last = () => ({{ code: 0 }})\n"),
    )
    .unwrap();
    let found = check(&app);
    let (fixed, written) = apply(&app, &found);
    assert_eq!(fixed.verdict, Verdict::Findings, "{}", said(&found));
    assert!(written.contains("type Task = {"));
    assert_eq!(fixed.findings.len(), 1);
    assert!(fixed.findings[0]
        .actual
        .as_ref()
        .unwrap()
        .contains("status.code"));
}

#[test]
fn a_shape_fix_stays_in_the_file_that_needs_it() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let body = component(guide("Let Exact write the shapes", "app.contract"));
    let body = body.replace("        button", "        Board()\n        button");
    let app = tasks(&format!("use Board from \"./board.contract\"\n{body}"));
    let board = r#"component Board:
  resource other = read() as shape Task[] else empty()
  view:
    text "OK"
"#;
    fs::write(app.path().join("board.contract"), board).unwrap();
    let found = check(&app);
    let board: Vec<_> = found
        .findings
        .iter()
        .filter(|d| d.range.as_ref().is_some_and(|r| r.file == "board.contract"))
        .collect();
    assert_eq!(board.len(), 2, "{}", said(&found));
    assert!(board.iter().all(|d| d.fixes.is_empty()), "{}", said(&found));
}

#[test]
fn a_rename_preserves_the_row_among_semicolon_separated_fields() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let app = tasks(&guide.replace(",\n", ";\n"));
    backend(&app, &TASKS.replace("done: boolean", "complete: boolean"));
    let found = check(&app);
    assert!(
        said(&found).contains("`done` is now `complete: bool`"),
        "{}",
        said(&found)
    );
    assert_eq!(
        fix(&app, &found),
        guide.replace("done: bool", "complete: bool")
    );
}

#[test]
fn a_nested_record_leaves_a_string_enum_its_name() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let body = component(guide("Let Exact write the shapes", "app.contract"));
    let app = tasks(&format!("enum TaskOwner = *\"home\" | \"work\"\n{body}"));
    backend(
        &app,
        &TASKS.replace("done: boolean", "owner: { name: string }"),
    );
    let written = fix(&app, &check(&app));
    assert!(
        written.contains("owner: TaskOwner2,") && written.contains("type TaskOwner2 = "),
        "{written}"
    );
    let after = check(&app);
    assert_eq!(after.verdict, Verdict::Pass, "{}", said(&after));
}

#[test]
fn lists_fit_in_the_direction_the_source_passes_them() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let body = component(guide("Let Exact write the shapes", "app.contract"));
    let app = tasks(&body.replace("NewTask(text=", "NewTask(pair=[\"a\", \"b\"], text="));
    let input = TASKS.replace(
        "task: { kind:",
        "task: { pair: ReadonlyArray<string>; kind:",
    );
    let api = input.replace(
        "done: boolean",
        "note: string | \"a\"; pair: [string, string]",
    );
    backend(&app, &api);
    let written = fix(&app, &check(&app));
    assert!(
        written.contains("note: string,") && written.matches("pair: string[]").count() == 2,
        "{written}"
    );
    let after = check(&app);
    assert_eq!(after.verdict, Verdict::Pass, "{}", said(&after));
}

#[test]
fn an_immutable_result_and_a_fixed_length_argument_are_refused_by_name() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let app = tasks(&component(guide(
        "Let Exact write the shapes",
        "app.contract",
    )));
    let api = TASKS
        .replace("done: boolean", "tags: ReadonlyArray<string>")
        .replace("task: { kind:", "task: { pair: [string, string]; kind:");
    backend(&app, &api);
    let found = check(&app);
    for name in ["tasks.tags", "add.pair"] {
        assert!(
            said(&found).contains(&format!("cannot hold `{name}`")),
            "{}",
            said(&found)
        );
    }
    assert!(found.findings.iter().all(|d| d.fixes.is_empty()));
}

#[test]
fn a_value_that_can_be_undefined_is_a_field_that_can_be_left_out() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let app = tasks(&component(guide));
    let api = TASKS.replacen(
        "done: boolean",
        "done: boolean; note: string | undefined",
        1,
    );
    backend(&app, &api);
    let written = fix(&app, &check(&app));
    assert!(written.contains("  note: string? = none,\n"), "{written}");
    let after = check(&app);
    assert_eq!(after.verdict, Verdict::Pass, "{}", said(&after));
    // The whole answer has no field to leave out.
    backend(&app, &api.replacen("}[]>", "}[] | undefined>", 1));
    fs::write(app.path().join("app.contract"), component(guide)).unwrap();
    let found = said(&check(&app));
    assert!(
        found.contains("A Contract shape cannot hold `tasks`, which is ")
            && !found.contains("Declare `Task`"),
        "{found}"
    );
}

#[test]
fn an_answer_that_can_be_null_names_its_type() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let one = guide.replace("Task[] else empty()", "Task").replace(
        "for task in list key=task._id:\n          text task.text",
        "text \"One\"",
    );
    let app = tasks(&component(&one));
    backend(&app, &TASKS.replacen("}[]>", "} | null>", 1));
    let found = check(&app);
    assert!(
        said(&found).contains("`tasks` answers `Task?`, not the type here."),
        "{}",
        said(&found)
    );
    let (_, written) = apply(&app, &found);
    assert!(written.contains("type Task = {"), "{written}");
    fs::write(
        app.path().join("app.contract"),
        written.replace("as shape Task", "as shape Task?"),
    )
    .unwrap();
    let after = check(&app);
    assert_eq!(after.verdict, Verdict::Pass, "{}", said(&after));
}

#[test]
fn an_error_after_a_wide_letter_has_its_place() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let app = tasks(&component(guide(
        "Let Exact write the shapes",
        "app.contract",
    )));
    let ts = guide("Let Exact write the shapes", "app.ts");
    let ts = ts.replace("export const tasks", "/* é😀 */ export const tasks");
    fs::write(app.path().join("app.ts"), &ts).unwrap();
    backend(
        &app,
        &TASKS.replacen("done: boolean", "scores: Record<string, number>", 1),
    );
    let found = check(&app);
    let refused = |d: &&exact_diag::Diagnostic| d.message.contains("cannot hold `tasks.scores`");
    let range = found.findings.iter().find(refused).unwrap().range.as_ref();
    assert!(ts[range.unwrap().start..].starts_with("tasks = "));
}

/// An app whose `Board` and whose root both read a list, with `api` as its backend.
fn two_lists(shape: &str, sources: [&str; 2], api: &str) -> TempDir {
    let ts = guide("Let Exact write the shapes", "app.ts");
    let (head, _) = ts.split_once("export const tasks").unwrap();
    let ts = format!(
        "{head}export const tasks = () => client.live(api.tasks.list, {{}})\n\
         export const done = () => client.live(api.tasks.done, {{}})\n"
    );
    let [first, second] = sources;
    let contract = format!(
        "{shape}component App:\n  resource list = {first}() as shape Task[] else empty()\n  \
         resource old = {second}() as shape Task[] else empty()\n  view:\n    column:\n      \
         for task in list key=task._id:\n        text task.text\n"
    );
    app(&ts, &contract, r#""tasks","done""#, api)
}

/// The backend of `two_lists`, with the fields of each answer.
fn lists(tasks: &str, done: &str) -> String {
    format!(
        "tasks: {{\n  list: F<\"query\", \"public\", {{}}, {{ _id: string; text: string{tasks} }}[]>\n  \
         done: F<\"query\", \"public\", {{}}, {{ _id: string; text: string{done} }}[]>\n}}"
    )
}

const TASK: &str = "type Task = { _id: string, text: string, open: bool }\n\n";

#[test]
fn every_command_explains_a_shape_as_the_check_does() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let tests = "test \"first\":\n  tap \"Add\"\n\ntest \"second\":\n  tap \"Add\"\n";
    let renamed = TASKS.replacen("text: string", "title: string", 1);
    let commands = [
        "build web",
        "build ios --plan",
        "build ios --sdk simulator",
        "build macos",
        "dev web --once",
        "dev ios --once",
        #[cfg(target_os = "macos")]
        "dev macos --once",
        "test",
        "test app.test.contract --target web --target ios",
        "verify",
    ];
    for (contract, api) in [
        (guide.to_owned(), renamed.as_str()),
        (component(guide), TASKS),
    ] {
        let checked = tasks(&contract);
        backend(&checked, api);
        let named = check(&checked);
        // `exact test` stops at the first error of a contract.
        let first = named.findings[0].message.split(" [type-").next().unwrap();
        let want = fix(&checked, &named);
        for command in commands {
            let app = tasks(&contract);
            backend(&app, api);
            fs::write(app.path().join("app.test.contract"), tests).unwrap();
            let args: Vec<String> = command.split(' ').map(Into::into).collect();
            let found = exact_cli::run(&args, app.path());
            let said = said(&found);
            assert_eq!(found.verdict, Verdict::Findings, "{command}: {said}");
            assert!(!said.contains("TypeScript type check"), "{command}: {said}");
            assert!(said.contains(first), "{command}: {said}");
            assert_eq!(fix(&app, &found), want, "{command}");
        }
    }
}

#[test]
fn a_test_names_the_shapes_of_the_app_in_another_folder() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let app = tasks(guide);
    backend(&app, &TASKS.replacen("text: string", "title: string", 1));
    let test = "test \"adds\":\n  tap \"Add\"\n";
    fs::write(app.path().join("app.test.contract"), test).unwrap();
    let above = app.path().parent().unwrap();
    let folder = app.path().file_name().unwrap().to_str().unwrap();
    let file = format!("{folder}/app.test.contract");
    let found = exact_cli::run(&["test".into(), file], above);
    assert!(
        said(&found).starts_with("`Task` is old."),
        "{}",
        said(&found)
    );
    let range = found.findings[0].range.as_ref().unwrap();
    assert_eq!(range.file, format!("{folder}/app.contract"));
}

#[test]
fn a_build_that_fails_for_another_reason_names_no_shape() {
    let guide = guide("Let Exact write the shapes", "app.contract");
    let app = tasks(guide);
    backend(&app, &TASKS.replacen("text: string", "title: string", 1));
    let args = ["build", "web", "--installer-identity", "x"].map(String::from);
    let found = exact_cli::run(&args, app.path());
    assert_ne!(found.verdict, Verdict::Pass);
    assert!(!said(&found).contains("is old"), "{}", said(&found));
}

#[test]
fn functions_that_change_together_are_named_together() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let api = lists("; done: \"no\"", "; done: \"yes\"; by?: string");
    let app = two_lists(TASK, ["tasks", "done"], &api);
    let found = check(&app);
    assert_eq!(
        said(&found),
        "`Task` is old. In what `tasks` and `done` answer, `open` is gone, `done` is new, as `done: enum<\"no\", \"yes\">`, `by` is new, as `by: string? = none`."
    );
    fix(&app, &found);
    let after = check(&app);
    assert_eq!(after.verdict, Verdict::Pass, "{}", said(&after));
}

#[test]
fn functions_that_need_different_fields_are_both_named() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let api = lists("; open: boolean", "; open: string");
    for sources in [["tasks", "done"], ["done", "tasks"]] {
        let app = two_lists(TASK, sources, &api);
        let found = check(&app);
        let ty = |name| if name == "tasks" { "bool" } else { "string" };
        let [a, b] = sources;
        assert_eq!(
            said(&found),
            format!(
                "One `Task` cannot fit `{a}` and `{b}`. `open` is `{}` in what `{a}` answers and `{}` in what `{b}` answers. Give one of them a shape of its own.",
                ty(a),
                ty(b)
            )
        );
        assert!(found.findings[0].fixes.is_empty());
    }
    // A shape that is still to be written has the same answer, and following it helps.
    let app = two_lists("", ["tasks", "done"], &api);
    let found = check(&app);
    assert!(
        said(&found).contains("One `Task` cannot fit `tasks` and `done`."),
        "{}",
        said(&found)
    );
    assert!(found.findings.iter().all(|d| d.fixes.is_empty()));
    let contract = fs::read_to_string(app.path().join("app.contract")).unwrap();
    let apart = contract.replace("done() as shape Task[]", "done() as shape DoneTask[]");
    fs::write(app.path().join("app.contract"), apart).unwrap();
    let written = fix(&app, &check(&app));
    assert!(written.contains("type DoneTask = {"), "{written}");
    let after = check(&app);
    assert_eq!(after.verdict, Verdict::Pass, "{}", said(&after));
}

#[test]
fn a_field_that_one_function_lacks_is_named() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let app = two_lists(TASK, ["tasks", "done"], &lists("; open: boolean", ""));
    let found = said(&check(&app));
    assert!(
        found.contains("`open` is in what `tasks` answers, but not in what `done` answers."),
        "{found}"
    );
    // The checker refuses a new field that the shape lacks, so it cannot be left out either.
    let more = lists("; open: boolean; due: number", "; open: boolean");
    let app = two_lists(TASK, ["tasks", "done"], &more);
    let found = check(&app);
    assert!(
        said(&found).contains("`due` is in what `tasks` answers, but not in what `done` answers."),
        "{}",
        said(&found)
    );
    assert!(found.findings[0].fixes.is_empty());
}

#[test]
fn an_argument_that_needs_more_than_an_answer_has_is_named() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let contract = guide
        .replace(
            "  action water:",
            "  action save(task: Task):\n    send added = add(task)\n  action water:",
        )
        .replace(
            "add(NewTask(text=\"Water the plants\", kind=\"home\"))",
            "add(first(list))",
        )
        .replace("  action water:\n    send added = add(first(list))\n", "")
        .replace(
            "button \"Add\" press=water",
            "for task in list key=task._id:\n          button \"Save\" press=save(task)",
        );
    let app = tasks(&contract);
    backend(
        &app,
        &TASKS.replacen("task: { kind", "task: { note: string; kind", 1),
    );
    let found = said(&check(&app));
    assert!(
        found.contains("One `Task` cannot fit `tasks` and `add`. `note` is in what `add` takes, but not in what `tasks` answers."),
        "{found}"
    );
}

#[test]
fn a_type_that_several_files_miss_is_declared_once() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let body = component(guide("Let Exact write the shapes", "app.contract"));
    let body = body.replace(
        "        button",
        "        Board()\n        Card()\n        button",
    );
    let part = |name: &str| {
        format!("component {name}:\n  resource other = tasks() as shape Task[] else empty()\n  view:\n    column:\n      for task in other key=task._id:\n        text task.text\n")
    };
    let app = tasks(&format!(
        "use Board from \"./board.contract\"\nuse Card from \"./card.contract\"\n{body}"
    ));
    let write = |name: &str, text: String| fs::write(app.path().join(name), text).unwrap();
    write("board.contract", part("Board"));
    write("card.contract", part("Card"));
    let found = check(&app);
    // The errors that follow from the missing type have the fix too, such as that of the loop.
    assert!(
        said(&found).contains("[type-each-list]"),
        "{}",
        said(&found)
    );
    let written = fix(&app, &found);
    let read = |name: &str| fs::read_to_string(app.path().join(name)).unwrap();
    let all = [written, read("board.contract"), read("card.contract")].concat();
    assert_eq!(all.matches("type Task = {").count(), 1, "{all}");
    let after = check(&app);
    assert_eq!(after.verdict, Verdict::Pass, "{}{all}", said(&after));
}

#[test]
fn a_missing_type_of_an_imported_shape_repairs_the_whole_app() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let (task, rest) = guide.split_once("type NewTask").unwrap();
    let app = tasks(&format!(
        "use Task from \"./types.contract\"\n\ntype NewTask{rest}"
    ));
    let task = task.replace("  done: bool,", "  done: bool,\n  owner: Owner,");
    fs::write(app.path().join("types.contract"), task).unwrap();
    let owner = "done: boolean; owner: { name: string }";
    backend(&app, &TASKS.replacen("done: boolean", owner, 1));
    fix(&app, &check(&app));
    let types = fs::read_to_string(app.path().join("types.contract")).unwrap();
    assert!(types.contains("type Owner = { name: string }"), "{types}");
    let after = check(&app);
    assert_eq!(after.verdict, Verdict::Pass, "{}", said(&after));
}

#[test]
fn an_argument_keeps_a_field_that_the_answer_lost() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let ts = guide("Let Exact write the shapes", "app.ts");
    let (head, _) = ts.split_once("export const tasks").unwrap();
    let ts = format!(
        "{head}export const tasks = () => client.live(api.tasks.list, {{}})\n\
         export const add = (task: {{ _id: string; note: string }}) => client.mutation(api.tasks.add, {{ task }})\n"
    );
    let contract = "type Task = { _id: string, note: string }\n\ncomponent App:\n  resource list = tasks() as shape Task[] else empty()\n  mutation added as shape string\n  action save(task: Task):\n    send added = add(task)\n  view:\n    column:\n      for task in list key=task._id:\n        button \"Save\" press=save(task)\n";
    let api = r#"tasks: {
  list: F<"query", "public", {}, { _id: string }[]>
  add: F<"mutation", "public", { task: { _id: string; note: string } }, string>
}"#;
    let app = app(&ts, contract, r#""tasks","add""#, api);
    let found = check(&app);
    assert_eq!(
        said(&found),
        "One `Task` cannot fit `tasks` and `add`. `note` is in what `add` takes, but not in what `tasks` answers. Give one of them a shape of its own."
    );
    assert!(found.findings[0].fixes.is_empty());

    let ts = format!("{ts}export const done = () => client.live(api.tasks.done, {{}})\n");
    let contract = contract.replace(
        "  mutation",
        "  resource other = done() as shape Task[] else empty()\n  mutation",
    );
    let api = api.replace("{ _id: string }[]>", "{ _id: string; note: string }[]>\n  done: F<\"query\", \"public\", {}, { _id: string; note: boolean }[]>");
    let both = self::app(&ts, &contract, r#""tasks","done","add""#, &api);
    let found = said(&check(&both));
    assert!(
        found.contains("`note` is `bool` in what `done` answers and `string` in what `add` takes."),
        "{found}"
    );
    assert!(!found.contains("but not in"), "{found}");
}

#[test]
fn a_disagreement_names_the_function_that_has_the_other_type() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let ts = guide("Let Exact write the shapes", "app.ts");
    let (head, _) = ts.split_once("export const tasks").unwrap();
    let ts = ["a", "b", "c"].iter().fold(head.to_owned(), |ts, name| {
        ts + &format!("export const {name} = () => client.live(api.tasks.{name}, {{}})\n")
    });
    let contract = "type Task = { _id: string }\n\ncomponent App:\n  resource first = a() as shape Task[] else empty()\n  resource second = b() as shape Task[] else empty()\n  resource third = c() as shape Task[] else empty()\n  view:\n    column:\n      for task in first key=task._id:\n        text task._id\n";
    let answer = |name: &str, more: &str| {
        format!("  {name}: F<\"query\", \"public\", {{}}, {{ _id: string{more} }}[]>\n")
    };
    let api = format!(
        "tasks: {{\n{}{}{}}}",
        answer("a", ""),
        answer("b", "; open?: boolean"),
        answer("c", "; open: string")
    );
    let third = app(&ts, contract, r#""a","b","c""#, &api);
    assert_eq!(
        said(&check(&third)),
        "One `Task` cannot fit `b` and `c`. `open` is `bool?` in what `b` answers and `string` in what `c` answers. Give one of them a shape of its own."
    );
    let middle = api.replace("open?:", "open:").replace("; open: string", "");
    let third = app(&ts, contract, r#""a","b","c""#, &middle);
    let found = said(&check(&third));
    assert!(
        found.contains("`open` is in what `b` answers, but not in what `c` answers."),
        "{found}"
    );
    // The errors of all three are explained, also of the one that the message does not name.
    let api = api
        .replacen("_id: string }", "_id: string; open: boolean }", 1)
        .replace("open?:", "open:");
    let contract = contract.replacen("_id: string }", "_id: string, open: string }", 1);
    let third = app(&ts, &contract, r#""a","b","c""#, &api);
    assert_eq!(
        said(&check(&third)),
        "One `Task` cannot fit `a` and `c`. `open` is `bool` in what `a` answers and `string` in what `c` answers. Give one of them a shape of its own."
    );
}

#[test]
fn a_fix_that_would_leave_a_name_clash_is_not_offered() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let style = "style Task:\n  padding=12\n\n";
    let body = component(guide("Let Exact write the shapes", "app.contract"));
    let body = body
        .replace("        button", "        Board()\n        button")
        .replace("column:", "column class=Task:");
    let app = tasks(&format!(
        "use Board from \"./board.contract\"\n\n{style}{body}"
    ));
    let board = format!("{style}component Board:\n  resource other = tasks() as shape Task[] else empty()\n  view:\n    column class=Task:\n      for task in other key=task._id:\n        text task.text\n");
    fs::write(app.path().join("board.contract"), board).unwrap();
    let found = check(&app);
    assert!(said(&found).contains("Declare `Task`"), "{}", said(&found));
    assert!(
        found.findings.iter().all(|d| d.fixes.is_empty()),
        "{found:#?}"
    );
}

#[test]
fn verify_corrects_the_shapes_of_an_app_in_another_folder() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let app = tasks(guide("Let Exact write the shapes", "app.contract"));
    backend(&app, &TASKS.replacen("text: string", "title: string", 1));
    let above = app.path().parent().unwrap();
    let folder = app.path().file_name().unwrap().to_str().unwrap();
    let found = exact_cli::run(&["verify".into(), folder.into()], above);
    let range = found.findings[0].range.as_ref().unwrap();
    assert_eq!(range.file, format!("{folder}/app.contract"));
    let records = serde_json::to_string(&found.findings).unwrap();
    fs::write(app.path().join("verify.json"), records).unwrap();
    let fixed = exact_cli::run(&["fix".into(), format!("{folder}/verify.json")], above);
    assert_eq!(fixed.verdict, Verdict::Pass, "{}", fixed.text);
    let written = fs::read_to_string(app.path().join("app.contract")).unwrap();
    assert!(written.contains("title: string"), "{written}");
}

#[test]
fn a_test_of_two_apps_keeps_the_errors_of_each() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let above = TempDir::new().unwrap();
    let ts = guide("Let Exact write the shapes", "app.ts");
    let line = ts
        .lines()
        .position(|line| line.starts_with("export const tasks"));
    // The other app has an error of its own in the same place, and no backend that explains it.
    let other = format!(
        "{}export const tasks = () => 5\nexport const add = (task: {{ text: string }}) => task.text\n",
        "\n".repeat(line.unwrap())
    );
    for (folder, ts) in [("one", ts), ("two", other.as_str())] {
        let app = tasks(guide("Let Exact write the shapes", "app.contract"));
        backend(&app, &TASKS.replacen("text: string", "title: string", 1));
        fs::write(app.path().join("app.ts"), ts).unwrap();
        if folder == "two" {
            let json = fs::read_to_string(app.path().join("app.json")).unwrap();
            let json = json.replace(r#""env":["CONVEX_URL"],"#, "");
            fs::write(app.path().join("app.json"), json).unwrap();
        }
        let test = "test \"adds\":\n  tap \"Add\"\n";
        fs::write(app.path().join("app.test.contract"), test).unwrap();
        fs::rename(app.keep(), above.path().join(folder)).unwrap();
    }
    let args = ["test", "one/app.test.contract", "two/app.test.contract"].map(String::from);
    let found = said(&exact_cli::run(&args, above.path()));
    assert!(found.contains("`Task` is old."), "{found}");
    assert!(!found.contains("one/app.ts("), "{found}");
    assert!(found.contains("two/app.ts("), "{found}");
}

#[test]
fn target_tests_correct_only_the_selected_components() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let main =
        "use Board from \"./board.contract\" by platform\ncomponent App:\n  view:\n    Board()\n";
    let app = tasks(main);
    let board = guide("Let Exact write the shapes", "app.contract")
        .replace("component App:", "component Board:");
    let fallback = "component Board:\n  view:\n    text \"Add\"\n";
    let write = |name: &str, text: &str| fs::write(app.path().join(name), text).unwrap();
    write("board.contract", fallback);
    write("board.web.contract", &board);
    write("board.ios.contract", &board);
    write("app.test.contract", "test \"first\":\n  tap \"Add\"\n");
    backend(
        &app,
        &TASKS.replacen("done: boolean", "complete: boolean", 1),
    );
    for command in [
        "check web",
        #[cfg(unix)]
        "test web",
        "test --target web --target ios",
    ] {
        let args: Vec<_> = command.split(' ').map(String::from).collect();
        let found = exact_cli::run(&args, app.path());
        let named: Vec<_> = found
            .findings
            .iter()
            .filter(|d| d.message.contains("`done` is now `complete: bool`"))
            .map(|d| d.range.as_ref().unwrap().file.as_str())
            .collect();
        let both = command.ends_with("ios");
        let files = ["board.web.contract", "board.ios.contract"];
        assert_eq!(
            named,
            files[..1 + usize::from(both)],
            "{command}: {}",
            said(&found)
        );
        if both {
            assert_eq!(fix(&app, &found), main);
        }
    }
    let read = |name: &str| fs::read_to_string(app.path().join(name)).unwrap();
    assert_eq!(read("board.contract"), fallback);
    for file in ["board.web.contract", "board.ios.contract"] {
        assert_eq!(read(file), board.replace("done: bool", "complete: bool"));
    }
}

#[test]
fn a_platform_type_names_its_selected_file_and_keeps_the_shared_interface() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let (task, rest) = guide.split_once("type NewTask").unwrap();
    let app = tasks(&format!(
        "use Task from \"./types.contract\" by platform\n\ntype NewTask{rest}"
    ));
    for file in ["types.contract", "types.web.contract"] {
        fs::write(app.path().join(file), task).unwrap();
    }
    fs::write(
        app.path().join("app.test.contract"),
        "test \"first\":\n  tap \"Add\"\n",
    )
    .unwrap();
    backend(
        &app,
        &TASKS.replacen("done: boolean", "complete: boolean", 1),
    );
    let args = ["test", "--target", "web"].map(String::from);
    let found = exact_cli::run(&args, app.path());
    assert!(
        said(&found).contains("`done` is now `complete: bool`"),
        "{}",
        said(&found)
    );
    assert_eq!(
        found.findings[0].range.as_ref().unwrap().file,
        "types.web.contract"
    );
    assert!(found.findings[0].fixes.is_empty());
}

#[test]
fn a_shared_shape_follows_both_queries_through_a_third_component() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let app = two_lists("", ["tasks", "done"], &lists("", ""));
    let mut main = String::new();
    for (name, sources) in [
        ("Board", &["tasks"][..]),
        ("Both", &["tasks", "done"]),
        ("Card", &["done"]),
    ] {
        main += &format!("use {name} from \"./{name}.contract\"\n");
        let mut part = format!("component {name}:\n");
        for source in sources {
            part += &format!("  resource {source}List = {source}() as shape Task[] else empty()\n");
        }
        part += "  view:\n    text \"Tasks\"\n";
        fs::write(app.path().join(format!("{name}.contract")), part).unwrap();
    }
    main += "component App:\n  view:\n    column:\n      Board()\n      Both()\n      Card()\n";
    fs::write(app.path().join("app.contract"), main).unwrap();
    fix(&app, &check(&app));
    let after = check(&app);
    assert_eq!(after.verdict, Verdict::Pass, "{}", said(&after));
    let parts = ["Board", "Both", "Card"]
        .map(|name| fs::read_to_string(app.path().join(format!("{name}.contract"))).unwrap());
    assert_eq!(parts.concat().matches("type Task =").count(), 1);
}

#[test]
fn a_fix_cannot_invent_a_required_argument() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let app = tasks(guide);
    backend(
        &app,
        &TASKS.replace("task: { kind:", "task: { note: string; kind:"),
    );
    let found = exact_cli::run(&["build".into(), "web".into()], app.path());
    assert!(said(&found).contains("note: string"), "{}", said(&found));
    assert!(found.findings.iter().all(|d| d.fixes.is_empty()));
}

#[cfg(target_os = "macos")]
#[test]
fn apple_previews_correct_the_missing_types_once() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let guide = guide("Let Exact write the shapes", "app.contract");
    let full = format!("{guide}\npreview \"Tasks\":\n  App()\n");
    for host in ["ios", "macos"] {
        let app = tasks(&component(&full));
        let args = ["dev", host, "--once", "--preview", "Tasks"].map(String::from);
        let found = exact_cli::run(&args, app.path());
        assert!(
            said(&found).contains("Declare `Task`"),
            "{host}: {}",
            said(&found)
        );
        assert_eq!(fix(&app, &found), full);
    }
}

/// Ends the server also when the test fails.
struct Server(std::process::Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_running_dev_server_names_the_field_after_a_backend_change() {
    use std::io::{BufRead, BufReader, Read, Write};
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let app = tasks(guide("Let Exact write the shapes", "app.contract"));
    let mut server = std::process::Command::new(env!("CARGO_BIN_EXE_exact"));
    server
        .args(["dev", "--no-interactive", "--port", "0"])
        .current_dir(app.path())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    let mut server = Server(server.spawn().unwrap());
    let (send, lines) = std::sync::mpsc::channel();
    let output = BufReader::new(server.0.stderr.take().unwrap());
    std::thread::spawn(move || {
        output
            .lines()
            .map_while(Result::ok)
            .try_for_each(|line| send.send(line))
    });
    let wait = |text: &str| {
        let mut read = String::new();
        while !read.contains(text) {
            let line = lines.recv_timeout(std::time::Duration::from_secs(60));
            read += &(line.unwrap_or_else(|e| panic!("{e} for {text:?} after {read}")) + "\n");
        }
        read
    };
    let serving = wait("serving http://");
    let address = serving.split_once("http://").unwrap().1;
    let address = address.split(['/', '\n']).next().unwrap().to_owned();
    wait("built (");
    backend(&app, &TASKS.replacen("text: string", "title: string", 1));
    let old = "`Task` is old. In what `tasks` answers, `text` is now `title: string`.";
    let read = wait(old);
    assert!(!read.contains("TypeScript type check"), "{read}");
    // An open page shows the same.
    let mut page = std::net::TcpStream::connect(&address).unwrap();
    write!(
        page,
        "GET / HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut body = String::new();
    page.read_to_string(&mut body).unwrap();
    assert!(body.contains("is old. In what"), "{body}");
    backend(&app, TASKS);
    wait("built (");
}
