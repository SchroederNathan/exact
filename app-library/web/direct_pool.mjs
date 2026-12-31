// Multi-language WebAssembly direct-function coordinator (LLP 1279 D1, D4, D6).
// Loaded only when an app exports direct functions from more than one compiled language on the web
// so single-language apps pay zero extra bytes (P9).

import { openDirect } from './direct.mjs';

/**
 * Coordinates multiple direct-exporting Wasm modules in one multi-language app so a single
 * `table.<Record>(rows)` handle or returned table can cross between compiled languages.
 */
export function openDirectPool(entries) {
  const directs = entries.map(([mod, imports]) => openDirect(mod, imports));
  const metaOf = new WeakMap();
  let closed = false;

  function mirrorFor(targetIdx, handle) {
    const meta = metaOf.get(handle);
    if (!meta || meta.owner === targetIdx) return handle;
    const n = handle.length;
    const rows = new Array(n);
    for (let i = 0; i < n; i++) rows[i] = handle.get(i);
    return directs[targetIdx].makeTable(
      meta.sLo,
      meta.sHi,
      meta.stride,
      meta.hasNull,
      meta.cols,
      rows,
    );
  }

  return {
    makeTable(sLo, sHi, stride, hasNull, cols, rows) {
      if (closed) throw new Error('the library closed');
      const colsCopy = cols.map((c) => c.slice());
      const handle = directs[0].makeTable(sLo, sHi, stride, hasNull, colsCopy, rows);
      metaOf.set(handle, { owner: 0, sLo, sHi, stride, hasNull, cols: colsCopy });
      return handle;
    },

    bind(modIndex, name, params, ret) {
      const target = directs[modIndex];
      const inner = target.bind(name, params, ret);
      const tableIndices = [];
      for (let i = 0; i < params.length; i++) {
        if (params[i][0] === 'T') tableIndices.push(i);
      }
      const returnsTable = ret && typeof ret === 'object' && ret.kind === 'T';
      if (tableIndices.length === 0 && !returnsTable) return inner;
      const retCols = returnsTable ? ret.cols.map((c) => c.slice()) : null;
      return (...jsArgs) => {
        if (closed) throw new Error('the library closed');
        let args = jsArgs;
        if (tableIndices.length > 0) {
          args = jsArgs.slice();
          for (let k = 0; k < tableIndices.length; k++) {
            const i = tableIndices[k];
            const v = args[i];
            if (v && typeof v === 'object') {
              args[i] = mirrorFor(modIndex, v);
            }
          }
        }
        const out = inner(...args);
        if (returnsTable && out && typeof out === 'object') {
          metaOf.set(out, {
            owner: modIndex,
            sLo: ret.sLo,
            sHi: ret.sHi,
            stride: ret.stride,
            hasNull: ret.hasNull,
            cols: retCols,
          });
        }
        return out;
      };
    },

    close() {
      if (closed) return;
      closed = true;
      for (const d of directs) d.close();
    },
  };
}
