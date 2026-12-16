import {accessSync, constants, statSync} from 'node:fs';
import {parseAst} from 'rolldown/parseAst';

export const LAYOUT_TOLERANCE_PX = 1;

export function replaceOnce(source, needle, replacement, label) {
  const parts = source.split(needle);
  if (parts.length !== 2) {
    throw new Error(`${label}: expected exactly 1 match for anchor ${JSON.stringify(needle)}, found ${parts.length - 1}`);
  }
  return parts[0] + replacement + parts[1];
}

export function assertExecutableFile(filePath, label) {
  if (!filePath) {
    throw new Error(`${label} executable path is empty`);
  }
  let stat;
  try {
    stat = statSync(filePath);
  } catch {
    throw new Error(`${label} does not exist: ${filePath}`);
  }
  if (!stat.isFile()) {
    throw new Error(`${label} is not a regular file: ${filePath}`);
  }
  try {
    accessSync(filePath, constants.X_OK);
  } catch {
    throw new Error(`${label} is not executable: ${filePath}`);
  }
}

const JS_MIME_ESSENCES = new Set([
  'text/javascript',
  'application/javascript',
  'text/ecmascript',
  'application/ecmascript',
  'text/jscript',
  'text/livescript',
  'text/x-javascript',
  'application/x-javascript',
  'text/x-ecmascript',
  'application/x-ecmascript',
  'text/javascript1.0',
  'text/javascript1.1',
  'text/javascript1.2',
  'text/javascript1.3',
  'text/javascript1.4',
  'text/javascript1.5',
]);

const HTML_NS = 'http://www.w3.org/1999/xhtml';
const SVG_NS = 'http://www.w3.org/2000/svg';
const PARSE_URL = 'http://parse.exact.invalid/';

export function isExecutableInlineScript(script) {
  const isSvg = script.ns === SVG_NS;
  if (!isSvg && script.ns !== HTML_NS) return false;
  if (isSvg) {
    if (script.hasSvgHref) return false;
  } else if (script.hasSrc) {
    return false;
  }
  const rawType = script.type;
  const isModule = rawType !== null && rawType.toLowerCase() === 'module';
  if (isModule) return true;
  if (!isSvg && script.hasNomodule) return false;
  if (rawType === null || rawType === '') {
    if (!isSvg && rawType === null && script.language !== null && script.language !== '') {
      if (!JS_MIME_ESSENCES.has(`text/${script.language}`.toLowerCase())) return false;
    }
  } else {
    const trimmed = rawType.replace(/^[\t\n\f\r ]+|[\t\n\f\r ]+$/g, '').toLowerCase();
    if (!JS_MIME_ESSENCES.has(trimmed)) return false;
  }
  if (!isSvg && script.forAttr !== null && script.eventAttr !== null) {
    const forVal = script.forAttr.replace(/^[\t\n\f\r ]+|[\t\n\f\r ]+$/g, '').toLowerCase();
    const eventVal = script.eventAttr.replace(/^[\t\n\f\r ]+|[\t\n\f\r ]+$/g, '').toLowerCase();
    if (forVal !== 'window' || (eventVal !== 'onload' && eventVal !== 'onload()')) return false;
  }
  return true;
}

export async function createHtmlScriptExtractor(chromiumBrowser) {
  const context = await chromiumBrowser.newContext();
  let page, cdp;
  let currentHtml = '';
  try {
    page = await context.newPage();
    await page.route('**/*', route => {
      if (route.request().url() === PARSE_URL) {
        return route.fulfill({
          status: 200,
          headers: {
            'content-type': 'text/html; charset=utf-8',
            'content-security-policy': "default-src 'none'",
          },
          body: currentHtml,
        });
      }
      return route.abort();
    });
    cdp = await context.newCDPSession(page);
  } catch (error) {
    await context.close().catch(() => {});
    throw error;
  }
  return {
    async extract(html) {
      currentHtml = html;
      await page.goto(PARSE_URL, {waitUntil: 'domcontentloaded'});
      const {root} = await cdp.send('DOM.getDocument', {depth: -1, pierce: true});
      const scriptBackendIds = [];
      const walk = node => {
        if (!node) return;
        if (node.nodeType === 1 && node.localName === 'script') {
          scriptBackendIds.push(node.backendNodeId);
        }
        if (node.children) for (const child of node.children) walk(child);
        if (node.shadowRoots) for (const shadowRoot of node.shadowRoots) walk(shadowRoot);
        if (node.contentDocument) walk(node.contentDocument);
      };
      walk(root);
      const scripts = [];
      for (const backendNodeId of scriptBackendIds) {
        const {object} = await cdp.send('DOM.resolveNode', {backendNodeId});
        try {
          const {result} = await cdp.send('Runtime.callFunctionOn', {
            objectId: object.objectId,
            returnByValue: true,
            functionDeclaration: `function() {
              const code = Array.from(this.childNodes)
                .filter(n => n.nodeType === 3 || n.nodeType === 4)
                .map(n => n.data)
                .join('');
              return {
                ns: this.namespaceURI,
                type: this.getAttribute('type'),
                language: this.getAttribute('language'),
                forAttr: this.getAttribute('for'),
                eventAttr: this.getAttribute('event'),
                hasSrc: this.hasAttribute('src'),
                hasSvgHref: this.hasAttribute('href') || this.hasAttributeNS('http://www.w3.org/1999/xlink', 'href'),
                hasNomodule: this.hasAttribute('nomodule'),
                code,
              };
            }`,
          });
          scripts.push(result.value);
        } finally {
          await cdp.send('Runtime.releaseObject', {objectId: object.objectId});
        }
      }
      return scripts;
    },
    async close() {
      const preResults = await Promise.allSettled([
        cdp.detach(),
        page.unrouteAll({behavior: 'ignoreErrors'}),
      ]);
      const closeResults = await Promise.allSettled([context.close()]);
      const failures = [...preResults, ...closeResults]
        .filter(r => r.status === 'rejected')
        .map(r => r.reason);
      if (failures.length === 1) throw failures[0];
      if (failures.length > 1) throw new AggregateError(failures, `script extractor cleanup failures (${failures.length})`);
    },
  };
}

export async function inspectDevHostAst(extractor, html) {
  const scripts = await extractor.extract(html);
  let sawHostSlots = false;
  let sawRouteCheckOpen = false;
  const walk = node => {
    if (!node || typeof node !== 'object') return;
    if (node.type === 'VariableDeclarator' && node.id?.type === 'Identifier' && node.id.name === 'hostSlots') {
      sawHostSlots = true;
    }
    if (node.type === 'AssignmentExpression'
        && node.operator === '='
        && node.left?.type === 'MemberExpression'
        && !node.left.computed
        && node.left.property?.name === 'open'
        && node.left.object?.type === 'MemberExpression'
        && !node.left.object.computed
        && node.left.object.property?.name === 'routeCheck'
        && node.left.object.object?.name === 'r'
        && (node.right?.type === 'ArrowFunctionExpression' || node.right?.type === 'FunctionExpression')) {
      sawRouteCheckOpen = true;
    }
    for (const value of Object.values(node)) {
      if (Array.isArray(value)) value.forEach(walk);
      else if (value && typeof value === 'object' && 'type' in value) walk(value);
    }
  };
  for (const script of scripts) {
    if (!isExecutableInlineScript(script)) continue;
    walk(parseAst(script.code));
  }
  return {sawHostSlots, sawRouteCheckOpen};
}

export async function assertPublicationModeSurface(extractor, html, mode) {
  const {sawHostSlots, sawRouteCheckOpen} = await inspectDevHostAst(extractor, html);
  if (mode === 'development') {
    if (!sawHostSlots || !sawRouteCheckOpen) {
      throw new Error('development publication missing executable development host statements in activation AST');
    }
  } else if (sawHostSlots || sawRouteCheckOpen) {
    throw new Error('release publication unexpectedly contains executable development host statements');
  }
}

export function withinTolerance(actual, expected) {
  return typeof actual === 'number' && Number.isFinite(actual) && Math.abs(actual - expected) <= LAYOUT_TOLERANCE_PX;
}

export function assertNoRuntimeErrors(transcript, mode) {
  if (transcript.pageErrors.length > 0) {
    throw new Error(`${transcript.engine} (${mode}) had page errors: ${transcript.pageErrors.join('; ')}`);
  }
  if (transcript.unhandledRejections.length > 0) {
    throw new Error(`${transcript.engine} (${mode}) had unhandled rejections: ${transcript.unhandledRejections.join('; ')}`);
  }
  if ((transcript.consoleErrors?.length ?? 0) > 0) {
    throw new Error(`${transcript.engine} (${mode}) had console errors: ${transcript.consoleErrors.join('; ')}`);
  }
}

function assertVisibleRoutePanes(panes, expectedActiveHeading, req, label) {
  req(Array.isArray(panes) && panes.length >= 4, `${label} routePanes missing: ${JSON.stringify(panes)}`);
  const leafPanes = panes.filter(p => !p.isShell);
  const shells = panes.filter(p => p.isShell);
  for (const [kind, group] of [['leaf', leafPanes], ['shell', shells]]) {
    const active = group.filter(p => !p.inert && p.visibility === 'visible');
    const activeHeadings = active.map(p => p.visibleHeading);
    req(JSON.stringify(activeHeadings) === JSON.stringify([expectedActiveHeading]),
      `${label} active ${kind} routePane headings ${JSON.stringify(activeHeadings)}, expected [${expectedActiveHeading}]`);
    const covered = group.filter(p => p.inert);
    req(covered.length >= 1 && covered.every(p => p.visibility === 'hidden' && p.visibleHeading === null),
      `${label} covered ${kind} routePanes invalid: ${JSON.stringify(covered)}`);
    req(active.length + covered.length === group.length, `${label} ${kind} routePane state mismatch: ${JSON.stringify(group)}`);
  }
}

function assertHomeCards(step, req, label) {
  req(withinTolerance(step.boxes.main?.x, 0) && withinTolerance(step.boxes.main?.y, 0)
    && withinTolerance(step.boxes.main?.width, 392),
    `${label} main box ${JSON.stringify(step.boxes.main)}`);
  req(withinTolerance(step.boxes.activePane?.x, 16) && withinTolerance(step.boxes.activePane?.y, 68)
    && withinTolerance(step.boxes.activePane?.width, 328),
    `${label} active pane box ${JSON.stringify(step.boxes.activePane)}`);
  req(withinTolerance(step.boxes.cardA?.width, 320) && withinTolerance(step.boxes.cardA?.height, 48)
    && withinTolerance(step.boxes.cardA?.x, 16),
    `${label} card-a box ${JSON.stringify(step.boxes.cardA)}`);
  req(withinTolerance(step.boxes.cardB?.width, 320) && withinTolerance(step.boxes.cardB?.height, 48)
    && withinTolerance(step.boxes.cardB?.x, 16),
    `${label} card-b box ${JSON.stringify(step.boxes.cardB)}`);
  req(withinTolerance(step.boxes.cardGap, 12), `${label} card gap was ${step.boxes.cardGap}`);
}

export function assertExpectedTranscript(transcript, mode) {
  assertNoRuntimeErrors(transcript, mode);
  const byStep = Object.fromEntries(transcript.steps.map(s => [s.step, s]));
  const req = (cond, msg) => { if (!cond) throw new Error(`${transcript.engine} (${mode}): ${msg}`); };

  const initial = byStep.initial;
  req(initial?.pathname === '/', `initial pathname was ${initial?.pathname}`);
  req(initial.panelHomeInert === false && initial.panelOtherInert === true, 'initial tabpanel inert state wrong');
  req(initial.panelOtherVisibility === 'hidden', `initial panel-other visibility was ${initial.panelOtherVisibility}`);
  req(JSON.stringify(initial.visibleHeadings) === JSON.stringify(['home-heading']), `initial visible headings ${JSON.stringify(initial.visibleHeadings)}`);
  req(initial.openDetailVisible === true, 'initial open-detail button must be visible');
  assertVisibleRoutePanes(initial.routePanes, 'home-heading', req, 'initial');
  assertHomeCards(initial, req, 'initial');

  const typed = byStep['typed-and-toggled'];
  req(typed.draftValue === 'exact-parity' && typed.draftMirror === 'Draft: exact-parity', `typed draft mismatch: ${typed.draftValue} / ${typed.draftMirror}`);
  req(typed.selectionStart === 12 && typed.selectionEnd === 12, `typed selection mismatch: ${typed.selectionStart}:${typed.selectionEnd}`);
  req(typed.acceptChecked === 'true' && typed.acceptText === 'Accepted', `typed toggle mismatch: ${typed.acceptChecked} / ${typed.acceptText}`);
  req(typed.activeTestId === 'accept-toggle', `typed-and-toggled focus was ${typed.activeTestId}, expected accept-toggle`);
  req(typed.activeKeyboardReachable === true, 'typed-and-toggled active control accept-toggle must be sequentially keyboard reachable');

  const open = byStep['dialog-open'];
  req(open.dialogOpen === true && open.dialogModal === true, `dialog not modal open: ${open.dialogOpen}/${open.dialogModal}`);
  req(open.dialogCount === 'Dialog opens: 1', `dialog count was ${open.dialogCount}`);
  req(open.activeTestId === 'close-dialog', `dialog-open focus was ${open.activeTestId}, expected close-dialog`);
  req(open.activeKeyboardReachable === true, 'dialog-open active control close-dialog must be sequentially keyboard reachable');
  req(open.visibleHeadings.includes('dialog-heading'), `dialog-open headings missing dialog-heading: ${JSON.stringify(open.visibleHeadings)}`);

  const closed = byStep['dialog-dismissed'];
  req(closed.dialogOpen === false && closed.dialogModal === false, 'dialog stayed open after Escape');
  req(closed.activeTestId === 'open-dialog', `Escape dismissal focus was ${closed.activeTestId}, expected open-dialog`);
  req(closed.activeKeyboardReachable === true, 'dialog-dismissed focus control must be sequentially keyboard reachable');
  req(JSON.stringify(closed.visibleHeadings) === JSON.stringify(['home-heading']), `dialog-dismissed headings ${JSON.stringify(closed.visibleHeadings)}`);

  const detail = byStep['pushed-detail'];
  req(detail.pathname === '/detail' && detail.historyDelta === 1, `detail pathname/history ${detail.pathname}/${detail.historyDelta}`);
  req(detail.detailDraft === 'Detail draft: exact-parity', `detail draft was ${detail.detailDraft}`);
  req(JSON.stringify(detail.visibleHeadings) === JSON.stringify(['detail-heading']), `detail visible headings ${JSON.stringify(detail.visibleHeadings)}`);
  assertVisibleRoutePanes(detail.routePanes, 'detail-heading', req, 'pushed-detail');
  req(withinTolerance(detail.boxes.activePane?.x, 16) && withinTolerance(detail.boxes.activePane?.width, 328),
    `detail active pane box ${JSON.stringify(detail.boxes.activePane)}`);
  req(withinTolerance(detail.boxes.detailCard?.width, 320) && withinTolerance(detail.boxes.detailCard?.height, 64)
    && withinTolerance(detail.boxes.detailCard?.x, 16),
    `detail card box ${JSON.stringify(detail.boxes.detailCard)}`);

  const back = byStep['back-home'];
  req(back.pathname === '/', `back pathname was ${back.pathname}`);
  req(back.activeTestId === 'open-detail', `back focus was ${back.activeTestId}, expected open-detail`);
  req(back.activeKeyboardReachable === true, 'back-home focus control must be sequentially keyboard reachable');
  req(back.openDetailVisible === true, 'back-home open-detail button must be visible');
  req(back.draftValue === 'exact-parity' && back.acceptChecked === 'true', 'back lost form state');
  req(JSON.stringify(back.visibleHeadings) === JSON.stringify(['home-heading']), `back visible headings ${JSON.stringify(back.visibleHeadings)}`);
  assertVisibleRoutePanes(back.routePanes, 'home-heading', req, 'back-home');
  assertHomeCards(back, req, 'back-home');

  const other = byStep['switched-other'];
  req(other.pathname === '/other' && other.historyDelta === 1 && other.tabOtherSelected === 'true', `other tab state ${other.pathname}/${other.historyDelta}/${other.tabOtherSelected}`);
  req(other.activeKeyboardReachable === true, 'switched-other focus control must be sequentially keyboard reachable');
  req(other.panelHomeInert === true && other.panelHomeVisibility === 'hidden', `other panel-home covering ${other.panelHomeInert}/${other.panelHomeVisibility}`);
  req(other.otherStatus === 'Other status: Accepted', `other status was ${other.otherStatus}`);
  req(JSON.stringify(other.visibleHeadings) === JSON.stringify(['other-heading']), `other visible headings ${JSON.stringify(other.visibleHeadings)}`);
  assertVisibleRoutePanes(other.routePanes, 'other-heading', req, 'switched-other');
  req(withinTolerance(other.boxes.activePane?.x, 16) && withinTolerance(other.boxes.activePane?.width, 328),
    `other active pane box ${JSON.stringify(other.boxes.activePane)}`);
  req(withinTolerance(other.boxes.otherCard?.width, 320) && withinTolerance(other.boxes.otherCard?.height, 56)
    && withinTolerance(other.boxes.otherCard?.x, 16),
    `other card box ${JSON.stringify(other.boxes.otherCard)}`);

  const returnedHome = byStep['returned-home'];
  req(returnedHome.pathname === '/' && returnedHome.historyDelta === 2 && returnedHome.tabHomeSelected === 'true',
    `returned-home state ${returnedHome.pathname}/${returnedHome.historyDelta}/${returnedHome.tabHomeSelected}`);
  req(returnedHome.activeKeyboardReachable === true, 'returned-home focus control must be sequentially keyboard reachable');
  req(returnedHome.openDetailVisible === true, 'returned-home open-detail button must be visible');
  req(returnedHome.panelHomeInert === false && returnedHome.panelOtherInert === true, 'returned-home tabpanel inert state wrong');
  req(returnedHome.draftValue === 'exact-parity' && returnedHome.acceptChecked === 'true', 'returned-home lost form state');
  req(JSON.stringify(returnedHome.visibleHeadings) === JSON.stringify(['home-heading']), `returned-home visible headings ${JSON.stringify(returnedHome.visibleHeadings)}`);
  assertVisibleRoutePanes(returnedHome.routePanes, 'home-heading', req, 'returned-home');
  assertHomeCards(returnedHome, req, 'returned-home');

  const returned = byStep['returned-other'];
  req(returned.pathname === '/other' && returned.historyDelta === 2 && returned.tabOtherSelected === 'true', `returned state ${returned.pathname}/${returned.historyDelta}/${returned.tabOtherSelected}`);
  req(returned.activeTestId === 'tab-home', `returned /other focus was ${returned.activeTestId}, expected tab-home`);
  req(returned.activeKeyboardReachable === true, 'returned-other focus control must be sequentially keyboard reachable');
  req(returned.otherStatus === 'Other status: Accepted', `returned status was ${returned.otherStatus}`);
  req(JSON.stringify(returned.visibleHeadings) === JSON.stringify(['other-heading']), `returned visible headings ${JSON.stringify(returned.visibleHeadings)}`);
  assertVisibleRoutePanes(returned.routePanes, 'other-heading', req, 'returned-other');
}

function numbersDiffer(a, b) {
  return typeof a !== 'number' || typeof b !== 'number'
    || !Number.isFinite(a) || !Number.isFinite(b)
    || Math.abs(a - b) > LAYOUT_TOLERANCE_PX;
}

function compareBoxes(a, b, step, mode, diffs) {
  for (const key of ['main', 'activePane', 'cardA', 'cardB', 'detailCard', 'otherCard']) {
    const ba = a[key], bb = b[key];
    if ((ba == null) !== (bb == null)) {
      diffs.push(`${step}.boxes.${key}: chromium=${JSON.stringify(ba)} peer=${JSON.stringify(bb)} (${mode})`);
      continue;
    }
    if (ba == null) continue;
    for (const dim of ['x', 'y', 'width', 'height']) {
      if (numbersDiffer(ba[dim], bb[dim])) {
        diffs.push(`${step}.boxes.${key}.${dim}: chromium=${ba[dim]} peer=${bb[dim]} (${mode})`);
      }
    }
  }
  if ((a.cardGap == null) !== (b.cardGap == null) ||
      (a.cardGap != null && numbersDiffer(a.cardGap, b.cardGap))) {
    diffs.push(`${step}.boxes.cardGap: chromium=${a.cardGap} peer=${b.cardGap} (${mode})`);
  }
}

function peerUserAgentMatches(engine, userAgent) {
  if (typeof userAgent !== 'string' || /\b(?:Headless)?Chrome\//.test(userAgent)) return false;
  if (engine === 'firefox') return /\bFirefox\//.test(userAgent);
  if (engine === 'webkit') return /\bAppleWebKit\//.test(userAgent);
  return false;
}

export function compareBrowserTranscripts(chrome, peer, mode) {
  if (!/\b(?:Headless)?Chrome\//.test(chrome.userAgent)) {
    throw new Error(`chromium engine userAgent did not identify Chromium: ${chrome.userAgent}`);
  }
  if (!peerUserAgentMatches(peer.engine, peer.userAgent)) {
    throw new Error(`peer engine (${peer.engine}) userAgent did not match expected non-Chromium engine: ${peer.userAgent}`);
  }
  const diffs = [];
  if (chrome.pageErrors.length !== peer.pageErrors.length || chrome.pageErrors.length > 0) {
    diffs.push(`pageErrors: chromium=${JSON.stringify(chrome.pageErrors)} peer=${JSON.stringify(peer.pageErrors)} (${mode})`);
  }
  if (chrome.unhandledRejections.length !== peer.unhandledRejections.length || chrome.unhandledRejections.length > 0) {
    diffs.push(`unhandledRejections: chromium=${JSON.stringify(chrome.unhandledRejections)} peer=${JSON.stringify(peer.unhandledRejections)} (${mode})`);
  }
  if ((chrome.consoleErrors?.length ?? 0) !== (peer.consoleErrors?.length ?? 0) || (chrome.consoleErrors?.length ?? 0) > 0) {
    diffs.push(`consoleErrors: chromium=${JSON.stringify(chrome.consoleErrors ?? [])} peer=${JSON.stringify(peer.consoleErrors ?? [])} (${mode})`);
  }
  if (chrome.steps.length !== peer.steps.length) {
    diffs.push(`stepCount: chromium=${chrome.steps.length} peer=${peer.steps.length} (${mode})`);
  }
  const exactFields = [
    'pathname', 'historyDelta', 'activeTestId', 'activeKeyboardReachable', 'openDetailVisible',
    'tabHomeSelected', 'tabOtherSelected',
    'panelHomeInert', 'panelOtherInert', 'panelHomeVisibility', 'panelOtherVisibility',
    'visibleHeadings', 'draftValue', 'selectionStart', 'selectionEnd', 'draftMirror',
    'detailDraft', 'acceptChecked', 'acceptText', 'otherStatus', 'dialogCount',
    'dialogOpen', 'dialogModal', 'routePanes',
  ];
  const count = Math.min(chrome.steps.length, peer.steps.length);
  for (let i = 0; i < count; i++) {
    const cs = chrome.steps[i], ps = peer.steps[i];
    if (cs.step !== ps.step) {
      diffs.push(`step[${i}].name: chromium=${cs.step} peer=${ps.step} (${mode})`);
      continue;
    }
    for (const field of exactFields) {
      const cv = JSON.stringify(cs[field]), pv = JSON.stringify(ps[field]);
      if (cv !== pv) {
        diffs.push(`${cs.step}.${field}: chromium=${cv} peer=${pv} (${mode})`);
      }
    }
    compareBoxes(cs.boxes, ps.boxes, cs.step, mode, diffs);
  }
  if (diffs.length > 0) {
    throw new Error(`cross-browser divergence: chromium diverged from peer (${peer.engine}, ${mode}): ${diffs.join('; ')}`);
  }
}

export function captureError(fn) {
  try {
    fn();
  } catch (error) {
    return error.message;
  }
  return '';
}

export async function captureAsyncError(fn) {
  try {
    await fn();
  } catch (error) {
    return error.message;
  }
  return '';
}
