"""x86 -> Rust emitter for the Otomedius recompiler (phase 2).

It consumes the same `Program`/`Func`/`Block` IR as `emit.py` and reuses
`emit.Emitter.translate` for the individual instructions, so instruction
semantics stay identical.  Only the *rendering* changes: C `goto` becomes a
block-index assignment in a `loop`/`match`, and C expressions become their Rust
equivalents.

The generated crate links against the C runtime through `extern "C"` while the
runtime itself is being ported.  That bridge is temporary; phase 3 removes it.
"""

import os
import re

import emit
import xdis

RUST_TYPE = {
    "void": "()",
    "uint8_t": "u8", "uint16_t": "u16", "uint32_t": "u32", "uint64_t": "u64",
    "int8_t": "i8", "int16_t": "i16", "int32_t": "i32", "int64_t": "i64",
    "int": "i32", "unsigned": "u32", "unsigned int": "u32",
    "float": "f32", "double": "f64", "long double": "f64",
    "size_t": "usize", "char": "i8", "const char": "*const i8",
    "const char *": "*const i8",
    "cpu_t": "Cpu", "cpu_t *": "*mut Cpu", "void *": "*mut core::ffi::c_void",
}

CAST = {
    "uint8_t": "u8", "uint16_t": "u16", "uint32_t": "u32", "uint64_t": "u64",
    "int8_t": "i8", "int16_t": "i16", "int32_t": "i32", "int64_t": "i64",
    "int": "i32", "double": "f64", "float": "f32",
}
KEYWORDS = {"fn", "match", "loop", "type", "ref", "move", "self", "Self", "crate"}
BARE_DECL = re.compile(r"^(uint8_t|uint16_t|uint32_t|uint64_t|int32_t|int|double) (\w+);$")
CAST_RE = re.compile(
    r"\((uint8_t|uint16_t|uint32_t|uint64_t|int8_t|int16_t|int32_t|int64_t|int|float|double)\)"
)

MEM_WRITE = re.compile(r"^(mem_(?:u8|u16|u32|u64|f32|f64))\((.*?)\) = (.*);$")
LABEL = re.compile(r"^L_([0-9a-f]{8}): ;$")
GOTO = re.compile(r"^goto L_([0-9a-f]{8});$")
IF = re.compile(r"^if \((.*)\) \{$")
CASE = re.compile(r"^case 0x([0-9a-f]+)u(?:32)?: goto L_([0-9a-f]{8});$")
DECL = re.compile(r"^(uint8_t|uint16_t|uint32_t|uint64_t|int32_t|int|double) (\w+) = (.*);$")
PROTOTYPE = re.compile(
    r"^(?:static\s+inline\s+)?(?:const\s+)?([\w ]+?)\s+(\*?)(x86_\w+)\s*\(([^;{]*)\)\s*(?:;|\{)",
    re.M,
)


def rust_type(c_type):
    c_type = c_type.strip()
    if c_type in RUST_TYPE:
        return RUST_TYPE[c_type]
    if c_type.endswith("*"):
        return "*mut " + rust_type(c_type[:-1].strip())
    return "u32"


def parse_protos(path):
    out = []
    with open(path) as fh:
        text = fh.read()
    for match in PROTOTYPE.finditer(text):
        ret, star, name, args = match.groups()
        ret = ret.strip()
        if star:
            ret += " *"
        if ret in ("typedef", "extern"):
            continue
        params = []
        for arg in args.split(","):
            arg = arg.strip()
            if not arg or arg == "void":
                continue
            parts = arg.split()
            if len(parts) < 2:
                continue
            if "(" in arg and "*" in arg:
                continue  # function-pointer arguments: not used by generated code
            ctype = " ".join(parts[:-1]).replace("struct ", "")
            if "*" in parts[-1]:
                ctype += " *"
            pname = parts[-1].strip("*")
            if pname in KEYWORDS:
                pname = "r#" + pname
            params.append((pname, rust_type(ctype)))
        out.append((rust_type(ret.strip()), name, params))
    return out


def strip_outer_parens(text):
    """Remove one enclosing pair at a time, never a nested inner `)`."""
    text = text.strip()
    while text.startswith("(") and text.endswith(")"):
        depth = 0
        closes_at_end = False
        for i, ch in enumerate(text):
            if ch == "(":
                depth += 1
            elif ch == ")":
                depth -= 1
                if depth == 0:
                    closes_at_end = i == len(text) - 1
                    break
        if not closes_at_end:
            break
        text = text[1:-1].strip()
    return text


def boolify(expr):
    """Make C truthiness explicit: u8 flags/integers become `x != 0`."""
    expr = strip_outer_parens(expr.strip())
    parts = []
    depth = 0
    token = ""
    ops = []
    i = 0
    while i < len(expr):
        if expr[i] == "(":
            depth += 1
        elif expr[i] == ")":
            depth -= 1
        if depth == 0 and (expr.startswith("||", i) or expr.startswith("&&", i)):
            ops.append(expr[i:i + 2])
            parts.append(token)
            token = ""
            i += 2
            continue
        token += expr[i]
        i += 1
    parts.append(token)
    out = []
    for part in parts:
        t = strip_outer_parens(part.strip())
        if not t:
            continue
        if not re.search(r"(?:==|!=|<=|>=|<|>)", t):
            t += " != 0"
        out.append(t)
    result = out[0] if out else ""
    for op, part in zip(ops, out[1:]):
        result += " %s %s" % (op, part)
    return result


def convert_expr(s):
    """Render a C expression/statement with Rust syntax."""
    s = s.replace("cpu->", "cpu.")
    # Address-of becomes a mutable borrow (cpu fields and local variables).
    s = re.sub(r"&cpu\.(\w+)", r"&mut cpu.\1", s)
    s = re.sub(r"&(?!mut\b)([A-Za-z_]\w*)", r"&mut \1", s)
    # Flags are u8 fields; C's `!flag` is a boolean test.  A bare flag used as
    # the whole `if` condition is handled in convert_line (comparisons between
    # two flags must stay as they are).
    s = re.sub(r"!cpu\.(\w+)", r"cpu.\1 == 0", s)
    # Inline `if (...) {` on the same line as other statements.
    s = re.sub(r"if \((.*?)\) \{", lambda m: "if " + boolify(m.group(1)) + " {", s)
    # C's `u` suffix is not a Rust literal suffix (Rust needs u32/u64).
    s = re.sub(r"\b(0[xX][0-9a-fA-F]+|[0-9]+)u\b", r"\1u32", s)
    for c, r in (("M8(", "mem_u8("), ("M16(", "mem_u16("), ("M32(", "mem_u32("),
                 ("M64(", "mem_u64("), ("MF32(", "mem_f32("), ("MF64(", "mem_f64(")):
        s = s.replace(c, r)
    # (uint32_t)(expr), (uint32_t)cpu.eax and (int)x -> (operand) as T.
    # Scan the operand so nested calls and member access survive intact.
    while True:
        m = CAST_RE.search(s)
        if not m:
            break
        types = [m.group(1)]
        i = m.end()
        # Cast chains such as (uint64_t)(double)(int32_t)x: consume the type
        # prefixes and apply them innermost-first.
        while True:
            more = CAST_RE.match(s, i)
            if not more or more.start() != i:
                break
            types.append(more.group(1))
            i = more.end()
        if i >= len(s):
            break
        if s[i] == "(":
            depth = 0
            end = i
            for j in range(i, len(s)):
                if s[j] == "(":
                    depth += 1
                elif s[j] == ")":
                    depth -= 1
                    if depth == 0:
                        end = j
                        break
            expr = s[i + 1:end]
            tail = end + 1
        else:
            token = re.match(
                r"[A-Za-z_][A-Za-z0-9_.]*(?:\[[^\]]*\])*|0[xX][0-9a-fA-F]+[uUlL]*|[0-9]+[uUlL]*",
                s[i:])
            if not token:
                break
            expr = token.group(0)
            tail = i + len(expr)
            # (uint32_t)func(...) - consume the call's balanced argument list.
            if s[tail:tail + 1] == "(":
                depth = 0
                end = tail
                for j in range(tail, len(s)):
                    if s[j] == "(":
                        depth += 1
                    elif s[j] == ")":
                        depth -= 1
                        if depth == 0:
                            end = j
                            break
                expr = s[i:end + 1]
                tail = end + 1
        casted = "(" + expr + ") as " + CAST[types[-1]]
        for ctype in reversed(types[:-1]):
            casted = "(" + casted + ") as " + CAST[ctype]
        s = s[:m.start()] + casted + s[tail:]
    # C string literals are char*; Rust string literals are &str.
    s = re.sub(r'"((?:[^"\\]|\\.)*)"', r'b"\1\\0".as_ptr() as *const i8', s)
    # C bitwise NOT is Rust `!` (`!=` is unaffected); Rust has no ++/--.
    s = s.replace("~", "!")
    s = re.sub(r"(\w+(?:\[[^\]]*\])?)--", r"\1 -= 1", s)
    s = re.sub(r"(\w+(?:\[[^\]]*\])?)\+\+", r"\1 += 1", s)
    # C ternary -> if/else.  Conds often contain nested parentheses, so scan
    # for the balanced pair enclosing ` ? ` instead of using a flat regex.
    while " ? " in s:
        q = s.index(" ? ")
        depth = 0
        open_i = None
        for i in range(q - 1, -1, -1):
            if s[i] == ")":
                depth += 1
            elif s[i] == "(":
                if depth == 0:
                    open_i = i
                    break
                depth -= 1
        colon = s.find(" : ", q)
        if open_i is None or colon < 0:
            break
        depth = 0
        close_i = None
        for j in range(open_i, len(s)):
            if s[j] == "(":
                depth += 1
            elif s[j] == ")":
                depth -= 1
                if depth == 0:
                    close_i = j
                    break
        if close_i is None or close_i < colon:
            break
        cond = boolify(strip_outer_parens(s[open_i + 1:q]))
        a = s[q + 3:colon].strip()
        b = s[colon + 3:close_i].strip()
        s = s[:open_i] + ("if %s { %s } else { %s }" % (cond, a, b)) + s[close_i + 1:]
    return s


def convert_line(line, blocks):
    s = line.strip()
    if not s or s.startswith("/*"):
        return None
    if s.startswith("{ ") and s.count(";") > 1:
        inner = [p.strip() for p in s[2:-1].split(";") if p.strip()]
        parts = [convert_line(p + ";", blocks) for p in inner]
        closing = " }" if s.endswith("}") else ""
        return "{ " + " ".join(p for p in parts if p) + closing
    m = LABEL.match(s)
    if m:
        return None
    m = GOTO.match(s)
    if m:
        return "{ block = %d; continue 'blocks; }" % blocks[m.group(1)]
    m = IF.match(s)
    if m:
        cond = boolify(convert_expr(m.group(1)).strip())
        return "if %s {" % cond
    m = CASE.match(s)
    if m:
        return "0x%s => { block = %d; continue 'blocks; }," % (m.group(1), blocks[m.group(2)])
    if s == "switch (t_) {":
        return "match t_ {"
    if s.startswith("default: "):
        return "_ => { %s }," % convert_expr(s[len("default: "):])
    if s == "}" or s == "} }":
        return s
    prefix = ""
    rest = s
    if rest.startswith("{ "):
        prefix, rest = "{ ", rest[2:]
    m = BARE_DECL.match(rest)
    if m:
        # `x86_pop32(&v_)` writes through a pointer; Rust needs an initializer.
        return "%slet mut %s = 0u32;" % (prefix, m.group(2))
    m = DECL.match(rest)
    if m:
        parts = re.split(r",\s*(?=[A-Za-z_]\w*\s*=)", m.group(3))
        if len(parts) > 1:
            decls = ["let %s = %s;" % (m.group(2), convert_expr(parts[0]))]
            for part in parts[1:]:
                inner = re.match(r"(\w+)\s*=\s*(.*)", part)
                decls.append("let %s = %s;" % (inner.group(1), convert_expr(inner.group(2)))
                             if inner else convert_expr(part) + ";")
            return prefix + " ".join(decls)
        return "%slet %s = %s;" % (prefix, m.group(2), convert_expr(m.group(3)))
    out = convert_expr(rest)
    tern = re.match(r"^(.+?) = (.+) \? (.+) : (.+);$", out)
    if tern:
        return "%s%s = if %s { %s } else { %s };" % (
            prefix, tern.group(1), boolify(strip_outer_parens(tern.group(2))),
            tern.group(3), tern.group(4))
    suffix = ""
    write_expr = out
    if write_expr.endswith(" }"):
        write_expr, suffix = write_expr[:-2], " }"
    m = MEM_WRITE.match(write_expr)
    if m:
        return "%s%s(%s, %s);%s" % (prefix, m.group(1).replace("mem_", "mem_set_"),
                                    m.group(2), m.group(3), suffix)
    return prefix + out


class RustEmitter:
    def __init__(self, prog):
        self.prog = prog
        self.c = emit.Emitter(prog)
        self.out = []

    def function(self, fn):
        fn.split(self.prog)
        own = set(fn.addrs)
        cont_of = {}
        cid = 0
        for blk in fn.blocks:
            if blk.start == fn.entry:
                continue
            cid += 1
            cont_of[blk.start] = cid
        blocks = {"%08x" % fn.entry: 0}
        blocks.update(("%08x" % a, n) for a, n in cont_of.items())

        self.out.append("#[unsafe(no_mangle)]")
        self.out.append("pub unsafe extern \"C\" fn %s() {" % fn.name)
        self.out.append("  let cpu = &mut *x86_cpu();")
        if cont_of:
            self.out.append("  let mut block: u32 = match cpu.cont {")
            for a, n in sorted(cont_of.items(), key=lambda kv: kv[1]):
                self.out.append("    %d => %d," % (n, blocks["%08x" % a]))
            self.out.append("    _ => 0,")
            self.out.append("  };")
            self.out.append("  cpu.cont = 0;")
        else:
            self.out.append("  let mut block: u32 = 0;")
        self.out.append("  'blocks: loop {")
        self.out.append("    match block {")
        for blk in fn.blocks:
            self.out.append("      %d => {" % blocks["%08x" % blk.start])
            for addr, insn in blk.insns:
                for line in self.c.translate(fn, insn, own):
                    rust = convert_line(line, blocks)
                    if rust is not None:
                        self.out.append("        " + rust)
            # C falls through into the next labelled block by source order;
            # the structured Rust loop needs that transition made explicit.
            if blk.insns:
                last = blk.insns[-1][1]
                if last.mnemonic not in ("call", "jmp", "ret", "retf", "iret",
                                         "iretd", "hlt", "ud2") and last.mnemonic not in xdis.COND_JUMPS:
                    nxt = last.addr + last.size
                    if nxt in blocks:
                        self.out.append("        { block = %d; continue 'blocks; }" % blocks[nxt])
                    else:
                        self.out.append("        cpu.eip = 0x%xu32; return;" % nxt)
            self.out.append("      }")
        self.out.append("      _ => unreachable!(),")
        self.out.append("    }")
        self.out.append("  }")
        self.out.append("}")
        self.out.append("")
        return cont_of


RUNTIME_HEADER = """// Generated by rust_emit.py - do not edit.
#![allow(non_snake_case, dead_code)]

use core::ffi::c_void;
use std::ptr;

pub const X86_RET_SENTINEL: u32 = 0xFFFFFFF1;

// C `long double` is 16-byte aligned; Rust [u8;16] is not. Mirror it so every
// field after `st` (tag, fpu, teb, ...) lands at the same offset as cpu_t.
#[repr(C, align(16))]
pub struct F80(pub [u8; 16]);

#[repr(C, align(16))]
pub struct Cpu {
    pub eax: u32, pub ecx: u32, pub edx: u32, pub ebx: u32,
    pub esp: u32, pub ebp: u32, pub esi: u32, pub edi: u32,
    pub eip: u32,
    pub cf: u8, pub pf: u8, pub af: u8, pub zf: u8, pub sf: u8, pub of: u8, pub df: u8,
    pub cont: u16, pub seg: [u16; 6],
    pub xmm: [[u64; 2]; 8], pub mxcsr: u32,
    pub st: [F80; 8], pub tag: [u8; 8], pub top: i8,
    pub fpu_cw: u16, pub fpu_sw: u16, pub fpu_cc: u16,
    pub entry_esp: u32, pub esp_check: u8, pub teb: u32, pub gs_base: u32,
    pub host: *mut c_void,
}

unsafe extern "C" {
    pub static mut MEM: *mut u8;
%s
}

// The emitter always passes guest bytes/words where the C code promoted them
// to uint32_t, so reads return u32 to keep the generated calls type-correct.
// C implicitly widens the u32 operand to uint64_t; Rust does not.
#[inline(always)]
pub unsafe fn x86_pinsrw(c: *mut Cpu, r: i32, idx: i32, v: u32) {
    x86_pinsrw_raw(c, r, idx, v as u64)
}
#[inline(always)]
pub unsafe fn mem_u8(a: u32) -> u32 { ptr::read_unaligned(MEM.add(a as usize) as *const u8) as u32 }
#[inline(always)]
pub unsafe fn mem_u16(a: u32) -> u32 { ptr::read_unaligned(MEM.add(a as usize) as *const u16) as u32 }
#[inline(always)]
pub unsafe fn mem_u32(a: u32) -> u32 { ptr::read_unaligned(MEM.add(a as usize) as *const u32) }
#[inline(always)]
pub unsafe fn mem_u64(a: u32) -> u64 { ptr::read_unaligned(MEM.add(a as usize) as *const u64) }
#[inline(always)]
pub unsafe fn mem_f32(a: u32) -> f32 { ptr::read_unaligned(MEM.add(a as usize) as *const f32) }
#[inline(always)]
pub unsafe fn mem_f64(a: u32) -> f64 { ptr::read_unaligned(MEM.add(a as usize) as *const f64) }
#[inline(always)]
pub unsafe fn mem_set_u8(a: u32, v: u8) { ptr::write_unaligned(MEM.add(a as usize) as *mut u8, v) }
#[inline(always)]
pub unsafe fn mem_set_u16(a: u32, v: u16) { ptr::write_unaligned(MEM.add(a as usize) as *mut u16, v) }
#[inline(always)]
pub unsafe fn mem_set_u32(a: u32, v: u32) { ptr::write_unaligned(MEM.add(a as usize) as *mut u32, v) }
#[inline(always)]
pub unsafe fn mem_set_u64(a: u32, v: u64) { ptr::write_unaligned(MEM.add(a as usize) as *mut u64, v) }
#[inline(always)]
pub unsafe fn mem_set_f32(a: u32, v: f32) { ptr::write_unaligned(MEM.add(a as usize) as *mut f32, v) }
#[inline(always)]
pub unsafe fn mem_set_f64(a: u32, v: f64) { ptr::write_unaligned(MEM.add(a as usize) as *mut f64, v) }
"""


def write_all(prog, funcs, out, chunk=120, header="src/legacy_c/x86rt.h"):
    os.makedirs(out, exist_ok=True)
    protos = parse_protos(header)
    # The header has inline bodies and a few repeated declarations; keep the
    # richest signature for each symbol so the extern block stays valid.
    unique = {}
    for ret, name, params in protos:
        if name not in unique or len(params) > len(unique[name][2]):
            unique[name] = (ret, name, params)
    inline = {
        "x86_adc", "x86_add", "x86_and", "x86_bt", "x86_bts", "x86_cmp",
        "x86_dec", "x86_imul2", "x86_inc", "x86_jump", "x86_neg", "x86_or",
        "x86_peek32", "x86_push32", "x86_r8", "x86_r8_set", "x86_rcr",
        "x86_ret_from", "x86_rol", "x86_ror", "x86_sar", "x86_sbb",
        "x86_shl", "x86_shld", "x86_shr", "x86_shrd", "x86_signext",
        "x86_sub", "x86_test", "x86_xor",
    }
    decls = []
    wrappers = []
    for ret, name, params in sorted(unique.values(), key=lambda p: p[1]):
        # C promotes u16 returns to int in expressions; declare them as u32 so
        # generated bitwise/arithmetic code type-checks without extra casts.
        if ret == "u16":
            ret = "u32"
        # C's default argument promotions pass u8/u16 as int; declare extern
        # parameters as u32 so generated expressions type-check unchanged.
        args = ", ".join("%s: %s" % (n, "u32" if t in ("u8", "u16") else t)
                         for n, t in params)
        extern_name = "x86_pinsrw_raw" if name == "x86_pinsrw" else name
        if name in inline:
            extern_name = "oto_" + name
        decls.append("    pub fn %s(%s)%s;" % (extern_name, args, "" if ret == "()" else " -> " + ret))
        if name in inline:
            call = ", ".join(n for n, _t in params)
            suffix = "" if ret == "()" else " -> " + ret
            wrappers.append("pub unsafe fn %s(%s)%s { %s(%s) }"
                            % (name, args, suffix, extern_name, call))
    with open(os.path.join(out, "runtime.rs"), "w") as fh:
        fh.write(RUNTIME_HEADER % "\n".join(decls))
        for wrapper in wrappers:
            fh.write(wrapper + "\n")

    table = {f.entry: (f.entry, 0) for f in funcs}
    modules = []
    for i in range(0, len(funcs), chunk):
        part = funcs[i:i + chunk]
        name = "gen_%03d" % (i // chunk)
        em = RustEmitter(prog)
        body = []
        for f in part:
            start = len(em.out)
            conts = em.function(f)
            body.extend(em.out[start:])
            for addr, cid in conts.items():
                if addr not in table:
                    table[addr] = (f.entry, cid)
        with open(os.path.join(out, name + ".rs"), "w") as fh:
            fh.write("use crate::runtime::*;\n\n" + "\n".join(body))
        modules.append(name)

    with open(os.path.join(out, "lib.rs"), "w") as fh:
        fh.write("// Generated by rust_emit.py - do not edit.\n")
        fh.write("#![allow(unused_parens, unused_labels, unused_variables, non_snake_case, dead_code)]\n")
        fh.write("pub mod runtime;\n")
        for name in modules:
            fh.write("mod %s;\n" % name)
        for name in modules:
            fh.write("pub use %s::*;\n" % name)
        fh.write("\n#[repr(C)]\nstruct X86Entry {\n    addr: u32,\n    cont: u16,\n    func: Option<unsafe extern \"C\" fn()>,\n}\n")
        fh.write("unsafe impl Sync for X86Entry {}\n")
        fh.write("\n#[unsafe(no_mangle)]\npub static x86_entries: [X86Entry; %d] = [\n" % len(table))
        names = {f.entry: f.name for f in funcs}
        for addr in sorted(table):
            owner, cont = table[addr]
            fh.write("  X86Entry { addr: 0x%08xu32, cont: %du16, func: Some(%s) },\n"
                     % (addr, cont, names[owner]))
        fh.write("];\n")
        fh.write("#[unsafe(no_mangle)]\npub static x86_entry_count: u32 = %d;\n" % len(table))
    with open(os.path.join(out, "Cargo.toml"), "w") as fh:
        fh.write('[package]\nname = "otomedius-gen"\nversion = "0.1.0"\nedition = "2021"\n\n')
        fh.write('[lib]\nname = "otomedius_gen"\npath = "lib.rs"\ncrate-type = ["staticlib"]\n\n')
        # Opt-level 1 keeps LLVM's peak RSS low enough for this VM; the
        # hand-written native layer still builds at -O2.
        fh.write('[profile.release]\nopt-level = 1\ndebug = false\nlto = false\ncodegen-units = 256\npanic = "abort"\n')
    return len(modules), len(table)
