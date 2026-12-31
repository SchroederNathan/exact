use super::*;

#[test]
fn watch_admits_c_cpp_zig_laser_and_blood() {
    let scratch = tempfile::tempdir().unwrap();
    let app = scratch.path();
    fs::write(
        app.join("app.json"),
        json!({
            "app": {"id": "org.example.watchlangs", "name": "WatchLangs"},
            "watch": {"component": "WatchApp", "source": "watch.contract"}
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        app.join("watch.contract"),
        "component WatchApp:\n  resource greeting = greeting() as shape string\n  view:\n    text greeting\n",
    )
    .unwrap();
    let entry = contract::Manifest::read(app)
        .unwrap()
        .watch()
        .unwrap()
        .unwrap();
    for (file, body) in [
        (
            "app.c",
            "#include \"exact_types.h\"\ntypedef struct { int u; } App;\nstatic void greeting(App *a, exact_call *c) { (void)a; exact_answer_greeting(c, exact_str_lit(\"hi\")); }\nEXACT_EXPORT(App, greeting);\n",
        ),
        (
            "app.cpp",
            "#include \"exact_types.hpp\"\nstruct App { exact::Task<std::string> greeting() { co_return std::string(\"hi\"); } };\nEXACT_EXPORT(App, greeting);\n",
        ),
        (
            "app.zig",
            "const exact = @import(\"exact_app\");\npub const exact_sources = .{\"greeting\"};\npub const App = struct { pub fn greeting(_: *App, call: *exact.Call) void { call.answer(\"hi\"); } };\n",
        ),
        (
            "app.lsr",
            "use exact_app\nuse exact_types\nconst EXACT_SOURCES = \"greeting\"\nrecord App:\n\t_u: u32\nfn greeting(edit app: App, call: u64):\n\tanswer_greeting(call, \"hi\")\n",
        ),
        (
            "app.blood",
            "namespace app\npub const EXACT_SOURCES: str = \"greeting\"\npub struct App { pub u: u32 }\npub fn app_init() -> App { App { u: 0 } }\npub fn greeting(mut app: App, call: exact.Call) needs { exact.Host } { exact_types.answer_greeting(call, \"hi\") }\n",
        ),
    ] {
        fs::write(app.join(file), body).unwrap();
        let p = plan(app, &entry, true).unwrap_or_else(|e| panic!("watch::plan failed for {file}: {e}"));
        assert!(p.app_code, "{file} should enable watch app_code");
        fs::remove_file(app.join(file)).unwrap();
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "compiles, links, codesigns, and executes Watch apps and Watch widgets for C, C++, Zig, Laser S, and Blood on a watchOS simulator"]
fn watch_and_widgets_link_and_run_c_cpp_zig_laser_and_blood() {
    let app_contract = r#"type Item = { label: string, count: number }
type DemoWidgetProps = { heading: string, subtitle: string }
type DemoWidgetEntry = { date: number, props: DemoWidgetProps }

component App:
  resource rows = watchItems() as shape Item[]
  resource summary = watchSummary(rows) as shape string
  resource feed = demoWidget(1000) as shape DemoWidgetEntry[]
  view:
    text summary

component DemoWidget:
  props:
    heading: string
    subtitle: string
  view:
    column:
      text heading
      text subtitle
"#;
    let watch_contract = r#"type Item = { label: string, count: number }

component WatchDemo:
  resource rows = watchItems() as shape Item[]
  resource summary = watchSummary(rows) as shape string
  view:
    column gap=4:
      text summary
"#;
    let manifest_text = json!({
        "app": {"id": "org.example.watchlangs", "name": "WatchLangs"},
        "watch": {"component": "WatchDemo", "source": "watch.contract"},
        "widgets": [{
            "kind": "demo-widget",
            "title": "Demo Widget",
            "families": ["systemSmall"],
            "watchFamilies": ["accessoryRectangular"],
            "component": "DemoWidget",
            "props": "DemoWidgetProps",
            "refresh": "demoWidget",
            "preview": {"heading": "Preview", "subtitle": "wait"}
        }]
    })
    .to_string();

    let langs: [(&str, &str, &str); 5] = [
        (
            "c",
            "app.c",
            r#"#include "exact_types.h"
typedef struct { int unused; } App;
static void watchItems(App *app, exact_call *call) {
    (void)app;
    ItemBuilder b;
    ItemBuilder_init(&b, 2u);
    Item a = { exact_str_lit("a"), 10.0 };
    Item c = { exact_str_lit("b"), 20.0 };
    ItemBuilder_push(&b, &a);
    ItemBuilder_push(&b, &c);
    ItemTable t = ItemBuilder_finish(&b);
    exact_answer_watchItems(call, t);
    ItemTable_release(&t);
}
static void watchSummary(App *app, exact_call *call, ItemTable items) {
    (void)app;
    ItemRows rows = ItemTable_rows(items);
    int64_t total = 0;
    for (size_t i = 0; i < rows.len; i++) total += (int64_t)ItemRow_count(ItemRows_get(rows, i));
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_cstr(&out, "watch-c:");
    exact_buf_fmt_i64(&out, total);
    exact_answer_watchSummary(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}
static void demoWidget(App *app, exact_call *call, double now) {
    (void)app;
    DemoWidgetEntry entry = { now, { exact_str_lit("widget-c"), exact_str_lit("ok") } };
    DemoWidgetEntryList list = { &entry, 1u };
    exact_answer_demoWidget(call, list);
}
EXACT_EXPORT(App, watchItems, watchSummary, demoWidget);
"#,
        ),
        (
            "cpp",
            "app.cpp",
            r#"#include "exact_types.hpp"
struct App {
    exact::Task<exact::Table<Item>> watchItems() {
        exact::TableBuilder<Item> b(2u);
        b.push(Item{ "a", 10.0 });
        b.push(Item{ "b", 20.0 });
        co_return co_await b.finish();
    }
    exact::Task<std::string> watchSummary(exact::Table<Item> items) {
        co_return items.rows([](exact::Rows<Item> rows) {
            long long total = 0;
            for (auto r : rows) total += static_cast<long long>(r.count());
            return std::string("watch-cpp:") + std::to_string(total);
        });
    }
    exact::Task<std::vector<DemoWidgetEntry>> demoWidget(double now) {
        co_return std::vector<DemoWidgetEntry>{
            DemoWidgetEntry{ now, DemoWidgetProps{ "widget-cpp", "ok" } }
        };
    }
};
EXACT_EXPORT(App, watchItems, watchSummary, demoWidget);
"#,
        ),
        (
            "zig",
            "app.zig",
            r#"const std = @import("std");
const exact = @import("exact_app");
const types = @import("exact_types");
pub const exact_sources = .{ "watchItems", "watchSummary", "demoWidget" };
pub const App = struct {
    pub fn watchItems(_: *App, call: *exact.Call) void {
        var b = exact.TableBuilder(types.Item).init(call.turnAllocator());
        defer b.deinit();
        b.push(.{ .label = "a", .count = 10.0 }) catch return;
        b.push(.{ .label = "b", .count = 20.0 }) catch return;
        var t = b.finish() catch return;
        defer t.release();
        call.answer(t);
    }
    pub fn watchSummary(_: *App, call: *exact.Call, items: exact.Table(types.Item)) void {
        const rows = items.rows() catch return;
        var total: i64 = 0;
        for (0..rows.len()) |i| total += @intFromFloat(rows.get(i).count());
        const out = std.fmt.allocPrint(call.turnAllocator(), "watch-zig:{d}", .{total}) catch return;
        call.answer(out);
    }
    pub fn demoWidget(_: *App, call: *exact.Call, now: f64) void {
        const entries = [_]types.DemoWidgetEntry{.{
            .date = now,
            .props = .{ .heading = "widget-zig", .subtitle = "ok" },
        }};
        const slice: []const types.DemoWidgetEntry = &entries;
        call.answer(slice);
    }
};
"#,
        ),
        (
            "laser",
            "app.lsr",
            "use exact_app\nuse exact_types\n\nconst EXACT_SOURCES = \"watchItems, watchSummary, demoWidget\"\n\nrecord App:\n\t_u: u32\n\nfn watchItems(edit app: App, call: u64):\n\tvar b = ItemBuilder_new()\n\tItemBuilder_push(edit b, Item(label: str(\"a\"), count: 10.0)) else:\n\t\texact_fail(call, \"E_TABLE\", \"push\")\n\t\treturn\n\tItemBuilder_push(edit b, Item(label: str(\"b\"), count: 20.0)) else:\n\t\texact_fail(call, \"E_TABLE\", \"push\")\n\t\treturn\n\tlet t = ItemBuilder_finish(b) else:\n\t\texact_fail(call, \"E_TABLE\", \"finish\")\n\t\treturn\n\tanswer_watchItems(call, t)\n\tItemTable_release(t)\n\nfn watchSummary(edit app: App, call: u64, items: ItemTable):\n\tlet rows = ItemTable_open(items) else:\n\t\texact_fail(call, \"E_TABLE\", \"open\")\n\t\treturn\n\tvar total: i64 = 0\n\tfor i in 0..<ItemRows_len(rows):\n\t\ttotal += i64(ItemRows_count(rows, i))\n\tvar out: u8[+]\n\tout.add_all(\"watch-laser:\")\n\tout.add_number(total)\n\tanswer_watchSummary(call, out)\n\nfn demoWidget(edit app: App, call: u64, now: f64):\n\tvar entries: DemoWidgetEntry[+]\n\tentries.add(DemoWidgetEntry(date: now, props: DemoWidgetProps(heading: str(\"widget-laser\"), subtitle: str(\"ok\"))))\n\tanswer_demoWidget(call, entries)\n",
        ),
        (
            "blood",
            "app.blood",
            r#"namespace app

pub const EXACT_SOURCES: str = "watchItems, watchSummary, demoWidget"

pub struct App { pub unused: u32 }
pub fn app_init() -> App { App { unused: 0 } }

pub fn watchItems(mut app: App, call: exact.Call) needs { exact.Host } {
    let b = exact_types.ItemBuilder_new()
    try {
        exact_types.ItemBuilder_push(mut b, exact_types.Item { label: "a", count: 10.0 })?
        exact_types.ItemBuilder_push(mut b, exact_types.Item { label: "b", count: 20.0 })?
    } catch {
        e => { exact_types.ItemBuilder_free(b); exact.fail(call, e.code, e.message); return }
    }
    let t = try { exact_types.ItemBuilder_finish(b)? } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    exact_types.answer_watchItems(call, t)
    exact_types.ItemTable_release(t)
}

pub fn watchSummary(mut app: App, call: exact.Call, items: exact_types.ItemTable) needs { exact.Host } {
    let rows = try { exact_types.ItemTable_open(items)? } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    let total: i64 = 0
    let n = exact_types.ItemRows_len(rows)
    let i: u32 = 0
    while i < n {
        total = total + exact_types.ItemRows_count(rows, i).to_i64()
        i = i + 1
    }
    exact_types.answer_watchSummary(call, "watch-blood:${total}")
}

pub fn demoWidget(mut app: App, call: exact.Call, now: f64) needs { exact.Host } {
    exact_types.answer_demoWidget(call, [exact_types.DemoWidgetEntry {
        date: now,
        props: exact_types.DemoWidgetProps { heading: "widget-blood", subtitle: "ok" },
    }])
}
"#,
        ),
    ];

    struct WatchSim(String);
    impl Drop for WatchSim {
        fn drop(&mut self) {
            let _ = run("xcrun", &strings(&["simctl", "shutdown", &self.0]));
            let _ = run("xcrun", &strings(&["simctl", "delete", &self.0]));
        }
    }
    let runtimes: Value = serde_json::from_str(
        &run("xcrun", &strings(&["simctl", "list", "runtimes", "-j"])).unwrap(),
    )
    .unwrap();
    let runtime = runtimes["runtimes"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|r| {
            r["isAvailable"] == true
                && r["identifier"]
                    .as_str()
                    .is_some_and(|id| id.contains("watchOS"))
        })
        .expect("installed watchOS simulator runtime")["identifier"]
        .as_str()
        .unwrap()
        .to_owned();
    let devices: Value = serde_json::from_str(
        &run("xcrun", &strings(&["simctl", "list", "devicetypes", "-j"])).unwrap(),
    )
    .unwrap();
    let devicetype = devices["devicetypes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| {
            d["identifier"].as_str().is_some_and(|id| {
                id.contains("Apple-Watch-Series-10")
                    || id.contains("Apple-Watch-Ultra-2")
                    || id.contains("Apple-Watch-Series-9")
                    || id.contains("Apple-Watch-Series-7")
            })
        })
        .expect("Apple Watch simulator device type")["identifier"]
        .as_str()
        .unwrap()
        .to_owned();
    let udid = run(
        "xcrun",
        &strings(&[
            "simctl",
            "create",
            "exact-watch-5langs-test",
            &devicetype,
            &runtime,
        ]),
    )
    .unwrap()
    .trim()
    .to_owned();
    let _sim = WatchSim(udid.clone());
    run("xcrun", &strings(&["simctl", "boot", &udid])).unwrap();
    run("xcrun", &strings(&["simctl", "bootstatus", &udid])).unwrap();

    let plat = platform(true);
    let sdk = sdk_tool("xcrun", &strings(&["--sdk", plat.sdk, "--show-sdk-path"])).unwrap();
    let triple = format!("arm64-apple-watchos{MINIMUM_OS}{}", plat.suffix);

    for (lang, file, source) in langs {
        let scratch = tempfile::tempdir().unwrap();
        let app = scratch.path().join("app");
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("app.json"), &manifest_text).unwrap();
        fs::write(app.join("app.contract"), app_contract).unwrap();
        fs::write(app.join("watch.contract"), watch_contract).unwrap();
        fs::write(app.join(file), source).unwrap();

        let manifest = contract::Manifest::read(&app).unwrap();
        let entry = manifest.watch().unwrap().unwrap();
        let product = plan(&app, &entry, true).unwrap_or_else(|e| panic!("{lang} watch plan: {e}"));
        assert!(product.app_code, "{lang}: expected watch app_code");

        // 1. Verify real watchOS device (aarch64-apple-watchos) compilation and symbol isolation.
        let device_code = app_code::Build {
            app: &app,
            manifest: &manifest.json,
            work: scratch.path().join("watch-device-code"),
            target: platform(false).target,
            minimum: MINIMUM_OS,
            plan: Some(&product.plan),
        };
        let (dev_objs, dev_flags) = device_code
            .objects_with_flags(true)
            .unwrap_or_else(|e| panic!("{lang} watchOS device build: {e}"));
        assert_eq!(dev_objs.len(), 2, "{lang}: entry.o + AppCode.o");
        if lang == "cpp" {
            assert!(
                dev_flags.iter().any(|f| f == "-lc++"),
                "cpp watchOS must pass -lc++: {dev_flags:?}"
            );
        }

        // 2. Build, link, and codesign Watch.app + Watch.app/PlugIns/ExactWidgets.appex.
        let phone = PlistOptions::minimal("org.example.watchlangs", "WatchLangs");
        let out = scratch.path().join("out");
        let bundle = for_host(Some(&app), &manifest, &entry, &product, &phone, &out)
            .unwrap_or_else(|e| panic!("{lang} watch for_host: {e}"));
        let widget_bundle = bundle.join(widgets::EXTENSION);
        assert!(
            bundle.join(&phone.executable_name).is_file(),
            "{lang} watch exe"
        );
        assert!(
            widget_bundle.join("ExactWidgets").is_file(),
            "{lang} watch widget exe"
        );
        run(
            "/usr/bin/codesign",
            &strings(&["--verify", "--deep", "--strict", bundle.to_str().unwrap()]),
        )
        .unwrap_or_else(|e| panic!("{lang} watch codesign: {e}"));

        // 3. Link and execute WatchDriver (zero-copy IBSL table) + Watch Widget refresh on simulator.
        let watch_work = out.join("work");
        let sim_code = app_code::Build {
            app: &app,
            manifest: &manifest.json,
            work: watch_work.join("app-code"),
            target: plat.target,
            minimum: MINIMUM_OS,
            plan: Some(&product.plan),
        };
        let (sim_objs, sim_flags) = sim_code.objects_with_flags(false).unwrap();
        let watch_archive = session(&plat, &product).unwrap();
        let probe_src = watch_work.join("WatchProbe.swift");
        fs::write(
            &probe_src,
            format!(
                r#"import Foundation
@main struct WatchProbe {{
  static func main() async throws {{
    let driver = WatchDriver(
      plan: URL(fileURLWithPath: {:?}), measure: measureText,
      size: WatchSize(width: 198, height: 242, font: 17))
    var frame = driver.initial!
    let stream = AsyncStream<Void> {{ cont in driver.onWake {{ cont.yield(()) }} }}
    if let next = try await driver.send(.shown(frame.ack)) {{ frame = next }}
    var iter = stream.makeAsyncIterator()
    for _ in 0..<20 {{
      let texts = frame.items.map(\.title)
      if texts.contains("watch-{lang}:30") {{
        print("WATCH_OK:" + texts.joined(separator: "|"))
        return
      }}
      _ = await iter.next()
      if let next = try await driver.send(.library) {{
        frame = next
        if let acked = try await driver.send(.shown(frame.ack)) {{ frame = acked }}
      }}
    }}
    fputs("WATCH_TIMEOUT:\(frame.items.map(\.title))\n", stderr)
    exit(1)
  }}
}}
"#,
                bundle.join("watch.plan").display().to_string()
            ),
        )
        .unwrap();
        let watch_probe = watch_work.join("WatchProbe");
        let mut probe_args = strings(&["--sdk", plat.sdk]);
        probe_args.extend(swift_link::optimized_module(
            "WatchProbe",
            "5",
            &sdk,
            &triple,
        ));
        probe_args.extend(strings(&[
            "-D",
            "WATCH_APP_CODE",
            "-I",
            watch_work.to_str().unwrap(),
            "-import-objc-header",
            watch_work.join("Watch.h").to_str().unwrap(),
            watch_work.join("Scene.swift").to_str().unwrap(),
            root()
                .join("apple/watch/WatchDriver.swift")
                .to_str()
                .unwrap(),
            probe_src.to_str().unwrap(),
            watch_archive.to_str().unwrap(),
        ]));
        probe_args.extend(sim_objs.iter().map(|p| p.display().to_string()));
        probe_args.extend(sim_flags.iter().cloned());
        probe_args.extend(strings(&[
            "-Xlinker",
            "-dead_strip",
            "-o",
            watch_probe.to_str().unwrap(),
        ]));
        run_swift(&probe_args, &out).unwrap_or_else(|e| panic!("{lang} watch probe link: {e}"));
        let watch_out = run(
            "xcrun",
            &strings(&["simctl", "spawn", &udid, watch_probe.to_str().unwrap()]),
        )
        .unwrap_or_else(|e| panic!("{lang} watch probe run: {e}"));
        assert!(
            watch_out.contains(&format!("WATCH_OK:watch-{lang}:30")),
            "{lang}: {watch_out}"
        );

        let widget_work = watch_work.join("watch-widgets");
        let declared_probe = widget_work.join("DeclaredProbe.swift");
        fs::write(
            &declared_probe,
            fs::read_to_string(widget_work.join("Declared.swift"))
                .unwrap()
                .replace("@main ", ""),
        )
        .unwrap();
        let widget_probe_src = widget_work.join("WidgetProbe.swift");
        fs::write(
            &widget_probe_src,
            format!(
                r#"import Foundation
@main struct WidgetProbe {{
  static func main() throws {{
    let refresh = try Data(contentsOf: URL(fileURLWithPath: {:?}))
    let plan = try Data(contentsOf: URL(fileURLWithPath: {:?}))
    var output: String?
    let ok = refresh.withUnsafeBytes {{ buf in
      let base = buf.bindMemory(to: UInt8.self).baseAddress
      let write: @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int) -> Void = {{
        ctx, ptr, len in
        guard let ctx else {{ return }}
        let text = if let ptr, len > 0 {{
          String(decoding: UnsafeBufferPointer(start: ptr, count: len), as: UTF8.self)
        }} else {{ "" }}
        ctx.assumingMemoryBound(to: String?.self).pointee = text
      }}
      return withUnsafeMutablePointer(to: &output) {{ out in
        exact_widget_library_refresh(base, buf.count, exact_app_libraries(), 1_787_915_400_000, out, write)
      }}
    }}
    precondition(ok)
    let line = output!.split(separator: "\n").first!
    let props = String(line.split(separator: " ", maxSplits: 1)[1])
    let items = try widgetFrame(
      plan: plan, props: props, size: CGSize(width: 170, height: 72), body: 16, date: Date())
    let texts = items.compactMap {{ $0.paragraph?.text }}
    print("WATCH_WIDGET_OK:" + texts.joined(separator: "|"))
  }}
}}
"#,
                widget_bundle
                    .join("demo-widget.refresh")
                    .display()
                    .to_string(),
                widget_bundle.join("demo-widget.plan").display().to_string()
            ),
        )
        .unwrap();
        let widget_probe = widget_work.join("WidgetProbe");
        let widget_archive = super::widgets::declared::watch_session(true, true, false).unwrap();
        let mut wp_args = strings(&["--sdk", plat.sdk]);
        wp_args.extend(swift_link::optimized_module(
            "WatchWidgetProbe",
            "6",
            &sdk,
            &triple,
        ));
        wp_args.extend(strings(&[
            "-I",
            widget_work.to_str().unwrap(),
            "-import-objc-header",
            widget_work.join("Widget.h").to_str().unwrap(),
            root()
                .join("apple/widget/WidgetDriver.swift")
                .to_str()
                .unwrap(),
            root()
                .join("apple/widget/WidgetProvider.swift")
                .to_str()
                .unwrap(),
            root()
                .join("apple/widget/WidgetText.swift")
                .to_str()
                .unwrap(),
            root()
                .join("apple/widget/WidgetView.swift")
                .to_str()
                .unwrap(),
            root()
                .join("apple/widget/WidgetLibraryRefresh.swift")
                .to_str()
                .unwrap(),
            widget_work.join("Scene.swift").to_str().unwrap(),
            declared_probe.to_str().unwrap(),
            widget_probe_src.to_str().unwrap(),
            widget_archive.to_str().unwrap(),
        ]));
        wp_args.extend(sim_objs.iter().map(|p| p.display().to_string()));
        wp_args.extend(sim_flags.iter().cloned());
        wp_args.extend(strings(&[
            "-emit-executable",
            "-Xlinker",
            "-dead_strip",
            "-o",
            widget_probe.to_str().unwrap(),
        ]));
        run_swift(&wp_args, &out).unwrap_or_else(|e| panic!("{lang} watch widget probe link: {e}"));
        let widget_syms = run("xcrun", &["nm".into(), widget_probe.display().to_string()]).unwrap();
        assert!(
            !widget_syms.contains("exact_ibex_carrier"),
            "{lang} pulled Ibex"
        );
        let widget_out = run(
            "xcrun",
            &strings(&["simctl", "spawn", &udid, widget_probe.to_str().unwrap()]),
        )
        .unwrap_or_else(|e| panic!("{lang} watch widget probe run: {e}"));
        assert!(
            widget_out.contains(&format!("WATCH_WIDGET_OK:widget-{lang}|ok")),
            "{lang}: {widget_out}"
        );
    }
}
