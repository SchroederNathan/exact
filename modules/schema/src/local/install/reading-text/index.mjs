const hex = '#(?:[a-f0-9]{3,4}|[a-f0-9]{6}|[a-f0-9]{8})';
const readingColor = new RegExp(String.raw`^(?:${hex}|light-dark\(\s*${hex}\s*,\s*${hex}\s*\))$`);

const graphemes = new Intl.Segmenter(undefined, { granularity: 'grapheme' });

function ordered({ id, base, spans }, offset, edges) {
  if (!edges.has(offset + base.length)) {
    throw Error(`Run "${id}" ends inside a character. Keep the whole character in one run`);
  }
  let last = 0;
  return [...spans].sort((a, b) => a.start - b.start).map(span => {
    const { start, end } = span;
    if (!Number.isInteger(start) || !Number.isInteger(end) || start < last || end <= start ||
        end > base.length || !edges.has(offset + start) || !edges.has(offset + end)) {
      throw Error(`Span "${span.id}" of run "${id}" covers ${start} to ${end}. Give each span whole characters of the base, in UTF-16 offsets, without overlap`);
    }
    last = end;
    return span;
  });
}

class ReadingText {
  constructor({ element, props, events }) {
    this.document = element.ownerDocument;
    this.events = events;
    this.root = this.document.createElement('p');
    this.setProps(props);
    element.append(this.root);
  }

  setProps({ runs, revealed, hiddenSpans, placeholder, highlighted, highlightColor, scale = 0.5, singleLine = false,
    lang, fontFamily, fontSize, color: ink }) {
    if (!(scale > 0 && scale <= 1)) throw Error('Give scale a number above 0 and up to 1');
    const color = highlightColor ?? 'color-mix(in srgb, var(--exact-accent, AccentColor) 25%, transparent)';
    const fill = `linear-gradient(${color} 0 0)`;
    // `inherit` passes the first check alone, and `red, blue` the second.
    if (!CSS.supports('color', color) || !CSS.supports('background', fill)) throw Error('Give highlightColor a CSS color');
    fontSize = fontSize?.trim();
    const scaled = /^-exact-scaled\(\s*([\d.]+px)\s*,\s*-exact-(?:large-title|title[123]|headline|subheadline|body|callout|footnote|caption[12])\s*\)$/i.exec(fontSize);
    const size = scaled?.[1] ?? fontSize;
    if (size != null && (!/^(?:\d*\.)?\d+px$/i.test(size) || !(parseFloat(size) > 0) || !Number.isFinite(parseFloat(size)) || !CSS.supports('font-size', size))) {
      throw Error('Use a positive px font-size or -exact-scaled(21px, -exact-headline).');
    }
    const wide = /^(inherit|initial|revert|revert-layer|unset)$/i;
    const role = ink?.trim().toLowerCase();
    const foreground = role === '-exact-secondary-label' ? 'light-dark(#3c3c4399, #ebebf599)'
      : role === '-exact-label' ? 'CanvasText' : ink;
    if (role != null && role !== '-exact-label' && role !== '-exact-secondary-label' && !readingColor.test(role)) {
      throw Error('Give color a label role, a hex color or light-dark() with two hex colors.');
    }
    if (fontFamily != null) {
      const generic = /^(serif|sans-serif|monospace|system-ui|cursive|fantasy|ui-serif|ui-sans-serif|ui-monospace|ui-rounded|emoji|math|fangsong)$/i;
      const names = fontFamily.split(',').map(name => name.replace(/^[\s'"]+|[\s'"]+$/g, '')).filter(Boolean);
      const invalid = names.find(name => wide.test(name) || generic.test(name));
      if (invalid || !names.length) throw Error(`Give font-family installed font names. Received ${fontFamily}.`);
      fontFamily = names.map(name => JSON.stringify(name)).join(', ');
    }
    // Replacing the text would drop the selection, so a reveal or a highlight only changes how it looks.
    const text = JSON.stringify(runs);
    if (this.text !== text || this.singleLine !== singleLine) {
      const readings = [], bases = [];
      const sentence = runs.map(run => run.base).join('');
      const edges = new Set([sentence.length]);
      for (const { index } of graphemes.segment(sentence)) edges.add(index);
      let offset = 0;
      const nodes = runs.flatMap(run => {
        const spans = ordered(run, offset, edges);
        offset += run.base.length;
        return this.run(run, spans, readings, bases, singleLine);
      });
      this.singleLine = singleLine;
      this.root.style.cssText = singleLine
        ? 'margin:0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;pointer-events:none;-webkit-user-select:none;user-select:none'
        : 'margin:0;-webkit-user-select:text;user-select:text';
      this.root.toggleAttribute('inert', singleLine);
      this.root.replaceChildren(...nodes);
      this.readings = readings;
      this.bases = bases;
      this.text = text;
    }
    if (lang == null) this.root.removeAttribute('lang');
    else this.root.lang = lang;
    this.root.style.fontFamily = fontFamily ?? '';
    this.root.style.fontSize = size ?? '';
    this.root.style.color = foreground ?? '';
    for (const [id, rt] of this.readings) {
      rt.style.fontSize = scale + 'em';
      // A hidden box keeps its place in the line and leaves the accessibility tree.
      rt.style.visibility = revealed.includes(id) ? 'visible' : 'hidden';
    }
    const hidden = hiddenSpans && new Set(hiddenSpans);
    for (const [id, base, isSpan] of this.bases) {
      const blank = isSpan && hidden?.has(id);
      if (isSpan && (blank || base.firstElementChild)) {
        this.mask(base, blank ? placeholder || '□' : '');
      }
      // An inline box is taller than its characters and reaches into the reading.
      const mark = highlighted?.includes(id) ? fill + ' center / 100% 1em no-repeat' : '';
      const line = blank ? 'linear-gradient(currentColor 0 0) center bottom / calc(100% - 2px) 1px no-repeat' : '';
      base.style.background = line && mark ? line + ', ' + mark : line || mark;
    }
  }

  mask(part, placeholder) {
    if (!part.firstElementChild) {
      const measure = this.document.createElement('span');
      measure.append(part.firstChild);
      const label = this.document.createElement('span');
      // A label inside ruby would share the space between base characters.
      // Elsewhere an absolute box can suppress a break between adjacent words.
      label.style.cssText = 'pointer-events:none;font-size:0;opacity:0;-webkit-user-select:text;user-select:text';
      if (part.closest('ruby')) label.style.position = 'absolute';
      part.append(measure, label);
    }
    const [measure, label] = part.children;
    if (label.textContent === placeholder) return;
    // Only the label can be selected. A tap on the blank still activates the span.
    part.style.webkitUserSelect = part.style.userSelect = placeholder ? 'none' : '';
    measure.style.cssText = placeholder ? 'visibility:hidden;-webkit-user-select:none;user-select:none' : '';
    if (placeholder) measure.setAttribute('aria-hidden', 'true');
    else measure.removeAttribute('aria-hidden');
    label.textContent = placeholder;
  }

  run(run, spans, readings, bases, singleLine) {
    const { id, base, reading } = run;
    const text = this.document.createElement('span');
    bases.push([id, text]);
    let at = 0;
    for (const span of spans) {
      const part = this.part(span.id, base.slice(span.start, span.end), singleLine);
      bases.push([span.id, part, true]);
      text.append(base.slice(at, span.start), part);
      at = span.end;
    }
    text.append(base.slice(at));
    if (!reading) return text;
    const node = this.document.createElement('ruby');
    const rt = this.document.createElement('rt');
    rt.textContent = reading;
    // A selection and its copy hold the base text alone.
    rt.style.cssText = '-webkit-user-select:none;user-select:none';
    node.append(text, rt);
    readings.push([id, rt]);
    if (!singleLine) {
      // A positioned label at the end can suppress the break after ruby.
      // Leave the base inline so a long phrase can still wrap.
      return at === base.length && at > 0 ? [node, this.document.createElement('wbr')] : node;
    }
    // Ellipsis discards the base and its reading together.
    const unit = this.document.createElement('span');
    unit.style.display = 'inline-block';
    unit.append(node);
    return unit;
  }

  /** A `button` element would cut the selection, so this is text with the role of one. */
  part(id, text, singleLine) {
    const part = this.document.createElement('span');
    part.textContent = text;
    if (singleLine) return part;
    part.setAttribute('role', 'button');
    part.tabIndex = 0;
    part.style.cursor = 'pointer';
    const selected = () => {
      const selection = this.document.getSelection();
      if (selection.isCollapsed || !selection.containsNode(part, true)) return [];
      return [selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset];
    };
    let before = [];
    part.onmousedown = () => {
      before = selected();
      // Chrome starts no selection when the press moves the focus here from the text that holds the caret.
      part.removeAttribute('tabindex');
      setTimeout(() => { part.tabIndex = 0; });
    };
    part.onclick = () => {
      // The click that ends a drag or a double click has selected text. A click in an older selection has not.
      const now = selected();
      if (now.every((end, i) => end === before[i])) this.events.emit('activated', id);
      before = now;
    };
    part.onkeydown = event => {
      if (event.key !== 'Enter' && event.key !== ' ') return;
      event.preventDefault();
      if (!event.repeat) this.events.emit('activated', id);
    };
    return part;
  }

  destroy() {
    this.root.remove();
  }
}

export const roster = { 'reading-text': { view: ReadingText } };
