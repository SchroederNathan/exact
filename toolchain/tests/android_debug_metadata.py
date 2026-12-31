"""Android debug metadata checks; integrated into mobile_products.py."""
from io import BytesIO
import json
import os
import re
from pathlib import Path
import shutil
import struct
import sys
import unittest
from zipfile import ZipFile
from unittest.mock import patch

import mobile_release as release
import mobile_worker as worker


class AndroidDebugMetadata:
    def test_android_debug_metadata_uses_one_approved_path_per_library(self):
        root, _ = self.prepared("android")
        for world, updates, widgets in ((None, False, False), ("plant-life", False, False), (None, True, False),
                                        ("plant-life", True, False), (None, False, True)):
            with self.subTest(world=world, updates=updates, widgets=widgets):
                libraries = release.android_libraries(world, updates, widgets)
                expected = {}
                for lib in libraries.values():
                    symbol = root / release.symbol_path(lib)
                    debug = root / release.debug_path(lib)
                    for path in (symbol, debug):
                        path.parent.mkdir(parents=True, exist_ok=True)
                        path.write_bytes(lib.encode() + (b"-debug" if path == debug else b"-full"))
                    expected["com.android.tools.build.debugsymbols/" + lib.removeprefix("lib/") + ".dbg"] = release.debug_path(lib)
                # Existing approved inputs without debug-only metadata remain usable.
                self.assertEqual(release.android_debug_files(root, libraries, set()), {})
                with patch.object(release, "check_debug_metadata") as verify:
                    self.assertEqual(release.android_debug_files(root, libraries, set(expected.values())), expected)
                    self.assertEqual(verify.call_count, len(libraries))
                if len(expected) > 1:
                    incomplete = set(expected.values()) - {next(iter(expected.values()))}
                    with self.assertRaisesRegex(ValueError, "missing native debug metadata"):
                        release.android_debug_files(root, libraries, incomplete)

    def test_android_debug_metadata_matches_functions_and_line_tables(self):
        identity = "b" * 40
        # objcopy may change string offsets and section indexes, not symbols.
        def function(offset, index, address):
            return struct.pack("<IBBHQQ", offset, 2, 0, index, address, 4)
        full = {b".text": b"code", b".debug_line": b"line", b".debug_str": b"source",
                b".symtab": function(1, 6, 0x1000), b".strtab": b"\0example\0"}
        debug = {**full, b".symtab": function(3, 5, 0x1000), b".strtab": b"\0x\0example\0"}
        del debug[b".text"]
        with patch.object(release, "elf_sections", side_effect=[(identity, full), (identity, debug)]):
            release.check_debug_metadata(b"full", b"debug")
        for reported, sections in [
                ("c" * 40, debug),
                (identity, {**debug, b".text": b"code"}),
                (identity, {**debug, b".symtab": b""}),
                (identity, {**debug, b".debug_line": b"another line"}),
                (identity, {**debug, b".debug_str": b"other source"}),
                (identity, {**debug, b".symtab": function(3, 5, 0x1004)}),
                (identity, {**debug, b".strtab": b"\0x\0unknown\0"})]:
            with self.subTest(metadata=sections), patch.object(
                    release, "elf_sections", side_effect=[(identity, full), (reported, sections)]):
                with self.assertRaisesRegex(ValueError, "native debug metadata mismatch"):
                    release.check_debug_metadata(b"full", b"debug")


    def test_play_carries_the_library_of_each_module_in_rust(self):
        root, meta = self.prepared("android")
        raw, proto, key = self.root / "raw", self.root / "resources.apk", "libexact_module_my_notes"
        library, archive = f"lib/arm64-v8a/{key}.so", "lib/arm64-v8a/librender.so"
        # The app also has an approved library of an Android archive, which has no symbols.
        inputs = {"dex/classes.dex": b"dex", archive: b"render"}
        keep = json.dumps(["digest", [], [], {"librender.so": release.digest(b"render")}])
        for lib, code in ((release.LIB, b"host"), (library, b"notes")):
            inputs.update({lib: code, "unstripped/" + Path(lib).name: code + b"-debug", release.debug_path(lib): b"lines"})
        for name, data in inputs.items():
            (raw / name).parent.mkdir(parents=True, exist_ok=True)
            (raw / name).write_bytes(data)
        with ZipFile(proto, "w") as z:
            for name in ("AndroidManifest.xml", "resources.pb", "assets/app.plan"):
                z.writestr(name, b"plan")
            z.writestr("assets/ExactKeep.json", keep)
            z.writestr("assets/ExactModules.json", b"release")

        def elf(data, symbols):
            self.assertEqual(symbols, data.endswith(b"-debug"))
            code = data.removesuffix(b"-debug")
            return ("b" * 40 if code == b"host" else "c" * 40, release.digest(code))

        with patch.object(release, "elf", elf), patch.object(release, "check_debug_metadata"):
            worker.write_module(raw, proto, root, meta)
            self.assertEqual(self.preview(root, meta)[key], "c" * 40)
            with ZipFile(root / "base.zip") as z:
                self.assertEqual(z.read(archive), b"render")
            with self.assertRaisesRegex(ValueError, "plan or native"):
                self.preview(root, dict(meta, **{key: "d" * 40}))
            with self.assertRaisesRegex(ValueError, key):
                self.preview(root, {k: v for k, v in meta.items() if k != key})
            with self.assertRaisesRegex(ValueError, "worker metadata"):
                self.preview(root, dict(meta, updates="d" * 40))
            (root / release.symbol_path(library)).write_bytes(b"other-debug")
            with self.assertRaisesRegex(ValueError, "symbol mismatch"):
                self.preview(root, meta)
            with ZipFile(root / "base.zip") as z:
                rest = {n: z.read(n) for n in z.namelist() if n != library}
            with self.assertRaisesRegex(ValueError, "plan or native"):
                self.preview_module(root, meta, rest)

    @unittest.skipUnless(os.getenv("ANDROID_HOME") and os.getenv("EXACT_BUNDLETOOL"),
                         "needs Android SDK and pinned bundletool")
    def test_play_bundle_debug_metadata_stays_out_of_device_apks(self):
        sdk = Path(os.environ["ANDROID_HOME"])
        def newest(folder):
            versions = (path for path in folder.iterdir() if path.is_dir() and re.match(r"[0-9]", path.name))
            return max(versions, key=lambda path: tuple(map(int, re.findall(r"[0-9]+", path.name))))

        build_tools = newest(sdk / "build-tools")
        ndk = newest(sdk / "ndk")
        host = "darwin-x86_64" if sys.platform == "darwin" else "linux-x86_64"
        tools = ndk / "toolchains/llvm/prebuilt" / host / "bin"
        framework = sdk / "platforms/android-36/android.jar"
        root = self.root
        raw = root / "raw"
        legacy = root / "legacy"
        prepared, meta = self.prepared("android")
        run = release.run
        meta["rehearsal"] = True
        for folder in (raw / "lib/arm64-v8a", raw / "debug/arm64-v8a", raw / "unstripped",
                       raw / "dex", root / "classes", root / "res/values", root / "assets"):
            folder.mkdir(parents=True)
        source = root / "fixture.c"
        source.write_text("int example_sum(int a, int b) { return a + b; }\n")
        full = raw / "unstripped/libexact_android.so"
        stripped = raw / release.LIB
        debug = raw / release.debug_path(release.LIB)
        run(tools / "aarch64-linux-android29-clang", "-shared", "-fpic", "-g",
            "-Wl,--build-id=sha1", "-Wl,-z,max-page-size=16384", source, "-o", full)
        run(tools / "llvm-objcopy", "--only-keep-debug", full, debug)
        run(tools / "llvm-strip", "--strip-all", "-o", stripped, full)
        java = root / "Fixture.java"
        java.write_text("package dev.exact.shop; public class Fixture extends android.app.Activity {}\n")
        run("javac", "-source", "8", "-target", "8", "-classpath", framework, "-d", root / "classes", java)
        run(build_tools / "d8", "--lib", framework, "--min-api", "29", "--release", "--output",
            raw / "dex", root / "classes/dev/exact/shop/Fixture.class")
        manifest = root / "AndroidManifest.xml"
        manifest.write_text(self.android_xml(29))
        (root / "res/values/fixture.xml").write_text('<resources><color name="fixture_color">#333366</color></resources>')
        (root / "assets/app.plan").write_bytes(b"fixture plan")
        run(build_tools / "aapt2", "compile", "--dir", root / "res", "-o", root / "compiled.zip")
        proto = root / "resources.apk"
        run(build_tools / "aapt2", "link", "--proto-format", "-I", framework, "--manifest", manifest,
            "-A", root / "assets", root / "compiled.zip", "-o", proto)
        (raw / "unstripped/mapping.txt").write_text("# mapping fixture\n")
        worker.write_module(raw, proto, prepared, meta)
        approval = release.seal(prepared, meta)
        legacy.mkdir()
        shutil.copy2(prepared / "base.zip", legacy / "base.zip")
        shutil.copytree(prepared / "symbols", legacy / "symbols")
        old_approval = release.seal(legacy, meta)
        store = root / "fixture.p12"
        bundletool = os.environ["EXACT_BUNDLETOOL"]
        env = {key: os.environ[key] for key in ("PATH", "HOME", "JAVA_HOME") if key in os.environ}
        env.update(EXACT_BUNDLETOOL=bundletool, EXACT_STORE_KEYSTORE=str(store),
                   EXACT_STORE_ALIAS="fixture", EXACT_STORE_PASSWORD="fixture-only")
        with patch.dict(os.environ, env, clear=True), patch.object(Path, "cwd", return_value=self.app):
            run("keytool", "-genkeypair", "-alias", "fixture", "-keystore", store,
                "-storepass:env", "EXACT_STORE_PASSWORD", "-keyalg", "RSA", "-dname", "CN=Fixture")
            os.environ["EXACT_STORE_CERT_SHA256"] = release.digest(run(
                "keytool", "-exportcert", "-alias", "fixture", "-keystore", store,
                "-storepass:env", "EXACT_STORE_PASSWORD", binary=True))
            for folder, expect, out in [(legacy, old_approval, root / "old"), (prepared, approval, root / "new")]:
                release.main("android", str(folder), expect, str(out), "1.0", "1", "export")
        metadata = "BUNDLE-METADATA/com.android.tools.build.debugsymbols/arm64-v8a/libexact_android.so.dbg"
        mapping = "BUNDLE-METADATA/com.android.tools.build.obfuscation/proguard.map"
        with ZipFile(root / "new/app.aab") as new, ZipFile(root / "old/app.aab") as old:
            self.assertNotIn(metadata, old.namelist())
            self.assertEqual(new.read(metadata), debug.read_bytes())
            self.assertEqual(new.read(mapping), (raw / "unstripped/mapping.txt").read_bytes())
            self.assertEqual(old.read("base/" + release.LIB), new.read("base/" + release.LIB))
        with ZipFile(root / "new/symbols.zip") as archive:
            self.assertEqual(archive.read(release.LIB.removeprefix("lib/")), full.read_bytes())
        spec = root / "device.json"
        spec.write_text(json.dumps({"supportedAbis": ["arm64-v8a"], "sdkVersion": 36,
                                    "screenDensity": 450, "supportedLocales": ["en-US"]}))
        def splits(name):
            output = root / (name + ".apks")
            run("java", "-jar", bundletool, "build-apks", f"--bundle={root / name / 'app.aab'}",
                f"--output={output}", f"--device-spec={spec}", f"--ks={store}",
                "--ks-key-alias=fixture", "--ks-pass=pass:fixture-only")
            found = False
            sizes = {}
            with ZipFile(output) as apks:
                for member in apks.namelist():
                    if not member.endswith(".apk"):
                        continue
                    payload = apks.read(member)
                    sizes[member] = len(payload)
                    with ZipFile(BytesIO(payload)) as apk:
                        self.assertFalse(any("BUNDLE-METADATA/" in path or path.endswith((".dbg", ".sym", "proguard.map"))
                                             for path in apk.namelist()))
                        if release.LIB in apk.namelist():
                            self.assertEqual(apk.read(release.LIB), stripped.read_bytes())
                            found = True
            self.assertTrue(found)
            return sizes

        self.assertEqual(splits("new"), splits("old"))

    @unittest.skipUnless(os.getenv("ANDROID_HOME") and os.getenv("EXACT_BUNDLETOOL"),
                         "needs Android SDK and pinned bundletool")
    def test_play_bundle_ships_16k_aligned_app_code_and_debug_metadata_for_every_abi(self):
        sdk = Path(os.environ["ANDROID_HOME"])
        def newest(folder):
            versions = (path for path in folder.iterdir() if path.is_dir() and re.match(r"[0-9]", path.name))
            return max(versions, key=lambda path: tuple(map(int, re.findall(r"[0-9]+", path.name))))

        build_tools = newest(sdk / "build-tools")
        ndk = newest(sdk / "ndk")
        host = "darwin-x86_64" if sys.platform == "darwin" else "linux-x86_64"
        tools = ndk / "toolchains/llvm/prebuilt" / host / "bin"
        framework = sdk / "platforms/android-36/android.jar"
        root = self.root
        raw = root / "raw-multi"
        prepared, meta = self.prepared("android")
        run = release.run
        meta["rehearsal"] = True

        # Configure the app with app.rs and both arm64-v8a and armeabi-v7a ABIs.
        (self.app / "app.rs").write_text("exact_app::export!(Shop: greeting);\n")
        (self.app / "app.json").write_text(json.dumps({
            "app": {"id": "dev.exact.shop", "name": "Shop"},
            "host": {"android": {"abis": ["arm64-v8a", "armeabi-v7a"]}},
        }))
        meta["source"] = release.source_id(self.app)

        for folder in (raw / "lib/arm64-v8a", raw / "lib/armeabi-v7a",
                       raw / "debug/arm64-v8a", raw / "debug/armeabi-v7a",
                       raw / "unstripped/arm64-v8a", raw / "unstripped/armeabi-v7a",
                       raw / "dex", root / "classes-m", root / "res-m/values", raw / "assets"):
            folder.mkdir(parents=True)

        host_c = root / "host_m.c"
        host_c.write_text("int exact_host_entry(int x) { return x + 1; }\n")
        code_c = root / "app_code_m.c"
        code_c.write_text("const void *exact_app_libraries(void) { return (const void *)0; }\n")

        # 4 KiB-aligned armeabi-v7a library must be refused by elf_sections (16 KiB required).
        bad_arm32 = root / "bad_4k.so"
        run(tools / "armv7a-linux-androideabi29-clang", "-shared", "-fpic", "-g1",
            "-Wl,--build-id=sha1", "-Wl,-z,max-page-size=4096", code_c, "-o", bad_arm32)
        with self.assertRaisesRegex(ValueError, "16 KiB"):
            release.elf_sections(bad_arm32.read_bytes())

        for abi, cc in (("arm64-v8a", "aarch64-linux-android29-clang"),
                        ("armeabi-v7a", "armv7a-linux-androideabi29-clang")):
            for name, src in (("libexact_android.so", host_c), ("libexact_app_code.so", code_c)):
                full = raw / "unstripped" / abi / name
                stripped = raw / "lib" / abi / name
                debug = raw / "debug" / abi / f"{name}.dbg"
                run(tools / cc, "-shared", "-fpic", "-g1",
                    "-Wl,--build-id=sha1", "-Wl,-z,max-page-size=16384", src, "-o", full)
                run(tools / "llvm-objcopy", "--only-keep-debug", full, debug)
                run(tools / "llvm-strip", "--strip-all", "-o", stripped, full)

        java = root / "FixtureM.java"
        java.write_text("package dev.exact.shop; public class FixtureM extends android.app.Activity {}\n")
        run("javac", "-source", "8", "-target", "8", "-classpath", framework, "-d", root / "classes-m", java)
        run(build_tools / "d8", "--lib", framework, "--min-api", "29", "--release", "--output",
            raw / "dex", root / "classes-m/dev/exact/shop/FixtureM.class")
        manifest = root / "AndroidManifestM.xml"
        manifest.write_text(self.android_xml(29))
        (root / "res-m/values/fixture.xml").write_text('<resources><color name="fixture_color">#333366</color></resources>')
        (raw / "assets/app.plan").write_bytes(b"fixture plan multi")
        run(build_tools / "aapt2", "compile", "--dir", root / "res-m", "-o", root / "compiled-m.zip")
        proto = root / "resources-m.apk"
        run(build_tools / "aapt2", "link", "--proto-format", "-I", framework, "--manifest", manifest,
            "-A", raw / "assets", root / "compiled-m.zip", "-o", proto)
        worker.write_module(raw, proto, prepared, meta)
        approval = release.seal(prepared, meta)
        self.assertIn("app_code", meta)
        self.assertIn("armeabi-v7a:native", meta)
        self.assertIn("armeabi-v7a:app_code", meta)

        store = root / "fixture-m.p12"
        bundletool = os.environ["EXACT_BUNDLETOOL"]
        env = {key: os.environ[key] for key in ("PATH", "HOME", "JAVA_HOME") if key in os.environ}
        env.update(EXACT_BUNDLETOOL=bundletool, EXACT_STORE_KEYSTORE=str(store),
                   EXACT_STORE_ALIAS="fixture", EXACT_STORE_PASSWORD="fixture-only")
        out = root / "play-multi-out"
        with patch.dict(os.environ, env, clear=True), patch.object(Path, "cwd", return_value=self.app):
            run("keytool", "-genkeypair", "-alias", "fixture", "-keystore", store,
                "-storepass:env", "EXACT_STORE_PASSWORD", "-keyalg", "RSA", "-dname", "CN=Fixture")
            os.environ["EXACT_STORE_CERT_SHA256"] = release.digest(run(
                "keytool", "-exportcert", "-alias", "fixture", "-keystore", store,
                "-storepass:env", "EXACT_STORE_PASSWORD", binary=True))
            release.main("android", str(prepared), approval, str(out), "1.0", "1", "export")

        with ZipFile(out / "app.aab") as aab:
            names = set(aab.namelist())
            for abi in ("arm64-v8a", "armeabi-v7a"):
                for lib in ("libexact_android.so", "libexact_app_code.so"):
                    self.assertIn(f"base/lib/{abi}/{lib}", names)
                    self.assertIn(f"BUNDLE-METADATA/com.android.tools.build.debugsymbols/{abi}/{lib}.dbg", names)
        with ZipFile(out / "symbols.zip") as syms:
            names = set(syms.namelist())
            for abi in ("arm64-v8a", "armeabi-v7a"):
                for lib in ("libexact_android.so", "libexact_app_code.so"):
                    self.assertIn(f"{abi}/{lib}", names)
