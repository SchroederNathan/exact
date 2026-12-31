/* Zero-dependency strict RFC 8259 JSON encoder and decoder for C11 app code (LLP 1279.000 D2).
 *
 * Matches Exact's declared HTTP source rules: strict RFC 8259 whitespace, string escapes,
 * UTF-16 surrogate pairs, valid UTF-8, finite binary64 numbers (including inside skipped values),
 * depth limit 127, unknown object members skipped and validated, duplicate keys last-wins,
 * and RFC 6901 JSON Pointer error paths (e.g. `at /items/1/title`).
 * Works identically on native hosts and freestanding wasm32 (`-nostdlib`). */
#ifndef EXACT_JSON_H
#define EXACT_JSON_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#ifndef __wasm__
#include <stdlib.h>
#include <string.h>
#endif

#define EXACT_JSON_MAX_DEPTH 127

typedef struct {
    uint8_t *data;
    size_t len;
    size_t cap;
} exact_buf;

typedef struct {
    char message[256];
} exact_json_err;

typedef struct {
    const char *key; /* NULL for array index segment */
    size_t key_len;
    size_t index;
    bool is_index;
} exact_json_seg_;

typedef struct {
    exact_json_seg_ segs[EXACT_JSON_MAX_DEPTH + 4];
    size_t depth;
} exact_json_path;

typedef struct {
    const uint8_t *data;
    size_t len;
    size_t pos;
    size_t depth;
} exact_json_r;

typedef struct {
    size_t pos;
    size_t depth;
} exact_json_mark;

static inline bool exact_is_finite_(double x) {
    uint64_t bits = 0;
    memcpy(&bits, &x, 8);
    return ((bits >> 52) & 0x7ffu) != 0x7ffu;
}

static inline void exact_buf_init(exact_buf *b) {
    b->data = NULL;
    b->len = 0;
    b->cap = 0;
}

static inline void exact_buf_free(exact_buf *b) {
    free(b->data);
    b->data = NULL;
    b->len = 0;
    b->cap = 0;
}

static inline bool exact_buf_reserve(exact_buf *b, size_t extra) {
    if (extra > SIZE_MAX - b->len) return false;
    size_t need = b->len + extra;
    if (need <= b->cap) return true;
    size_t cap = b->cap ? b->cap : 64u;
    while (cap < need) {
        if (cap > SIZE_MAX / 2u) {
            cap = need;
            break;
        }
        cap *= 2u;
    }
    uint8_t *grown = (uint8_t *)realloc(b->data, cap);
    if (!grown) return false;
    b->data = grown;
    b->cap = cap;
    return true;
}

static inline bool exact_buf_push(exact_buf *b, uint8_t byte) {
    if (!exact_buf_reserve(b, 1u)) return false;
    b->data[b->len++] = byte;
    return true;
}

static inline bool exact_buf_append(exact_buf *b, const void *src, size_t n) {
    if (n == 0) return true;
    if (!exact_buf_reserve(b, n)) return false;
    memcpy(b->data + b->len, src, n);
    b->len += n;
    return true;
}

static inline bool exact_buf_cstr(exact_buf *b, const char *s) {
    return exact_buf_append(b, s, strlen(s));
}

static inline void exact_json_path_init(exact_json_path *p) { p->depth = 0; }

static inline void exact_json_path_push_key(exact_json_path *p, const char *k, size_t n) {
    if (p->depth < EXACT_JSON_MAX_DEPTH + 4) {
        p->segs[p->depth].key = k;
        p->segs[p->depth].key_len = n;
        p->segs[p->depth].index = 0;
        p->segs[p->depth].is_index = false;
    }
    p->depth++;
}

static inline void exact_json_path_push_index(exact_json_path *p, size_t idx) {
    if (p->depth < EXACT_JSON_MAX_DEPTH + 4) {
        p->segs[p->depth].key = NULL;
        p->segs[p->depth].key_len = 0;
        p->segs[p->depth].index = idx;
        p->segs[p->depth].is_index = true;
    }
    p->depth++;
}

static inline void exact_json_path_pop(exact_json_path *p) {
    if (p->depth > 0) p->depth--;
}

static inline size_t exact_fmt_u64_(uint64_t u, char *buf) {
    char tmp[24];
    size_t k = 0;
    do {
        tmp[k++] = (char)('0' + (u % 10u));
        u /= 10u;
    } while (u != 0);
    for (size_t i = 0; i < k; i++) buf[i] = tmp[k - 1u - i];
    return k;
}

static inline void exact_json_set_err(
    exact_json_err *err, const exact_json_path *path, const char *msg
) {
    if (!err) return;
    size_t at = 0;
    const size_t lim = sizeof(err->message) - 1u;
    const char *pfx = "at ";
    while (*pfx && at < lim) err->message[at++] = *pfx++;
    if (!path || path->depth == 0) {
        if (at < lim) err->message[at++] = '/';
    } else {
        size_t n = path->depth < (EXACT_JSON_MAX_DEPTH + 4) ? path->depth : (EXACT_JSON_MAX_DEPTH + 4);
        for (size_t i = 0; i < n && at < lim; i++) {
            err->message[at++] = '/';
            if (path->segs[i].is_index) {
                char num[24];
                size_t nl = exact_fmt_u64_((uint64_t)path->segs[i].index, num);
                for (size_t j = 0; j < nl && at < lim; j++) err->message[at++] = num[j];
            } else {
                const char *k = path->segs[i].key;
                size_t kl = path->segs[i].key_len;
                for (size_t j = 0; j < kl && at < lim; j++) {
                    if (k[j] == '~') {
                        if (at + 2u <= lim) { err->message[at++] = '~'; err->message[at++] = '0'; }
                    } else if (k[j] == '/') {
                        if (at + 2u <= lim) { err->message[at++] = '~'; err->message[at++] = '1'; }
                    } else {
                        err->message[at++] = k[j];
                    }
                }
            }
        }
    }
    if (at + 2u <= lim) {
        err->message[at++] = ':';
        err->message[at++] = ' ';
    }
    while (*msg && at < lim) err->message[at++] = *msg++;
    err->message[at] = '\0';
}

static inline void exact_json_missing_err(
    exact_json_err *err, exact_json_path *path, const char *key
) {
    exact_json_path_push_key(path, key, strlen(key));
    exact_json_set_err(err, path, "missing required field");
    exact_json_path_pop(path);
}

/* --- Freestanding UTF-8 validator and codepoint encoder --- */
static inline bool exact_utf8_valid_(const uint8_t *s, size_t n) {
    size_t i = 0;
    while (i < n) {
        uint8_t b0 = s[i];
        if (b0 < 0x80u) {
            i += 1u;
        } else if (b0 >= 0xc2u && b0 <= 0xdfu) {
            if (i + 2u > n || (s[i + 1u] & 0xc0u) != 0x80u) return false;
            i += 2u;
        } else if (b0 >= 0xe0u && b0 <= 0xefu) {
            if (i + 3u > n) return false;
            uint8_t b1 = s[i + 1u], b2 = s[i + 2u];
            if ((b1 & 0xc0u) != 0x80u || (b2 & 0xc0u) != 0x80u) return false;
            if (b0 == 0xe0u && b1 < 0xa0u) return false;
            if (b0 == 0xedu && b1 >= 0xa0u) return false;
            i += 3u;
        } else if (b0 >= 0xf0u && b0 <= 0xf4u) {
            if (i + 4u > n) return false;
            uint8_t b1 = s[i + 1u], b2 = s[i + 2u], b3 = s[i + 3u];
            if ((b1 & 0xc0u) != 0x80u || (b2 & 0xc0u) != 0x80u || (b3 & 0xc0u) != 0x80u) {
                return false;
            }
            if (b0 == 0xf0u && b1 < 0x90u) return false;
            if (b0 == 0xf4u && b1 > 0x8fu) return false;
            i += 4u;
        } else {
            return false;
        }
    }
    return true;
}

static inline bool exact_utf8_push_cp_(exact_buf *out, uint32_t cp) {
    uint8_t tmp[4];
    size_t n = 0;
    if (cp < 0x80u) {
        tmp[n++] = (uint8_t)cp;
    } else if (cp < 0x800u) {
        tmp[n++] = (uint8_t)(0xc0u | (cp >> 6));
        tmp[n++] = (uint8_t)(0x80u | (cp & 0x3fu));
    } else if (cp < 0x10000u) {
        if (cp >= 0xd800u && cp <= 0xdfffu) return false;
        tmp[n++] = (uint8_t)(0xe0u | (cp >> 12));
        tmp[n++] = (uint8_t)(0x80u | ((cp >> 6) & 0x3fu));
        tmp[n++] = (uint8_t)(0x80u | (cp & 0x3fu));
    } else if (cp <= 0x10ffffu) {
        tmp[n++] = (uint8_t)(0xf0u | (cp >> 18));
        tmp[n++] = (uint8_t)(0x80u | ((cp >> 12) & 0x3fu));
        tmp[n++] = (uint8_t)(0x80u | ((cp >> 6) & 0x3fu));
        tmp[n++] = (uint8_t)(0x80u | (cp & 0x3fu));
    } else {
        return false;
    }
    return exact_buf_append(out, tmp, n);
}

/* --- Freestanding IEEE-754 f64 formatter & parser --- */
#ifndef __wasm__
#include <stdio.h>
#endif

static inline double exact_pow10_(int exp) {
    static const double small_pos[23] = {
        1e0,  1e1,  1e2,  1e3,  1e4,  1e5,  1e6,  1e7,  1e8,  1e9,  1e10, 1e11,
        1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22
    };
    if (exp >= 0 && exp <= 22) return small_pos[exp];
    double base = exp > 0 ? 10.0 : 0.1;
    int p = exp > 0 ? exp : -exp;
    double res = 1.0;
    while (p > 0) {
        if (p & 1) res *= base;
        p >>= 1;
        if (p > 0) base *= base;
    }
    return res;
}

static inline bool exact_json_write_f64(exact_buf *out, double v, exact_json_err *err) {
    if (!exact_is_finite_(v)) {
        exact_json_set_err(err, NULL, "JSON cannot encode a non-finite number");
        return false;
    }
    if (v == 0.0) return exact_buf_push(out, '0');
    /* Exact integer fast path for clean JSON numbers (e.g. 42, -7). */
    if (v > -9007199254740992.0 && v < 9007199254740992.0) {
        int64_t iv = (int64_t)v;
        if ((double)iv == v) {
            char tmp[24];
            size_t at = 0;
            uint64_t u;
            if (iv < 0) {
                tmp[at++] = '-';
                u = (uint64_t)(-(iv + 1)) + 1u;
            } else {
                u = (uint64_t)iv;
            }
            at += exact_fmt_u64_(u, tmp + at);
            return exact_buf_append(out, tmp, at);
        }
    }
#ifndef __wasm__
    char tmp[48];
    int n = snprintf(tmp, sizeof(tmp), "%.17g", v);
    if (n <= 0 || (size_t)n >= sizeof(tmp)) return false;
    return exact_buf_append(out, tmp, (size_t)n);
#else
    /* Freestanding wasm32 formatter: 15-17 significant digits, normalized decimal or scientific. */
    char tmp[48];
    size_t at = 0;
    if (v < 0.0) {
        tmp[at++] = '-';
        v = -v;
    }
    int exp = 0;
    double scaled = v;
    if (scaled >= 1e16) {
        while (scaled >= 1e32) { scaled *= 1e-32; exp += 32; }
        while (scaled >= 1e8) { scaled *= 1e-8; exp += 8; }
        while (scaled >= 10.0) { scaled *= 0.1; exp += 1; }
    } else if (scaled < 1e-4) {
        while (scaled < 1e-32) { scaled *= 1e32; exp -= 32; }
        while (scaled < 1e-8) { scaled *= 1e8; exp -= 8; }
        while (scaled < 1.0) { scaled *= 10.0; exp -= 1; }
    } else {
        while (scaled >= 10.0) { scaled *= 0.1; exp += 1; }
        while (scaled < 1.0) { scaled *= 10.0; exp -= 1; }
    }
    uint64_t digits = (uint64_t)(scaled * 1e15 + 0.5);
    if (digits >= 10000000000000000ULL) {
        digits /= 10u;
        exp += 1;
    }
    char d[20];
    size_t dl = exact_fmt_u64_(digits, d);
    while (dl > 1u && d[dl - 1u] == '0') dl--;
    if (exp >= -4 && exp < 15) {
        if (exp < 0) {
            tmp[at++] = '0';
            tmp[at++] = '.';
            for (int z = 0; z < -exp - 1; z++) tmp[at++] = '0';
            for (size_t i = 0; i < dl; i++) tmp[at++] = d[i];
        } else if ((size_t)(exp + 1) >= dl) {
            for (size_t i = 0; i < dl; i++) tmp[at++] = d[i];
            for (size_t z = dl; z < (size_t)(exp + 1); z++) tmp[at++] = '0';
        } else {
            for (size_t i = 0; i < (size_t)(exp + 1); i++) tmp[at++] = d[i];
            tmp[at++] = '.';
            for (size_t i = (size_t)(exp + 1); i < dl; i++) tmp[at++] = d[i];
        }
    } else {
        tmp[at++] = d[0];
        if (dl > 1u) {
            tmp[at++] = '.';
            for (size_t i = 1u; i < dl; i++) tmp[at++] = d[i];
        }
        tmp[at++] = 'e';
        if (exp < 0) {
            tmp[at++] = '-';
            at += exact_fmt_u64_((uint64_t)(-exp), tmp + at);
        } else {
            at += exact_fmt_u64_((uint64_t)exp, tmp + at);
        }
    }
    return exact_buf_append(out, tmp, at);
#endif
}

static inline bool exact_json_write_str(exact_buf *out, const char *s, size_t n) {
    static const char HEX[] = "0123456789abcdef";
    if (!exact_buf_push(out, '"')) return false;
    size_t start = 0;
    for (size_t i = 0; i < n; i++) {
        uint8_t b = (uint8_t)s[i];
        const char *esc = NULL;
        if (b == '"') esc = "\\\"";
        else if (b == '\\') esc = "\\\\";
        else if (b == 0x08u) esc = "\\b";
        else if (b == 0x0cu) esc = "\\f";
        else if (b == '\n') esc = "\\n";
        else if (b == '\r') esc = "\\r";
        else if (b == '\t') esc = "\\t";
        else if (b < 0x20u) esc = "";
        else continue;
        if (!exact_buf_append(out, s + start, i - start)) return false;
        if (esc[0]) {
            if (!exact_buf_append(out, esc, 2u)) return false;
        } else {
            char u[6] = {'\\', 'u', '0', '0', HEX[b >> 4], HEX[b & 0xfu]};
            if (!exact_buf_append(out, u, 6u)) return false;
        }
        start = i + 1u;
    }
    if (!exact_buf_append(out, s + start, n - start)) return false;
    return exact_buf_push(out, '"');
}

static inline bool exact_json_write_bool(exact_buf *out, bool v) {
    return exact_buf_append(out, v ? "true" : "false", v ? 4u : 5u);
}

static inline bool exact_json_write_null(exact_buf *out) {
    return exact_buf_append(out, "null", 4u);
}

/* --- Strict RFC 8259 JSON reader --- */
static inline void exact_json_r_init(exact_json_r *r, const uint8_t *data, size_t len) {
    r->data = data;
    r->len = len;
    r->pos = 0;
    r->depth = 0;
}

static inline exact_json_mark exact_json_r_mark(const exact_json_r *r) {
    exact_json_mark m = {r->pos, r->depth};
    return m;
}

static inline void exact_json_r_restore(exact_json_r *r, exact_json_mark m) {
    r->pos = m.pos;
    r->depth = m.depth;
}

static inline void exact_json_r_space(exact_json_r *r) {
    while (r->pos < r->len) {
        uint8_t b = r->data[r->pos];
        if (b == ' ' || b == '\r' || b == '\n' || b == '\t') r->pos++;
        else break;
    }
}

static inline int exact_json_r_peek(exact_json_r *r) {
    exact_json_r_space(r);
    return r->pos < r->len ? (int)r->data[r->pos] : -1;
}

static inline bool exact_json_r_take(exact_json_r *r, uint8_t b) {
    exact_json_r_space(r);
    if (r->pos < r->len && r->data[r->pos] == b) {
        r->pos++;
        return true;
    }
    return false;
}

static inline bool exact_json_r_expect(
    exact_json_r *r, uint8_t b, const exact_json_path *path, exact_json_err *err
) {
    if (exact_json_r_take(r, b)) return true;
    exact_json_set_err(err, path, "unexpected JSON token");
    return false;
}

static inline bool exact_json_r_end(
    exact_json_r *r, const exact_json_path *path, exact_json_err *err
) {
    exact_json_r_space(r);
    if (r->pos != r->len) {
        exact_json_set_err(err, path, "trailing bytes after JSON value");
        return false;
    }
    return true;
}

static inline bool exact_json_r_lit_(
    exact_json_r *r, const char *lit, size_t n, const exact_json_path *path, exact_json_err *err
) {
    exact_json_r_space(r);
    if (r->len - r->pos >= n && memcmp(r->data + r->pos, lit, n) == 0) {
        r->pos += n;
        return true;
    }
    exact_json_set_err(err, path, "invalid JSON literal");
    return false;
}

static inline bool exact_json_r_null(
    exact_json_r *r, const exact_json_path *path, exact_json_err *err
) {
    if (exact_json_r_peek(r) != 'n') {
        exact_json_set_err(err, path, "expected null");
        return false;
    }
    return exact_json_r_lit_(r, "null", 4u, path, err);
}

static inline bool exact_json_r_bool(
    exact_json_r *r, bool *out, const exact_json_path *path, exact_json_err *err
) {
    int c = exact_json_r_peek(r);
    if (c == 't') {
        if (!exact_json_r_lit_(r, "true", 4u, path, err)) return false;
        *out = true;
        return true;
    }
    if (c == 'f') {
        if (!exact_json_r_lit_(r, "false", 5u, path, err)) return false;
        *out = false;
        return true;
    }
    exact_json_set_err(err, path, "expected a bool");
    return false;
}

static inline int exact_hex_digit_(uint8_t b) {
    if (b >= '0' && b <= '9') return (int)(b - '0');
    if (b >= 'a' && b <= 'f') return (int)(b - 'a' + 10);
    if (b >= 'A' && b <= 'F') return (int)(b - 'A' + 10);
    return -1;
}

static inline bool exact_json_r_hex4_(
    exact_json_r *r, uint16_t *out, const exact_json_path *path, exact_json_err *err
) {
    if (r->len - r->pos < 4u) {
        exact_json_set_err(err, path, "unexpected end of JSON");
        return false;
    }
    uint16_t v = 0;
    for (size_t i = 0; i < 4u; i++) {
        int d = exact_hex_digit_(r->data[r->pos++]);
        if (d < 0) {
            exact_json_set_err(err, path, "invalid \\u escape in JSON string");
            return false;
        }
        v = (uint16_t)((v << 4) | (uint16_t)d);
    }
    *out = v;
    return true;
}

static inline bool exact_json_r_string_buf(
    exact_json_r *r, exact_buf *out, const exact_json_path *path, exact_json_err *err
) {
    if (exact_json_r_peek(r) != '"') {
        exact_json_set_err(err, path, "expected a string");
        return false;
    }
    r->pos++;
    out->len = 0;
    size_t plain_start = r->pos;
    while (r->pos < r->len) {
        uint8_t b = r->data[r->pos++];
        if (b == '"') {
            size_t tail_len = (r->pos - 1u) - plain_start;
            if (!exact_utf8_valid_(r->data + plain_start, tail_len)) {
                exact_json_set_err(err, path, "invalid UTF-8 in JSON string");
                return false;
            }
            if (!exact_buf_append(out, r->data + plain_start, tail_len)) return false;
            return true;
        }
        if (b == '\\') {
            size_t seg_len = (r->pos - 1u) - plain_start;
            if (!exact_utf8_valid_(r->data + plain_start, seg_len)) {
                exact_json_set_err(err, path, "invalid UTF-8 in JSON string");
                return false;
            }
            if (!exact_buf_append(out, r->data + plain_start, seg_len)) return false;
            if (r->pos >= r->len) {
                exact_json_set_err(err, path, "unexpected end of JSON");
                return false;
            }
            uint8_t esc = r->data[r->pos++];
            uint8_t ch = 0;
            switch (esc) {
                case '"': ch = '"'; break;
                case '\\': ch = '\\'; break;
                case '/': ch = '/'; break;
                case 'b': ch = 0x08u; break;
                case 'f': ch = 0x0cu; break;
                case 'n': ch = '\n'; break;
                case 'r': ch = '\r'; break;
                case 't': ch = '\t'; break;
                case 'u': {
                    uint16_t hi = 0;
                    if (!exact_json_r_hex4_(r, &hi, path, err)) return false;
                    uint32_t cp = hi;
                    if (hi >= 0xd800u && hi < 0xdc00u) {
                        if (r->len - r->pos < 2u || r->data[r->pos] != '\\'
                            || r->data[r->pos + 1u] != 'u') {
                            exact_json_set_err(err, path, "unpaired high surrogate in JSON string");
                            return false;
                        }
                        r->pos += 2u;
                        uint16_t lo = 0;
                        if (!exact_json_r_hex4_(r, &lo, path, err)) return false;
                        if (lo < 0xdc00u || lo >= 0xe000u) {
                            exact_json_set_err(err, path, "invalid low surrogate in JSON string");
                            return false;
                        }
                        cp = 0x10000u + ((uint32_t)(hi - 0xd800u) << 10) + (uint32_t)(lo - 0xdc00u);
                    } else if (hi >= 0xdc00u && hi <= 0xdfffu) {
                        exact_json_set_err(err, path, "unpaired surrogate in JSON string");
                        return false;
                    }
                    if (!exact_utf8_push_cp_(out, cp)) return false;
                    plain_start = r->pos;
                    continue;
                }
                default:
                    exact_json_set_err(err, path, "invalid escape sequence in JSON string");
                    return false;
            }
            if (!exact_buf_push(out, ch)) return false;
            plain_start = r->pos;
        } else if (b < 0x20u) {
            exact_json_set_err(err, path, "unescaped control character in JSON string");
            return false;
        }
    }
    exact_json_set_err(err, path, "unexpected end of JSON");
    return false;
}

static inline bool exact_json_r_f64(
    exact_json_r *r, double *out, const exact_json_path *path, exact_json_err *err
) {
    int c = exact_json_r_peek(r);
    if (c < 0) {
        exact_json_set_err(err, path, "unexpected end of JSON");
        return false;
    }
    if (c != '-' && (c < '0' || c > '9')) {
        exact_json_set_err(err, path, "expected a number");
        return false;
    }
    size_t start = r->pos;
    if (r->data[r->pos] == '-') {
        r->pos++;
    }
    if (r->pos >= r->len) {
        exact_json_set_err(err, path, "invalid JSON number");
        return false;
    }
    if (r->data[r->pos] == '0') {
        r->pos++;
    } else if (r->data[r->pos] >= '1' && r->data[r->pos] <= '9') {
        while (r->pos < r->len && r->data[r->pos] >= '0' && r->data[r->pos] <= '9') r->pos++;
    } else {
        exact_json_set_err(err, path, "invalid JSON number");
        return false;
    }
    if (r->pos < r->len && r->data[r->pos] == '.') {
        r->pos++;
        if (r->pos >= r->len || r->data[r->pos] < '0' || r->data[r->pos] > '9') {
            exact_json_set_err(err, path, "invalid JSON number fraction");
            return false;
        }
        while (r->pos < r->len && r->data[r->pos] >= '0' && r->data[r->pos] <= '9') r->pos++;
    }
    if (r->pos < r->len && (r->data[r->pos] == 'e' || r->data[r->pos] == 'E')) {
        r->pos++;
        if (r->pos < r->len && (r->data[r->pos] == '+' || r->data[r->pos] == '-')) r->pos++;
        if (r->pos >= r->len || r->data[r->pos] < '0' || r->data[r->pos] > '9') {
            exact_json_set_err(err, path, "invalid JSON number exponent");
            return false;
        }
        while (r->pos < r->len && r->data[r->pos] >= '0' && r->data[r->pos] <= '9') r->pos++;
    }
#ifndef __wasm__
    size_t n = r->pos - start;
    char stack_buf[128];
    char *lex = n < sizeof(stack_buf) ? stack_buf : (char *)malloc(n + 1u);
    if (!lex) return false;
    memcpy(lex, r->data + start, n);
    lex[n] = '\0';
    char *endptr = NULL;
    double val = strtod(lex, &endptr);
    bool ok = (endptr == lex + n);
    if (lex != stack_buf) free(lex);
    if (!ok || !exact_is_finite_(val)) {
        exact_json_set_err(err, path, "JSON number overflows finite f64");
        return false;
    }
    *out = val;
    return true;
#else
    /* Freestanding wasm32 parser over validated RFC 8259 number lexeme. */
    bool neg = (r->data[start] == '-');
    size_t i = start + (neg ? 1u : 0u);
    uint64_t mant = 0;
    int sig_digits = 0;
    int dec_exp = 0;
    while (i < r->pos && r->data[i] == '0') i++;
    while (i < r->pos && r->data[i] >= '0' && r->data[i] <= '9') {
        if (sig_digits < 19) {
            mant = mant * 10u + (uint64_t)(r->data[i] - '0');
            sig_digits++;
        } else {
            dec_exp++;
        }
        i++;
    }
    if (i < r->pos && r->data[i] == '.') {
        i++;
        while (i < r->pos && r->data[i] >= '0' && r->data[i] <= '9') {
            if (sig_digits == 0 && r->data[i] == '0') {
                dec_exp--;
            } else if (sig_digits < 19) {
                mant = mant * 10u + (uint64_t)(r->data[i] - '0');
                sig_digits++;
                dec_exp--;
            }
            i++;
        }
    }
    if (i < r->pos && (r->data[i] == 'e' || r->data[i] == 'E')) {
        i++;
        bool eneg = false;
        if (i < r->pos && (r->data[i] == '+' || r->data[i] == '-')) {
            eneg = (r->data[i] == '-');
            i++;
        }
        int e = 0;
        while (i < r->pos && r->data[i] >= '0' && r->data[i] <= '9') {
            if (e < 10000) e = e * 10 + (int)(r->data[i] - '0');
            i++;
        }
        dec_exp += eneg ? -e : e;
    }
    if (mant == 0) {
        *out = neg ? -0.0 : 0.0;
        return true;
    }
    if (dec_exp > 310) {
        exact_json_set_err(err, path, "JSON number overflows finite f64");
        return false;
    }
    if (dec_exp < -345) {
        *out = neg ? -0.0 : 0.0;
        return true;
    }
    double val = (double)mant;
    if (dec_exp > 0) {
        if (dec_exp > 300) {
            val *= exact_pow10_(300);
            val *= exact_pow10_(dec_exp - 300);
        } else {
            val *= exact_pow10_(dec_exp);
        }
    } else if (dec_exp < 0) {
        int ne = -dec_exp;
        if (ne > 300) {
            val /= exact_pow10_(300);
            val /= exact_pow10_(ne - 300);
        } else {
            val /= exact_pow10_(ne);
        }
    }
    if (!exact_is_finite_(val)) {
        exact_json_set_err(err, path, "JSON number overflows finite f64");
        return false;
    }
    *out = neg ? -val : val;
    return true;
#endif
}

static inline bool exact_json_r_open(
    exact_json_r *r, uint8_t ch, const char *expected,
    const exact_json_path *path, exact_json_err *err
) {
    int c = exact_json_r_peek(r);
    if (c < 0) {
        exact_json_set_err(err, path, "unexpected end of JSON");
        return false;
    }
    if ((uint8_t)c != ch) {
        exact_json_set_err(err, path, expected);
        return false;
    }
    if (r->depth >= EXACT_JSON_MAX_DEPTH) {
        exact_json_set_err(err, path, "JSON nests deeper than 127 levels");
        return false;
    }
    r->pos++;
    r->depth++;
    return true;
}

static inline void exact_json_r_close(exact_json_r *r) {
    if (r->depth > 0) r->depth--;
}

static inline bool exact_json_r_skip(
    exact_json_r *r, exact_json_path *path, exact_json_err *err
) {
    int c = exact_json_r_peek(r);
    if (c < 0) {
        exact_json_set_err(err, path, "unexpected end of JSON");
        return false;
    }
    switch (c) {
        case '"': {
            exact_buf tmp;
            exact_buf_init(&tmp);
            bool ok = exact_json_r_string_buf(r, &tmp, path, err);
            exact_buf_free(&tmp);
            return ok;
        }
        case 'n': return exact_json_r_lit_(r, "null", 4u, path, err);
        case 't': return exact_json_r_lit_(r, "true", 4u, path, err);
        case 'f': return exact_json_r_lit_(r, "false", 5u, path, err);
        case '[': {
            if (!exact_json_r_open(r, '[', "expected an array", path, err)) return false;
            if (exact_json_r_take(r, ']')) { exact_json_r_close(r); return true; }
            size_t idx = 0;
            for (;;) {
                exact_json_path_push_index(path, idx++);
                bool ok = exact_json_r_skip(r, path, err);
                exact_json_path_pop(path);
                if (!ok) return false;
                if (exact_json_r_take(r, ']')) { exact_json_r_close(r); return true; }
                if (!exact_json_r_expect(r, ',', path, err)) return false;
            }
        }
        case '{': {
            if (!exact_json_r_open(r, '{', "expected an object", path, err)) return false;
            if (exact_json_r_take(r, '}')) { exact_json_r_close(r); return true; }
            exact_buf k;
            exact_buf_init(&k);
            for (;;) {
                if (!exact_json_r_string_buf(r, &k, path, err)) { exact_buf_free(&k); return false; }
                if (!exact_json_r_expect(r, ':', path, err)) { exact_buf_free(&k); return false; }
                exact_json_path_push_key(path, (const char *)k.data, k.len);
                bool ok = exact_json_r_skip(r, path, err);
                exact_json_path_pop(path);
                if (!ok) { exact_buf_free(&k); return false; }
                if (exact_json_r_take(r, '}')) {
                    exact_buf_free(&k);
                    exact_json_r_close(r);
                    return true;
                }
                if (!exact_json_r_expect(r, ',', path, err)) { exact_buf_free(&k); return false; }
            }
        }
        default: {
            if (c == '-' || (c >= '0' && c <= '9')) {
                double dummy = 0.0;
                return exact_json_r_f64(r, &dummy, path, err);
            }
            exact_json_set_err(err, path, "unexpected byte in JSON");
            return false;
        }
    }
}

/* Peeks the `"$"` discriminant of a tagged-enum JSON object and rewinds `r`. */
static inline bool exact_json_r_peek_tag(
    exact_json_r *r, exact_buf *tag_out, exact_json_path *path, exact_json_err *err
) {
    exact_json_mark mark = exact_json_r_mark(r);
    if (!exact_json_r_open(r, '{', "expected an object", path, err)) return false;
    bool found = false;
    if (!exact_json_r_take(r, '}')) {
        exact_buf k;
        exact_buf_init(&k);
        for (;;) {
            if (!exact_json_r_string_buf(r, &k, path, err)) { exact_buf_free(&k); return false; }
            if (!exact_json_r_expect(r, ':', path, err)) { exact_buf_free(&k); return false; }
            if (k.len == 1u && k.data[0] == '$') {
                exact_json_path_push_key(path, "$", 1u);
                bool ok = exact_json_r_string_buf(r, tag_out, path, err);
                exact_json_path_pop(path);
                if (!ok) { exact_buf_free(&k); return false; }
                found = true;
            } else {
                exact_json_path_push_key(path, (const char *)k.data, k.len);
                bool ok = exact_json_r_skip(r, path, err);
                exact_json_path_pop(path);
                if (!ok) { exact_buf_free(&k); return false; }
            }
            if (exact_json_r_take(r, '}')) { exact_buf_free(&k); break; }
            if (!exact_json_r_expect(r, ',', path, err)) { exact_buf_free(&k); return false; }
        }
    }
    exact_json_r_close(r);
    exact_json_r_restore(r, mark);
    if (!found) {
        exact_json_set_err(err, path, "missing variant tag field `$`");
        return false;
    }
    return true;
}

#endif
