import {afterAll, beforeAll, expect, test} from 'bun:test';
import {copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import playwright from 'playwright-core';
import {chromium, chromiumSandboxArgs} from '../../tools/browser/launch.mjs';
import {tool} from '../../tools/browser/paths.mjs';

const ROOT = resolve(import.meta.dir, '../..');
const MODES = ['release', 'development'];
const PRIMARY_SEED = 'chrome-ime-composition';
const VIEWPORT = {width: 960, height: 720};

const IME_APP_CONTRACT = `component App:
  state draft = ""
  state inputCount = 0
  state note = ""
  state noteCount = 0
  state clamped = "ok"
  state clampedCount = 0
  action writeDraft(v: string):
    draft = v
    inputCount = inputCount + 1
  action writeNote(v: string):
    note = v
    noteCount = noteCount + 1
  action writeClamped(v: string):
    if v.length <= 4:
      clamped = v
    clampedCount = clampedCount + 1
  action serverReset:
    draft = "server-reset"
    note = "server-reset"
  view:
    main display="flex" flex-direction="column" width=420 padding=16 gap=12:
      input id="draft-field" aria-label="Draft" value=draft input=writeDraft width=380 height=40 testId="draft-input"
      text \`Draft: \${draft}\` testId="draft-mirror"
      text \`InputCount: \${inputCount}\` testId="input-count"
      textarea id="note-field" aria-label="Note" value=note input=writeNote width=380 height=80 testId="note-input"
      text \`Note: \${note}\` testId="note-mirror"
      text \`NoteCount: \${noteCount}\` testId="note-count"
      input id="clamped-field" aria-label="Clamped" value=clamped input=writeClamped width=380 height=40 testId="clamped-input"
      text \`Clamped: \${clamped}\` testId="clamped-mirror"
      text \`ClampedCount: \${clampedCount}\` testId="clamped-count"
      button "Server Reset" press=serverReset retainFocus=true width=220 height=40 testId="server-reset"
`;

const SINGLE_LINE_IME_CONTRACT = `component App:
  state draft = "ok"
  action writeDraft(v: string):
    draft = v
  view:
    main display="flex" flex-direction="column" width=420 padding=16 gap=12:
      input id="draft-field" aria-label="Draft" value=draft input=writeDraft width=380 height=40 testId="draft-input"
      text \`Draft: \${draft}\` testId="draft-mirror"
`;

function assertExecutableFile(filePath, label) {
  if (!existsSync(filePath)) {
    throw new Error(`${label} does not exist: ${filePath}`);
  }
  const st = statSync(filePath);
  if (!st.isFile()) {
    throw new Error(`${label} is not a regular file: ${filePath}`);
  }
  if ((st.mode & 0o111) === 0) {
    throw new Error(`${label} is not executable: ${filePath}`);
  }
}

function replaceOnce(source, needle, replacement, label) {
  const parts = source.split(needle);
  if (parts.length !== 2) {
    throw new Error(`seed ${label}: expected exact single match for ${JSON.stringify(needle)}, found ${parts.length - 1}`);
  }
  return parts[0] + replacement + parts[1];
}

function mutatePublicationHtml(html, seed, mode) {
  if (!seed) return html;
  if (seed === PRIMARY_SEED) {
    return replaceOnce(
      html,
      'if(n.composing||n._hold){',
      'if(false){',
      `${seed} (${mode})`,
    );
  }
  if (seed === 'chrome-ime-double-commit') {
    const step1 = replaceOnce(
      html,
      'if(n._input&&n._heard!==value)controlRun(',
      'if(n._input)controlRun(',
      `${seed} finish (${mode})`,
    );
    return replaceOnce(
      step1,
      'if(n._heard===p.value)return;',
      '',
      `${seed} run (${mode})`,
    );
  }
  if (seed === 'chrome-ime-drop-commit') {
    return replaceOnce(
      html,
      "n.addEventListener('compositionend',finish);",
      "n.addEventListener('compositionend',()=>{});",
      `${seed} (${mode})`,
    );
  }
  if (seed === 'chrome-ime-skip-composing-input') {
    return replaceOnce(
      html,
      'if(n.composing){if(n._heard===p.value)return;n._heard=p.value;}',
      'if(n.composing)return;',
      `${seed} (${mode})`,
    );
  }
  if (seed === 'chrome-ime-text-drop-commit') {
    return replaceOnce(
      html,
      "n.addEventListener('compositionend',finish);",
      "n.addEventListener('compositionend',()=>{});",
      `${seed} (${mode})`,
    );
  }
  throw new Error(`unknown IME composition seed: ${seed}`);
}

function publishFixture(exactBin, appDir, outDir, mode) {
  const args = ['--static-web', 'build', appDir, '--out', outDir];
  if (mode === 'development') args.push('--dev');
  const res = Bun.spawnSync([exactBin, ...args], {
    cwd: ROOT,
    stdout: 'pipe',
    stderr: 'pipe',
  });
  if (res.exitCode !== 0) {
    throw new Error(
      `exact --static-web build (${mode}) failed (exit ${res.exitCode}):\n${res.stdout.toString()}\n${res.stderr.toString()}`,
    );
  }
  const indexPath = join(outDir, 'index.html');
  if (!existsSync(indexPath)) {
    throw new Error(`missing published index.html for ${mode} in ${outDir}`);
  }
  return readFileSync(indexPath, 'utf8');
}

function extractInlineScripts(html, label) {
  const scripts = [...html.matchAll(/<script\b[^>]*>([\s\S]*?)<\/script>/gi)].map(m => m[1]);
  if (scripts.length === 0) {
    throw new Error(`${label}: expected at least one inline <script> block`);
  }
  return scripts.join('\n');
}

function assertModePublicationsDistinct(releaseHtml, devHtml) {
  const relScript = extractInlineScripts(releaseHtml, 'release');
  const devScript = extractInlineScripts(devHtml, 'development');
  if (relScript === devScript) {
    throw new Error('release and development scripts must not be identical');
  }
  if (relScript.includes('$work')) {
    throw new Error('release publication script unexpectedly contains development $work instrumentation');
  }
  if (!devScript.includes('$work')) {
    throw new Error('development publication script is missing $work runtime instrumentation');
  }
  for (const [mode, script] of [['release', relScript], ['development', devScript]]) {
    for (const marker of [
      'if(n.composing||n._hold){',
      'if(n._input&&n._heard!==value)controlRun(',
      "n.addEventListener('compositionend',finish);",
      'if(n.composing){if(n._heard===p.value)return;n._heard=p.value;}',
    ]) {
      if (script.split(marker).length !== 2) {
        throw new Error(`${mode} publication script does not contain expected single IME runtime hook ${JSON.stringify(marker)}`);
      }
    }
  }
}

function assertSingleLinePublicationsDistinct(releaseHtml, devHtml) {
  const relScript = extractInlineScripts(releaseHtml, 'single-line release');
  const devScript = extractInlineScripts(devHtml, 'single-line development');
  if (relScript === devScript) {
    throw new Error('single-line release and development scripts must not be identical');
  }
  if (relScript.includes('$work')) {
    throw new Error('single-line release script unexpectedly contains development $work instrumentation');
  }
  if (!devScript.includes('$work')) {
    throw new Error('single-line development script is missing $work runtime instrumentation');
  }
  for (const [mode, script] of [['release', relScript], ['development', devScript]]) {
    for (const marker of [
      'if(!n.composing&&!n._hold&&n.value!==n.model){',
      "n.addEventListener('compositionend',finish);",
    ]) {
      if (script.split(marker).length !== 2) {
        throw new Error(`single-line ${mode} script missing expected single text.js hook ${JSON.stringify(marker)}`);
      }
    }
  }
}

function servePublication(outDir, mode) {
  let activeSeed = null;
  const server = Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    fetch(request) {
      const pathname = new URL(request.url).pathname;
      const rel = pathname === '/' ? 'index.html' : pathname.replace(/^\/+/, '');
      const filePath = join(outDir, rel);
      if (!existsSync(filePath)) {
        return new Response('not found', {status: 404});
      }
      if (filePath.endsWith('.html')) {
        const html = mutatePublicationHtml(readFileSync(filePath, 'utf8'), activeSeed, mode);
        return new Response(html, {headers: {'content-type': 'text/html; charset=utf-8'}});
      }
      const contentType = filePath.endsWith('.js')
        ? 'text/javascript; charset=utf-8'
        : filePath.endsWith('.json')
          ? 'application/json; charset=utf-8'
          : 'application/octet-stream';
      return new Response(Bun.file(filePath), {headers: {'content-type': contentType}});
    },
  });
  return {
    origin: `http://127.0.0.1:${server.port}`,
    setSeed(seed) {
      activeSeed = seed;
    },
    stop() {
      return server.stop(true);
    },
  };
}

async function settleFrames(page, frames = 3) {
  await page.evaluate(count => new Promise(resolve => {
    let remaining = count;
    const tick = () => {
      remaining -= 1;
      if (remaining <= 0) resolve();
      else requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  }), frames);
}

function formatRuntimeErrors(errors) {
  const parts = [];
  if (errors.pageErrors.length) parts.push(`pageErrors=${JSON.stringify(errors.pageErrors)}`);
  if (errors.unhandledRejections.length) parts.push(`unhandledRejections=${JSON.stringify(errors.unhandledRejections)}`);
  if (errors.consoleErrors.length) parts.push(`consoleErrors=${JSON.stringify(errors.consoleErrors)}`);
  return parts.join(', ');
}

async function readState(page) {
  return page.evaluate(() => {
    const byId = id => document.querySelector(`[data-testid="${id}"]`);
    const draft = byId('draft-input');
    const note = byId('note-input');
    const clamped = byId('clamped-input');
    return {
      activeTestId: document.activeElement?.dataset?.testid ?? null,
      draftValue: draft?.value ?? null,
      draftSelectionStart: draft?.selectionStart ?? null,
      draftSelectionEnd: draft?.selectionEnd ?? null,
      draftMirror: byId('draft-mirror')?.textContent ?? null,
      inputCount: byId('input-count')?.textContent ?? null,
      noteValue: note?.value ?? null,
      noteMirror: byId('note-mirror')?.textContent ?? null,
      noteCount: byId('note-count')?.textContent ?? null,
      clampedValue: clamped?.value ?? null,
      clampedMirror: byId('clamped-mirror')?.textContent ?? null,
      clampedCount: byId('clamped-count')?.textContent ?? null,
      events: Array.isArray(window.__imeLog) ? window.__imeLog.slice() : [],
    };
  });
}

async function runImeJourney(browser, origin, mode) {
  const context = await browser.newContext({viewport: VIEWPORT});
  const errors = {pageErrors: [], unhandledRejections: [], consoleErrors: []};
  let cdp = null;
  let primaryError = null;
  try {
    const page = await context.newPage();
    page.on('pageerror', err => errors.pageErrors.push(String(err)));
    page.on('console', msg => {
      if (msg.type() === 'error') errors.consoleErrors.push(msg.text());
    });
    await page.addInitScript(() => {
      window.__unhandledRejections = [];
      window.addEventListener('unhandledrejection', e => {
        window.__unhandledRejections.push(String(e.reason));
      });
      window.__imeLog = [];
      for (const type of ['compositionstart', 'compositionupdate', 'compositionend', 'input']) {
        window.addEventListener(type, e => {
          const target = e.target;
          if (!target?.dataset?.testid) return;
          window.__imeLog.push({
            type: e.type,
            testId: target.dataset.testid,
            isTrusted: e.isTrusted,
            isComposing: Boolean(e.isComposing),
            data: typeof e.data === 'string' ? e.data : null,
            value: typeof target.value === 'string' ? target.value : null,
          });
        }, true);
      }
    });

    await page.goto(`${origin}/`, {waitUntil: 'load'});
    await settleFrames(page);
    cdp = await context.newCDPSession(page);

    const draftInput = page.getByTestId('draft-input');
    const noteInput = page.getByTestId('note-input');
    const clampedInput = page.getByTestId('clamped-input');
    const serverResetBtn = page.getByTestId('server-reset');

    // 1. Multi-step CJK composition on <input> + retainFocus server-reset click mid-composition + kanji commit.
    await draftInput.click();
    await cdp.send('Input.imeSetComposition', {text: 'k', selectionStart: 1, selectionEnd: 1});
    await settleFrames(page, 2);
    let st = await readState(page);
    if (st.draftValue !== 'k') {
      throw new Error(`marked text lost on composition step 1 (${mode}): draft-input.value=${JSON.stringify(st.draftValue)} expected="k"`);
    }
    if (st.draftMirror !== 'Draft: k' || st.inputCount !== 'InputCount: 1') {
      throw new Error(`input reader did not observe active marked text (${mode}): mirror=${JSON.stringify(st.draftMirror)} count=${JSON.stringify(st.inputCount)}`);
    }

    await cdp.send('Input.imeSetComposition', {text: 'か', selectionStart: 1, selectionEnd: 1});
    await cdp.send('Input.imeSetComposition', {text: 'かん', selectionStart: 2, selectionEnd: 2});
    await settleFrames(page, 2);
    st = await readState(page);
    if (st.draftValue !== 'かん' || st.draftMirror !== 'Draft: かん' || st.inputCount !== 'InputCount: 3') {
      throw new Error(`multi-step marked text diverged (${mode}): value=${JSON.stringify(st.draftValue)} mirror=${JSON.stringify(st.draftMirror)} count=${JSON.stringify(st.inputCount)}`);
    }

    // Real Playwright click on retainFocus=true button triggers reactive model update without blurring input.
    await serverResetBtn.click();
    await settleFrames(page, 2);
    st = await readState(page);
    if (st.activeTestId !== 'draft-input') {
      throw new Error(`retainFocus server-reset button stole focus during IME composition (${mode}): active=${JSON.stringify(st.activeTestId)}`);
    }
    if (st.draftMirror !== 'Draft: server-reset') {
      throw new Error(`server-reset reactive model write did not commit (${mode}): mirror=${JSON.stringify(st.draftMirror)}`);
    }
    if (st.draftValue !== 'かん') {
      throw new Error(
        `marked text overwritten during active IME composition (${mode}): draft-input.value=${JSON.stringify(st.draftValue)} expected="かん"`,
      );
    }

    // Commit converted kanji and verify both DOM and model update cleanly once.
    await cdp.send('Input.insertText', {text: '漢字'});
    await settleFrames(page, 2);
    st = await readState(page);
    if (st.draftValue !== '漢字' || st.draftMirror !== 'Draft: 漢字') {
      throw new Error(`kanji composition commit failed (${mode}): value=${JSON.stringify(st.draftValue)} mirror=${JSON.stringify(st.draftMirror)} count=${JSON.stringify(st.inputCount)}`);
    }
    if (st.inputCount !== 'InputCount: 4') {
      throw new Error(`composition commit repeated input handler (${mode}): value=${JSON.stringify(st.draftValue)} count=${JSON.stringify(st.inputCount)} expected="InputCount: 4"`);
    }

    // 2. Same-text composition commit must not double-fire the counted input action.
    await page.evaluate(() => {
      const el = document.querySelector('[data-testid="draft-input"]');
      el.focus();
      el.setSelectionRange(0, el.value.length);
    });
    await cdp.send('Input.imeSetComposition', {text: 'かな', selectionStart: 2, selectionEnd: 2});
    await settleFrames(page, 2);
    st = await readState(page);
    if (st.draftValue !== 'かな' || st.draftMirror !== 'Draft: かな' || st.inputCount !== 'InputCount: 5') {
      throw new Error(`same-text marked input failed (${mode}): value=${JSON.stringify(st.draftValue)} mirror=${JSON.stringify(st.draftMirror)} count=${JSON.stringify(st.inputCount)}`);
    }
    await cdp.send('Input.insertText', {text: 'かな'});
    await settleFrames(page, 2);
    st = await readState(page);
    if (st.draftValue !== 'かな' || st.draftMirror !== 'Draft: かな' || st.inputCount !== 'InputCount: 5') {
      throw new Error(`same-text composition commit repeated input handler (${mode}): value=${JSON.stringify(st.draftValue)} mirror=${JSON.stringify(st.draftMirror)} count=${JSON.stringify(st.inputCount)}`);
    }

    // 3. Mid-string CJK composition preserves surrounding text and places caret after committed text.
    await page.evaluate(() => {
      const el = document.querySelector('[data-testid="draft-input"]');
      el.focus();
      el.setSelectionRange(0, el.value.length);
    });
    await cdp.send('Input.insertText', {text: '前後'});
    await settleFrames(page, 2);
    await page.evaluate(() => {
      const el = document.querySelector('[data-testid="draft-input"]');
      el.focus();
      el.setSelectionRange(1, 1);
    });
    await cdp.send('Input.imeSetComposition', {text: 'ちゅう', selectionStart: 3, selectionEnd: 3});
    await settleFrames(page, 2);
    st = await readState(page);
    if (st.draftValue !== '前ちゅう後') {
      throw new Error(`mid-string marked text corrupted surrounding text (${mode}): value=${JSON.stringify(st.draftValue)}`);
    }
    await cdp.send('Input.insertText', {text: '中'});
    await settleFrames(page, 2);
    st = await readState(page);
    if (
      st.draftValue !== '前中後'
      || st.draftMirror !== 'Draft: 前中後'
      || st.draftSelectionStart !== 2
      || st.draftSelectionEnd !== 2
    ) {
      throw new Error(
        `mid-string commit failed (${mode}): value=${JSON.stringify(st.draftValue)} mirror=${JSON.stringify(st.draftMirror)} sel=[${st.draftSelectionStart},${st.draftSelectionEnd}]`,
      );
    }

    // 4. Cancelled composition protects active marked text during server-reset and reconciles cleanly after cancel.
    await page.evaluate(() => {
      const el = document.querySelector('[data-testid="draft-input"]');
      el.focus();
      el.setSelectionRange(el.value.length, el.value.length);
    });
    await cdp.send('Input.imeSetComposition', {text: 'あ', selectionStart: 1, selectionEnd: 1});
    await settleFrames(page, 2);
    await serverResetBtn.click();
    await settleFrames(page, 2);
    st = await readState(page);
    if (st.draftValue !== '前中後あ') {
      throw new Error(
        `marked text overwritten during active IME composition before cancel (${mode}): draft-input.value=${JSON.stringify(st.draftValue)} expected="前中後あ"`,
      );
    }
    await cdp.send('Input.imeSetComposition', {text: '', selectionStart: 0, selectionEnd: 0});
    await settleFrames(page, 2);
    st = await readState(page);
    if (st.draftValue !== '前中後' || st.draftMirror !== 'Draft: 前中後') {
      throw new Error(
        `cancelled composition did not restore prior text (${mode}): value=${JSON.stringify(st.draftValue)} mirror=${JSON.stringify(st.draftMirror)}`,
      );
    }
    // Verify post-cancel composition is no longer stuck: another server-reset reconciles immediately.
    await serverResetBtn.click();
    await settleFrames(page, 2);
    st = await readState(page);
    if (st.draftValue !== 'server-reset') {
      throw new Error(`composition state stayed stuck after cancellation (${mode}): draft-input.value=${JSON.stringify(st.draftValue)}`);
    }

    // 5. Clamped input (max length 4) preserves overlong marked text during composition and repairs only after commit.
    await clampedInput.click();
    await page.evaluate(() => {
      const el = document.querySelector('[data-testid="clamped-input"]');
      el.setSelectionRange(0, el.value.length);
    });
    await cdp.send('Input.imeSetComposition', {text: 'あいうえおか', selectionStart: 6, selectionEnd: 6});
    await settleFrames(page, 2);
    st = await readState(page);
    if (st.clampedValue !== 'あいうえおか' || st.clampedMirror !== 'Clamped: ok') {
      throw new Error(
        `marked text overwritten during active IME composition on clamped input (${mode}): value=${JSON.stringify(st.clampedValue)} mirror=${JSON.stringify(st.clampedMirror)}`,
      );
    }
    await cdp.send('Input.insertText', {text: 'あいうえおか'});
    await settleFrames(page, 2);
    st = await readState(page);
    if (st.clampedValue !== 'ok' || st.clampedMirror !== 'Clamped: ok') {
      throw new Error(
        `clamped input failed to repair refused text after compositionend (${mode}): value=${JSON.stringify(st.clampedValue)} mirror=${JSON.stringify(st.clampedMirror)}`,
      );
    }

    // 6. Multiline <textarea> CJK composition + retainFocus server-reset protection + kanji commit.
    await noteInput.click();
    await page.evaluate(() => {
      const el = document.querySelector('[data-testid="note-input"]');
      el.setSelectionRange(0, el.value.length);
    });
    await cdp.send('Input.insertText', {text: 'line1\n'});
    await settleFrames(page, 2);
    await cdp.send('Input.imeSetComposition', {text: 'にほん', selectionStart: 3, selectionEnd: 3});
    await settleFrames(page, 2);
    await serverResetBtn.click();
    await settleFrames(page, 2);
    st = await readState(page);
    if (st.activeTestId !== 'note-input') {
      throw new Error(`retainFocus server-reset stole focus from textarea (${mode}): active=${JSON.stringify(st.activeTestId)}`);
    }
    if (st.noteValue !== 'line1\nにほん') {
      throw new Error(
        `marked text overwritten during active IME composition on textarea (${mode}): note-input.value=${JSON.stringify(st.noteValue)} expected="line1\\nにほん"`,
      );
    }
    await cdp.send('Input.insertText', {text: '日本'});
    await settleFrames(page, 2);
    st = await readState(page);
    if (st.noteValue !== 'line1\n日本' || st.noteMirror !== 'Note: line1\n日本') {
      throw new Error(
        `textarea kanji commit failed (${mode}): value=${JSON.stringify(st.noteValue)} mirror=${JSON.stringify(st.noteMirror)}`,
      );
    }

    // 7. Verify all observed composition sessions came from Blink's native InputMethodController.
    // Blink dispatches compositionstart, compositionupdate, and composing input events with isTrusted=true
    // (Chromium itself leaves compositionend.isTrusted=false during Input.insertText).
    const compEvents = st.events.filter(e => e.type.startsWith('composition'));
    const starts = compEvents.filter(e => e.type === 'compositionstart');
    const updates = compEvents.filter(e => e.type === 'compositionupdate');
    const ends = compEvents.filter(e => e.type === 'compositionend');
    const composingInputs = st.events.filter(e => e.type === 'input' && e.isComposing);
    if (starts.length !== 6 || updates.length < 6 || ends.length !== 6 || composingInputs.length < 6) {
      throw new Error(
        `unexpected Blink composition event counts (${mode}): starts=${starts.length} updates=${updates.length} ends=${ends.length} composingInputs=${composingInputs.length}`,
      );
    }
    const untrustedNative = [...starts, ...updates, ...composingInputs].filter(e => !e.isTrusted);
    if (untrustedNative.length > 0) {
      throw new Error(`untrusted synthetic composition events observed (${mode}): ${JSON.stringify(untrustedNative)}`);
    }
    const endSequence = ends.map(e => `${e.testId}:${e.data}`);
    const expectedEnds = [
      'draft-input:漢字',
      'draft-input:かな',
      'draft-input:中',
      'draft-input:',
      'clamped-input:あいうえおか',
      'note-input:日本',
    ];
    if (JSON.stringify(endSequence) !== JSON.stringify(expectedEnds)) {
      throw new Error(
        `compositionend commit sequence mismatch (${mode}): got=${JSON.stringify(endSequence)} expected=${JSON.stringify(expectedEnds)}`,
      );
    }

    const rejections = await page.evaluate(() => window.__unhandledRejections || []);
    errors.unhandledRejections.push(...rejections);
    if (errors.pageErrors.length || errors.unhandledRejections.length || errors.consoleErrors.length) {
      throw new Error(`runtime errors during IME journey (${mode}): ${formatRuntimeErrors(errors)}`);
    }
    return {
      starts: starts.length,
      updates: updates.length,
      ends: ends.length,
    };
  } catch (err) {
    primaryError = err;
    throw err;
  } finally {
    const cleanupErrors = [];
    if (cdp) {
      try {
        await cdp.detach();
      } catch (err) {
        cleanupErrors.push(err);
      }
    }
    try {
      await context.close();
    } catch (err) {
      cleanupErrors.push(err);
    }
    if (!primaryError) {
      if (cleanupErrors.length === 1) throw cleanupErrors[0];
      if (cleanupErrors.length > 1) throw new AggregateError(cleanupErrors, 'IME journey teardown failed');
    } else if (cleanupErrors.length > 0) {
      throw new AggregateError([primaryError, ...cleanupErrors], 'IME journey and teardown failed');
    }
  }
}

async function runSingleLineImeJourney(browser, origin, mode) {
  const context = await browser.newContext({viewport: VIEWPORT});
  const errors = {pageErrors: [], unhandledRejections: [], consoleErrors: []};
  let cdp = null;
  let primaryError = null;
  try {
    const page = await context.newPage();
    page.on('pageerror', err => errors.pageErrors.push(String(err)));
    page.on('console', msg => {
      if (msg.type() === 'error') errors.consoleErrors.push(msg.text());
    });
    await page.addInitScript(() => {
      window.__unhandledRejections = [];
      window.addEventListener('unhandledrejection', e => {
        window.__unhandledRejections.push(String(e.reason));
      });
      window.__imeLog = [];
      for (const type of ['compositionstart', 'compositionupdate', 'compositionend', 'input']) {
        window.addEventListener(type, e => {
          const target = e.target;
          if (!target?.dataset?.testid) return;
          window.__imeLog.push({
            type: e.type,
            testId: target.dataset.testid,
            isTrusted: e.isTrusted,
            isComposing: Boolean(e.isComposing),
            data: typeof e.data === 'string' ? e.data : null,
          });
        }, true);
      }
    });

    await page.goto(`${origin}/`, {waitUntil: 'load'});
    await settleFrames(page);
    cdp = await context.newCDPSession(page);

    const draftInput = page.getByTestId('draft-input');
    await draftInput.click();
    await page.evaluate(() => {
      const el = document.querySelector('[data-testid="draft-input"]');
      el.setSelectionRange(0, el.value.length);
    });
    await cdp.send('Input.imeSetComposition', {text: 'かん', selectionStart: 2, selectionEnd: 2});
    await settleFrames(page, 2);
    let st = await readState(page);
    if (st.draftValue !== 'かん' || st.draftMirror !== 'Draft: かん') {
      throw new Error(`single-line marked text failed (${mode}): value=${JSON.stringify(st.draftValue)} mirror=${JSON.stringify(st.draftMirror)}`);
    }
    await cdp.send('Input.insertText', {text: '漢字'});
    await settleFrames(page, 2);
    st = await readState(page);
    const composingAfterCommit = await page.evaluate(() =>
      Boolean(document.querySelector('[data-testid="draft-input"]')?.composing),
    );
    if (composingAfterCommit || st.draftValue !== '漢字' || st.draftMirror !== 'Draft: 漢字') {
      throw new Error(
        `single-line text.js composition state stuck after commit (${mode}): composing=${composingAfterCommit} value=${JSON.stringify(st.draftValue)} mirror=${JSON.stringify(st.draftMirror)}`,
      );
    }
    await cdp.send('Input.insertText', {text: '!'});
    await settleFrames(page, 2);
    st = await readState(page);
    if (st.draftValue !== '漢字!' || st.draftMirror !== 'Draft: 漢字!') {
      throw new Error(
        `single-line post-commit plain input failed (${mode}): value=${JSON.stringify(st.draftValue)} mirror=${JSON.stringify(st.draftMirror)}`,
      );
    }

    const starts = st.events.filter(e => e.type === 'compositionstart');
    const updates = st.events.filter(e => e.type === 'compositionupdate');
    const ends = st.events.filter(e => e.type === 'compositionend');
    if (starts.length !== 1 || updates.length < 1 || ends.length !== 1 || !starts[0].isTrusted || !updates.every(e => e.isTrusted)) {
      throw new Error(`single-line trusted Blink composition events invalid (${mode})`);
    }

    const rejections = await page.evaluate(() => window.__unhandledRejections || []);
    errors.unhandledRejections.push(...rejections);
    if (errors.pageErrors.length || errors.unhandledRejections.length || errors.consoleErrors.length) {
      throw new Error(`runtime errors during single-line IME journey (${mode}): ${formatRuntimeErrors(errors)}`);
    }
  } catch (err) {
    primaryError = err;
    throw err;
  } finally {
    const cleanupErrors = [];
    if (cdp) {
      try {
        await cdp.detach();
      } catch (err) {
        cleanupErrors.push(err);
      }
    }
    try {
      await context.close();
    } catch (err) {
      cleanupErrors.push(err);
    }
    if (!primaryError) {
      if (cleanupErrors.length === 1) throw cleanupErrors[0];
      if (cleanupErrors.length > 1) throw new AggregateError(cleanupErrors, 'single-line IME journey teardown failed');
    } else if (cleanupErrors.length > 0) {
      throw new AggregateError([primaryError, ...cleanupErrors], 'single-line IME journey and teardown failed');
    }
  }
}

async function captureAsyncError(fn) {
  try {
    await fn();
    return null;
  } catch (err) {
    return err instanceof Error ? err.message : String(err);
  }
}

let tempDir;
let servers = {};
let singleLineServers = {};
let browser;

beforeAll(async () => {
  const exactBin = tool(ROOT, 'exact', ['-p', 'exact-cli', '--bin', 'exact']);
  assertExecutableFile(exactBin, 'exact CLI');
  tempDir = mkdtempSync(join(tmpdir(), 'exact-web-ime-'));
  const appDir = join(tempDir, 'app');
  mkdirSync(appDir, {recursive: true});
  copyFileSync(join(ROOT, 'apps/hello/app.json'), join(appDir, 'app.json'));
  writeFileSync(join(appDir, 'app.contract'), IME_APP_CONTRACT);

  const singleAppDir = join(tempDir, 'single-app');
  mkdirSync(singleAppDir, {recursive: true});
  copyFileSync(join(ROOT, 'apps/hello/app.json'), join(singleAppDir, 'app.json'));
  writeFileSync(join(singleAppDir, 'app.contract'), SINGLE_LINE_IME_CONTRACT);

  const htmlByMode = {};
  const singleHtmlByMode = {};
  for (const mode of MODES) {
    const outDir = join(tempDir, `dist-${mode}`);
    htmlByMode[mode] = publishFixture(exactBin, appDir, outDir, mode);
    servers[mode] = servePublication(outDir, mode);

    const singleOutDir = join(tempDir, `single-dist-${mode}`);
    singleHtmlByMode[mode] = publishFixture(exactBin, singleAppDir, singleOutDir, mode);
    singleLineServers[mode] = servePublication(singleOutDir, mode);
  }
  assertModePublicationsDistinct(htmlByMode.release, htmlByMode.development);
  assertSingleLinePublicationsDistinct(singleHtmlByMode.release, singleHtmlByMode.development);

  const {executable, unavailable} = chromium({needs: []});
  if (unavailable) {
    throw new Error(`chromium unavailable: ${unavailable}`);
  }
  assertExecutableFile(executable, 'chromium');
  const sandboxArgs = chromiumSandboxArgs();
  browser = await playwright.chromium.launch({
    executablePath: executable,
    headless: true,
    args: sandboxArgs,
    chromiumSandbox: !sandboxArgs.length,
  });
}, 120_000);

afterAll(async () => {
  const cleanupErrors = [];
  for (const server of [...Object.values(servers), ...Object.values(singleLineServers)]) {
    try {
      await server.stop();
    } catch (err) {
      cleanupErrors.push(err);
    }
  }
  if (browser) {
    try {
      await browser.close();
    } catch (err) {
      cleanupErrors.push(err);
    }
  }
  if (tempDir) {
    try {
      rmSync(tempDir, {recursive: true, force: true});
    } catch (err) {
      cleanupErrors.push(err);
    }
  }
  if (cleanupErrors.length === 1) throw cleanupErrors[0];
  if (cleanupErrors.length > 1) throw new AggregateError(cleanupErrors, 'IME suite teardown failed');
}, 60_000);

test('real Chromium CDP IME composition preserves marked text, commits once, and reconciles cleanly', async () => {
  for (const mode of MODES) {
    servers[mode].setSeed(null);
    const counts = await runImeJourney(browser, servers[mode].origin, mode);
    expect(counts.starts).toBe(6);
    expect(counts.updates).toBeGreaterThanOrEqual(6);
    expect(counts.ends).toBe(6);

    singleLineServers[mode].setSeed(null);
    await runSingleLineImeJourney(browser, singleLineServers[mode].origin, mode);
  }
}, 90_000);

test('real Chromium CDP IME composition refuses marked-text overwrite, double-commit, dropped-commit, and skipped-input seeds', async () => {
  let primaryDiagnostic = null;
  for (const mode of MODES) {
    try {
      servers[mode].setSeed(PRIMARY_SEED);
      const overwriteErr = await captureAsyncError(() => runImeJourney(browser, servers[mode].origin, mode));
      expect(overwriteErr, `${PRIMARY_SEED} (${mode})`).toBe(
        `marked text overwritten during active IME composition (${mode}): draft-input.value="server-reset" expected="かん"`,
      );
      if (mode === 'release') primaryDiagnostic = overwriteErr;

      servers[mode].setSeed('chrome-ime-double-commit');
      const doubleErr = await captureAsyncError(() => runImeJourney(browser, servers[mode].origin, mode));
      expect(doubleErr, `chrome-ime-double-commit (${mode})`).toContain('composition commit repeated input handler');

      servers[mode].setSeed('chrome-ime-drop-commit');
      const dropErr = await captureAsyncError(() => runImeJourney(browser, servers[mode].origin, mode));
      expect(dropErr, `chrome-ime-drop-commit (${mode})`).toContain('composition state stayed stuck after cancellation');

      servers[mode].setSeed('chrome-ime-skip-composing-input');
      const skipErr = await captureAsyncError(() => runImeJourney(browser, servers[mode].origin, mode));
      expect(skipErr, `chrome-ime-skip-composing-input (${mode})`).toContain('input reader did not observe active marked text');

      singleLineServers[mode].setSeed('chrome-ime-text-drop-commit');
      const singleDropErr = await captureAsyncError(() =>
        runSingleLineImeJourney(browser, singleLineServers[mode].origin, mode),
      );
      expect(singleDropErr, `chrome-ime-text-drop-commit (${mode})`).toContain(
        'single-line text.js composition state stuck after commit',
      );
    } finally {
      servers[mode].setSeed(null);
      singleLineServers[mode].setSeed(null);
    }
  }
  expect(primaryDiagnostic).not.toBeNull();
  console.error(`seed refused: chrome-ime-composition :: ${primaryDiagnostic}`);
}, 90_000);
