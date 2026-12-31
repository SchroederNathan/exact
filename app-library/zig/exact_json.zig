//! Strict RFC 8259 JSON encoder and decoder for Zig 0.15.2 app code (LLP 1279 D1, D4, D6).
//! Enforces depth <= 127, UTF-8 + surrogate pairs, finite f64, duplicate-key refusal, unknown-key
//! skipping, Contract defaults, and RFC 6901 error paths.

const std = @import("std");

pub const MAX_DEPTH: usize = 127;

pub const JsonError = struct {
    code: []const u8 = "E_JSON",
    message: []const u8,
};

pub fn Result(comptime T: type) type {
    return union(enum) {
        ok: T,
        err: JsonError,
    };
}

const Seg = union(enum) {
    key: []const u8,
    index: usize,
};

const Path = struct {
    segs: [MAX_DEPTH + 4]Seg = undefined,
    depth: usize = 0,

    fn pushKey(self: *Path, k: []const u8) void {
        if (self.depth < self.segs.len) {
            self.segs[self.depth] = .{ .key = k };
            self.depth += 1;
        }
    }
    fn pushIndex(self: *Path, idx: usize) void {
        if (self.depth < self.segs.len) {
            self.segs[self.depth] = .{ .index = idx };
            self.depth += 1;
        }
    }
    fn pop(self: *Path) void {
        if (self.depth > 0) self.depth -= 1;
    }

    fn formatError(self: *const Path, alloc: std.mem.Allocator, msg: []const u8) []const u8 {
        var out: std.ArrayList(u8) = .empty;
        if (self.depth > 0) {
            out.appendSlice(alloc, "at ") catch return msg;
            for (self.segs[0..self.depth]) |seg| {
                out.append(alloc, '/') catch return msg;
                switch (seg) {
                    .index => |idx| {
                        var tmp: [32]u8 = undefined;
                        const s = std.fmt.bufPrint(&tmp, "{d}", .{idx}) catch "";
                        out.appendSlice(alloc, s) catch return msg;
                    },
                    .key => |k| {
                        for (k) |ch| {
                            if (ch == '~') {
                                out.appendSlice(alloc, "~0") catch return msg;
                            } else if (ch == '/') {
                                out.appendSlice(alloc, "~1") catch return msg;
                            } else {
                                out.append(alloc, ch) catch return msg;
                            }
                        }
                    },
                }
            }
            out.appendSlice(alloc, ": ") catch return msg;
        }
        out.appendSlice(alloc, msg) catch return msg;
        return out.toOwnedSlice(alloc) catch msg;
    }
};

const Reader = struct {
    data: []const u8,
    pos: usize = 0,
    depth: usize = 0,
    path: Path = .{},
    alloc: std.mem.Allocator,
    err_msg: ?[]const u8 = null,

    fn fail(self: *Reader, msg: []const u8) error{InvalidJson} {
        if (self.err_msg == null) {
            self.err_msg = self.path.formatError(self.alloc, msg);
        }
        return error.InvalidJson;
    }

    fn skipWs(self: *Reader) void {
        while (self.pos < self.data.len) {
            switch (self.data[self.pos]) {
                ' ', '\t', '\r', '\n' => self.pos += 1,
                else => break,
            }
        }
    }

    fn peek(self: *Reader) ?u8 {
        self.skipWs();
        if (self.pos >= self.data.len) return null;
        return self.data[self.pos];
    }

    fn take(self: *Reader, ch: u8) bool {
        self.skipWs();
        if (self.pos < self.data.len and self.data[self.pos] == ch) {
            self.pos += 1;
            return true;
        }
        return false;
    }

    fn expect(self: *Reader, ch: u8, msg: []const u8) error{InvalidJson}!void {
        if (!self.take(ch)) return self.fail(msg);
    }

    fn openContainer(self: *Reader, ch: u8, msg: []const u8) error{InvalidJson}!void {
        try self.expect(ch, msg);
        if (self.depth >= MAX_DEPTH) return self.fail("JSON nesting depth exceeded");
        self.depth += 1;
    }

    fn closeContainer(self: *Reader) void {
        if (self.depth > 0) self.depth -= 1;
    }

    fn readHex4(self: *Reader) error{InvalidJson}!u16 {
        if (self.pos + 4 > self.data.len) return self.fail("incomplete \\u escape");
        var v: u16 = 0;
        for (0..4) |i| {
            const b = self.data[self.pos + i];
            const d: u16 = switch (b) {
                '0'...'9' => b - '0',
                'a'...'f' => b - 'a' + 10,
                'A'...'F' => b - 'A' + 10,
                else => return self.fail("invalid hex escape"),
            };
            v = (v << 4) | d;
        }
        self.pos += 4;
        return v;
    }

    fn readString(self: *Reader) error{InvalidJson}![]const u8 {
        try self.expect('"', "expected string");
        var out: std.ArrayList(u8) = .empty;
        while (self.pos < self.data.len) {
            const b = self.data[self.pos];
            self.pos += 1;
            if (b == '"') {
                if (!std.unicode.utf8ValidateSlice(out.items)) {
                    out.deinit(self.alloc);
                    return self.fail("invalid UTF-8 in JSON string");
                }
                return out.toOwnedSlice(self.alloc) catch return self.fail("out of memory");
            }
            if (b < 0x20) {
                out.deinit(self.alloc);
                return self.fail("unescaped control character in JSON string");
            }
            if (b == '\\') {
                if (self.pos >= self.data.len) {
                    out.deinit(self.alloc);
                    return self.fail("unterminated escape");
                }
                const esc = self.data[self.pos];
                self.pos += 1;
                switch (esc) {
                    '"', '\\', '/' => out.append(self.alloc, esc) catch return self.fail("oom"),
                    'b' => out.append(self.alloc, 0x08) catch return self.fail("oom"),
                    'f' => out.append(self.alloc, 0x0c) catch return self.fail("oom"),
                    'n' => out.append(self.alloc, '\n') catch return self.fail("oom"),
                    'r' => out.append(self.alloc, '\r') catch return self.fail("oom"),
                    't' => out.append(self.alloc, '\t') catch return self.fail("oom"),
                    'u' => {
                        const cu1 = try self.readHex4();
                        var cp: u21 = undefined;
                        if (cu1 >= 0xD800 and cu1 <= 0xDBFF) {
                            if (self.pos + 2 > self.data.len or self.data[self.pos] != '\\' or self.data[self.pos + 1] != 'u') {
                                out.deinit(self.alloc);
                                return self.fail("lone high surrogate");
                            }
                            self.pos += 2;
                            const cu2 = try self.readHex4();
                            if (cu2 < 0xDC00 or cu2 > 0xDFFF) {
                                out.deinit(self.alloc);
                                return self.fail("invalid low surrogate");
                            }
                            cp = @intCast(0x10000 + ((@as(u32, cu1 - 0xD800) << 10) | @as(u32, cu2 - 0xDC00)));
                        } else if (cu1 >= 0xDC00 and cu1 <= 0xDFFF) {
                            out.deinit(self.alloc);
                            return self.fail("lone low surrogate");
                        } else {
                            cp = @intCast(cu1);
                        }
                        var enc: [4]u8 = undefined;
                        const n = std.unicode.utf8Encode(cp, &enc) catch {
                            out.deinit(self.alloc);
                            return self.fail("invalid unicode scalar");
                        };
                        out.appendSlice(self.alloc, enc[0..n]) catch return self.fail("oom");
                    },
                    else => {
                        out.deinit(self.alloc);
                        return self.fail("invalid JSON escape");
                    },
                }
            } else {
                out.append(self.alloc, b) catch return self.fail("oom");
            }
        }
        out.deinit(self.alloc);
        return self.fail("unterminated JSON string");
    }

    fn readBool(self: *Reader) error{InvalidJson}!bool {
        self.skipWs();
        if (std.mem.startsWith(u8, self.data[self.pos..], "true")) {
            self.pos += 4;
            return true;
        }
        if (std.mem.startsWith(u8, self.data[self.pos..], "false")) {
            self.pos += 5;
            return false;
        }
        return self.fail("expected boolean");
    }

    fn readNull(self: *Reader) error{InvalidJson}!void {
        self.skipWs();
        if (std.mem.startsWith(u8, self.data[self.pos..], "null")) {
            self.pos += 4;
            return;
        }
        return self.fail("expected null");
    }

    fn readF64(self: *Reader) error{InvalidJson}!f64 {
        self.skipWs();
        const start = self.pos;
        if (self.pos < self.data.len and self.data[self.pos] == '-') self.pos += 1;
        if (self.pos >= self.data.len) return self.fail("expected number");
        if (self.data[self.pos] == '0') {
            self.pos += 1;
            if (self.pos < self.data.len and self.data[self.pos] >= '0' and self.data[self.pos] <= '9') {
                return self.fail("leading zero in JSON number");
            }
        } else if (self.data[self.pos] >= '1' and self.data[self.pos] <= '9') {
            while (self.pos < self.data.len and self.data[self.pos] >= '0' and self.data[self.pos] <= '9') {
                self.pos += 1;
            }
        } else {
            return self.fail("expected number");
        }
        if (self.pos < self.data.len and self.data[self.pos] == '.') {
            self.pos += 1;
            if (self.pos >= self.data.len or self.data[self.pos] < '0' or self.data[self.pos] > '9') {
                return self.fail("expected digit after decimal point");
            }
            while (self.pos < self.data.len and self.data[self.pos] >= '0' and self.data[self.pos] <= '9') {
                self.pos += 1;
            }
        }
        if (self.pos < self.data.len and (self.data[self.pos] == 'e' or self.data[self.pos] == 'E')) {
            self.pos += 1;
            if (self.pos < self.data.len and (self.data[self.pos] == '+' or self.data[self.pos] == '-')) {
                self.pos += 1;
            }
            if (self.pos >= self.data.len or self.data[self.pos] < '0' or self.data[self.pos] > '9') {
                return self.fail("invalid exponent in JSON number");
            }
            while (self.pos < self.data.len and self.data[self.pos] >= '0' and self.data[self.pos] <= '9') {
                self.pos += 1;
            }
        }
        const slice = self.data[start..self.pos];
        const v = std.fmt.parseFloat(f64, slice) catch return self.fail("invalid number");
        if (!std.math.isFinite(v)) return self.fail("number overflows finite f64");
        return v;
    }

    fn skipValue(self: *Reader) error{InvalidJson}!void {
        const ch = self.peek() orelse return self.fail("unexpected end of JSON");
        switch (ch) {
            '"' => {
                const s = try self.readString();
                self.alloc.free(s);
            },
            't', 'f' => {
                _ = try self.readBool();
            },
            'n' => try self.readNull(),
            '-', '0'...'9' => {
                _ = try self.readF64();
            },
            '[' => {
                try self.openContainer('[', "expected '['");
                defer self.closeContainer();
                if (self.take(']')) return;
                while (true) {
                    try self.skipValue();
                    if (self.take(',')) continue;
                    if (self.take(']')) return;
                    return self.fail("expected ',' or ']'");
                }
            },
            '{' => {
                try self.openContainer('{', "expected '{'");
                defer self.closeContainer();
                if (self.take('}')) return;
                while (true) {
                    const k = try self.readString();
                    self.alloc.free(k);
                    try self.expect(':', "expected ':'");
                    try self.skipValue();
                    if (self.take(',')) continue;
                    if (self.take('}')) return;
                    return self.fail("expected ',' or '}'");
                }
            },
            else => return self.fail("unexpected JSON token"),
        }
    }

    fn peekTaggedTag(self: *Reader) error{InvalidJson}![]const u8 {
        const saved_pos = self.pos;
        const saved_depth = self.depth;
        defer {
            self.pos = saved_pos;
            self.depth = saved_depth;
        }
        try self.openContainer('{', "expected object");
        defer self.closeContainer();
        if (self.take('}')) return self.fail("missing required '$' tag");
        while (true) {
            const k = try self.readString();
            defer self.alloc.free(k);
            try self.expect(':', "expected ':'");
            if (std.mem.eql(u8, k, "$")) {
                return try self.readString();
            } else {
                try self.skipValue();
            }
            if (self.take(',')) continue;
            if (self.take('}')) break;
            return self.fail("expected ',' or '}'");
        }
        return self.fail("missing required '$' tag");
    }
};

fn writeEscapedStr(alloc: std.mem.Allocator, out: *std.ArrayList(u8), s: []const u8) error{InvalidJson}!void {
    if (!std.unicode.utf8ValidateSlice(s)) return error.InvalidJson;
    out.append(alloc, '"') catch return error.InvalidJson;
    const hex = "0123456789abcdef";
    for (s) |b| {
        switch (b) {
            '"' => out.appendSlice(alloc, "\\\"") catch return error.InvalidJson,
            '\\' => out.appendSlice(alloc, "\\\\") catch return error.InvalidJson,
            0x08 => out.appendSlice(alloc, "\\b") catch return error.InvalidJson,
            0x0c => out.appendSlice(alloc, "\\f") catch return error.InvalidJson,
            '\n' => out.appendSlice(alloc, "\\n") catch return error.InvalidJson,
            '\r' => out.appendSlice(alloc, "\\r") catch return error.InvalidJson,
            '\t' => out.appendSlice(alloc, "\\t") catch return error.InvalidJson,
            else => {
                if (b < 0x20) {
                    const esc = [6]u8{ '\\', 'u', '0', '0', hex[b >> 4], hex[b & 0xf] };
                    out.appendSlice(alloc, &esc) catch return error.InvalidJson;
                } else {
                    out.append(alloc, b) catch return error.InvalidJson;
                }
            },
        }
    }
    out.append(alloc, '"') catch return error.InvalidJson;
}

fn writeJsonVal(alloc: std.mem.Allocator, out: *std.ArrayList(u8), val: anytype) error{InvalidJson}!void {
    const T = @TypeOf(val);
    if (T == f64) {
        if (!std.math.isFinite(val)) return error.InvalidJson;
        var buf: [64]u8 = undefined;
        const v: f64 = if (val == 0.0) 0.0 else val;
        const s = std.fmt.bufPrint(&buf, "{d}", .{v}) catch return error.InvalidJson;
        out.appendSlice(alloc, s) catch return error.InvalidJson;
        return;
    }
    if (T == bool) {
        out.appendSlice(alloc, if (val) "true" else "false") catch return error.InvalidJson;
        return;
    }
    if (T == void) {
        out.appendSlice(alloc, "null") catch return error.InvalidJson;
        return;
    }
    if (T == []const u8 or T == []u8) {
        try writeEscapedStr(alloc, out, val);
        return;
    }
    switch (@typeInfo(T)) {
        .pointer => |p| {
            if (p.size == .one and @typeInfo(p.child) == .array) {
                const arr = @typeInfo(p.child).array;
                if (arr.child == u8) {
                    try writeEscapedStr(alloc, out, val[0..]);
                    return;
                }
                out.append(alloc, '[') catch return error.InvalidJson;
                for (val.*, 0..) |item, i| {
                    if (i > 0) out.append(alloc, ',') catch return error.InvalidJson;
                    try writeJsonVal(alloc, out, item);
                }
                out.append(alloc, ']') catch return error.InvalidJson;
                return;
            }
            if (p.size == .slice) {
                out.append(alloc, '[') catch return error.InvalidJson;
                for (val, 0..) |item, i| {
                    if (i > 0) out.append(alloc, ',') catch return error.InvalidJson;
                    try writeJsonVal(alloc, out, item);
                }
                out.append(alloc, ']') catch return error.InvalidJson;
                return;
            }
            @compileError("unsupported JSON pointer type");
        },
        .optional => {
            if (val) |inner| {
                try writeJsonVal(alloc, out, inner);
            } else {
                out.appendSlice(alloc, "null") catch return error.InvalidJson;
            }
        },
        .@"enum" => {
            const wire = if (@hasDecl(T, "wireName")) T.wireName(val) else @tagName(val);
            try writeEscapedStr(alloc, out, wire);
        },
        .@"struct" => |st| {
            out.append(alloc, '{') catch return error.InvalidJson;
            inline for (st.fields, 0..) |f, i| {
                if (i > 0) out.append(alloc, ',') catch return error.InvalidJson;
                const wire_name = if (@hasDecl(T, "exact_field_names")) T.exact_field_names[i] else f.name;
                try writeEscapedStr(alloc, out, wire_name);
                out.append(alloc, ':') catch return error.InvalidJson;
                try writeJsonVal(alloc, out, @field(val, f.name));
            }
            out.append(alloc, '}') catch return error.InvalidJson;
        },
        .@"union" => |u| {
            out.appendSlice(alloc, "{\"$\":") catch return error.InvalidJson;
            switch (val) {
                inline else => |payload, tag| {
                    const vname = @tagName(tag);
                    try writeEscapedStr(alloc, out, vname);
                    const PT = @TypeOf(payload);
                    if (PT != void) {
                        const pst = @typeInfo(PT).@"struct";
                        inline for (pst.fields, 0..) |pf, pi| {
                            out.append(alloc, ',') catch return error.InvalidJson;
                            const wire_name = if (@hasDecl(PT, "exact_field_names")) PT.exact_field_names[pi] else pf.name;
                            try writeEscapedStr(alloc, out, wire_name);
                            out.append(alloc, ':') catch return error.InvalidJson;
                            try writeJsonVal(alloc, out, @field(payload, pf.name));
                        }
                    }
                    _ = u;
                },
            }
            out.append(alloc, '}') catch return error.InvalidJson;
        },
        else => @compileError("unsupported JSON type: " ++ @typeName(T)),
    }
}

fn readJsonVal(comptime T: type, r: *Reader) error{InvalidJson}!T {
    if (T == f64) return r.readF64();
    if (T == bool) return r.readBool();
    if (T == void) {
        try r.readNull();
        return {};
    }
    if (T == []const u8) return r.readString();
    switch (@typeInfo(T)) {
        .pointer => |p| {
            if (p.size == .slice) {
                try r.openContainer('[', "expected array");
                defer r.closeContainer();
                var list: std.ArrayList(p.child) = .empty;
                if (r.take(']')) return list.toOwnedSlice(r.alloc) catch return r.fail("oom");
                var idx: usize = 0;
                while (true) {
                    r.path.pushIndex(idx);
                    idx += 1;
                    const item = readJsonVal(p.child, r) catch |err| {
                        r.path.pop();
                        return err;
                    };
                    r.path.pop();
                    list.append(r.alloc, item) catch return r.fail("oom");
                    if (r.take(',')) continue;
                    if (r.take(']')) return list.toOwnedSlice(r.alloc) catch return r.fail("oom");
                    return r.fail("expected ',' or ']'");
                }
            }
            @compileError("unsupported JSON pointer type");
        },
        .optional => |opt| {
            if (r.peek() == 'n') {
                try r.readNull();
                return null;
            }
            return try readJsonVal(opt.child, r);
        },
        .@"enum" => {
            const s = try r.readString();
            defer r.alloc.free(s);
            if (@hasDecl(T, "fromWire")) {
                return T.fromWire(s) orelse r.fail("unknown enum variant");
            }
            inline for (@typeInfo(T).@"enum".fields) |f| {
                if (std.mem.eql(u8, s, f.name)) return @enumFromInt(f.value);
            }
            return r.fail("unknown enum variant");
        },
        .@"struct" => |st| {
            try r.openContainer('{', "expected object");
            defer r.closeContainer();
            var out: T = undefined;
            var seen: [st.fields.len]bool = [_]bool{false} ** st.fields.len;
            if (!r.take('}')) {
                while (true) {
                    const key = try r.readString();
                    defer r.alloc.free(key);
                    try r.expect(':', "expected ':'");
                    var matched = false;
                    inline for (st.fields, 0..) |f, i| {
                        const wire_name = if (@hasDecl(T, "exact_field_names")) T.exact_field_names[i] else f.name;
                        if (!matched and std.mem.eql(u8, key, wire_name)) {
                            matched = true;
                            if (seen[i]) {
                                r.path.pushKey(wire_name);
                                const e = r.fail("duplicate field");
                                r.path.pop();
                                return e;
                            }
                            seen[i] = true;
                            r.path.pushKey(wire_name);
                            const fv = readJsonVal(f.type, r) catch |err| {
                                r.path.pop();
                                return err;
                            };
                            r.path.pop();
                            @field(out, f.name) = fv;
                        }
                    }
                    if (!matched) try r.skipValue();
                    if (r.take(',')) continue;
                    if (r.take('}')) break;
                    return r.fail("expected ',' or '}'");
                }
            }
            inline for (st.fields, 0..) |f, i| {
                if (!seen[i]) {
                    if (f.defaultValue()) |def| {
                        @field(out, f.name) = def;
                    } else if (@typeInfo(f.type) == .optional) {
                        @field(out, f.name) = null;
                    } else {
                        const wire_name = if (@hasDecl(T, "exact_field_names")) T.exact_field_names[i] else f.name;
                        r.path.pushKey(wire_name);
                        const e = r.fail("missing required field");
                        r.path.pop();
                        return e;
                    }
                }
            }
            return out;
        },
        .@"union" => |u| {
            const tag_str = try r.peekTaggedTag();
            defer r.alloc.free(tag_str);
            inline for (u.fields) |uf| {
                if (std.mem.eql(u8, tag_str, uf.name)) {
                    try r.openContainer('{', "expected object");
                    defer r.closeContainer();
                    if (uf.type == void) {
                        var seen_tag = false;
                        if (!r.take('}')) {
                            while (true) {
                                const k = try r.readString();
                                defer r.alloc.free(k);
                                try r.expect(':', "expected ':'");
                                if (std.mem.eql(u8, k, "$")) {
                                    if (seen_tag) return r.fail("duplicate '$' field");
                                    seen_tag = true;
                                }
                                try r.skipValue();
                                if (r.take(',')) continue;
                                if (r.take('}')) break;
                                return r.fail("expected ',' or '}'");
                            }
                        }
                        return @unionInit(T, uf.name, {});
                    } else {
                        const PT = uf.type;
                        const pst = @typeInfo(PT).@"struct";
                        var payload: PT = undefined;
                        var seen: [pst.fields.len]bool = [_]bool{false} ** pst.fields.len;
                        var seen_tag = false;
                        if (!r.take('}')) {
                            while (true) {
                                const k = try r.readString();
                                defer r.alloc.free(k);
                                try r.expect(':', "expected ':'");
                                var matched = false;
                                if (std.mem.eql(u8, k, "$")) {
                                    matched = true;
                                    if (seen_tag) return r.fail("duplicate '$' field");
                                    seen_tag = true;
                                    try r.skipValue();
                                }
                                inline for (pst.fields, 0..) |pf, pi| {
                                    const wire_name = if (@hasDecl(PT, "exact_field_names")) PT.exact_field_names[pi] else pf.name;
                                    if (!matched and std.mem.eql(u8, k, wire_name)) {
                                        matched = true;
                                        if (seen[pi]) {
                                            r.path.pushKey(wire_name);
                                            const e = r.fail("duplicate field");
                                            r.path.pop();
                                            return e;
                                        }
                                        seen[pi] = true;
                                        r.path.pushKey(wire_name);
                                        const fv = readJsonVal(pf.type, r) catch |err| {
                                            r.path.pop();
                                            return err;
                                        };
                                        r.path.pop();
                                        @field(payload, pf.name) = fv;
                                    }
                                }
                                if (!matched) try r.skipValue();
                                if (r.take(',')) continue;
                                if (r.take('}')) break;
                                return r.fail("expected ',' or '}'");
                            }
                        }
                        inline for (pst.fields, 0..) |pf, pi| {
                            if (!seen[pi]) {
                                if (@typeInfo(pf.type) == .optional) {
                                    @field(payload, pf.name) = null;
                                } else {
                                    const wire_name = if (@hasDecl(PT, "exact_field_names")) PT.exact_field_names[pi] else pf.name;
                                    r.path.pushKey(wire_name);
                                    const e = r.fail("missing required field");
                                    r.path.pop();
                                    return e;
                                }
                            }
                        }
                        return @unionInit(T, uf.name, payload);
                    }
                }
            }
            return r.fail("unknown variant");
        },
        else => @compileError("unsupported JSON decode type: " ++ @typeName(T)),
    }
}

pub fn encode(alloc: std.mem.Allocator, val: anytype) Result([]u8) {
    var out: std.ArrayList(u8) = .empty;
    writeJsonVal(alloc, &out, val) catch {
        out.deinit(alloc);
        return .{ .err = .{ .message = "non-finite number or invalid JSON value" } };
    };
    const slice = out.toOwnedSlice(alloc) catch return .{ .err = .{ .message = "out of memory" } };
    return .{ .ok = slice };
}

pub fn decode(comptime T: type, alloc: std.mem.Allocator, data: []const u8) Result(T) {
    var r = Reader{ .data = data, .alloc = alloc };
    const val = readJsonVal(T, &r) catch {
        return .{ .err = .{ .message = r.err_msg orelse "invalid JSON" } };
    };
    r.skipWs();
    if (r.pos != r.data.len) {
        return .{ .err = .{ .message = r.path.formatError(alloc, "trailing characters after JSON") } };
    }
    return .{ .ok = val };
}
