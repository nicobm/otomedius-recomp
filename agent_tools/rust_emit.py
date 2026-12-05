"""x86 -> Rust emitter for the Otomedius recompiler.

It consumes the shared `Program`/`Func`/`Block` instruction IR (`x86_ir.py`)
and renders each function as a Rust `loop`/`match` state machine.  The
generated crate exposes one `#[unsafe(no_mangle)] extern "C" fn` per recompiled
entry point and links against the runtime static library.
"""

import os
import re

import x86_ir
import xdis

CAST = {
    "uint8_t": "u8", "uint16_t": "u16", "uint32_t": "u32", "uint64_t": "u64",
    "int8_t": "i8", "int16_t": "i16", "int32_t": "i32", "int64_t": "i64",
    "int": "i32", "double": "f64", "float": "f32",
}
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
    """Make source truthiness explicit: u8 flags/integers become `x != 0`."""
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
    """Render a source expression/statement with Rust syntax."""
    s = s.replace("cpu->", "cpu.")
    # Address-of becomes a mutable borrow (cpu fields and local variables).
    s = re.sub(r"&cpu\.(\w+)", r"&mut cpu.\1", s)
    s = re.sub(r"&(?!mut\b)([A-Za-z_]\w*)", r"&mut \1", s)
    # Flags are u8 fields; the source `!flag` is a boolean test.  A bare flag used as
    # the whole `if` condition is handled in convert_line (comparisons between
    # two flags must stay as they are).
    s = re.sub(r"!cpu\.(\w+)", r"cpu.\1 == 0", s)
    # Inline `if (...) {` on the same line as other statements.
    s = re.sub(r"if \((.*?)\) \{", lambda m: "if " + boolify(m.group(1)) + " {", s)
    # The source `u` suffix is not a Rust literal suffix (Rust needs u32/u64).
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
    # Null-terminated literals are pointers; Rust literals are &str.
    s = re.sub(r'"((?:[^"\\]|\\.)*)"', r'b"\1\\0".as_ptr() as *const i8', s)
    # Source bitwise NOT is Rust `!` (`!=` is unaffected); Rust has no ++/--.
    s = s.replace("~", "!")
    s = re.sub(r"(\w+(?:\[[^\]]*\])?)--", r"\1 -= 1", s)
    s = re.sub(r"(\w+(?:\[[^\]]*\])?)\+\+", r"\1 += 1", s)
    # Source ternary -> if/else.  Conds often contain nested parentheses, so scan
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
        self.emitter = x86_ir.Emitter(prog)
        self.out = []
        # Fall-through edges that leave a function need a dispatch-table entry:
        # they are not branch targets and discovery never traced them as entries.
        self.fallthroughs = set()
        self.owner_by_addr = {}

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
            cid = blocks["%08x" % blk.start]
            for addr, insn in blk.insns:
                # Remember which function/block every emitted address belongs
                # to, so a fall-through into the middle of a block can be
                # registered with the right continuation in write_all().
                self.owner_by_addr[addr] = (fn.entry, cid)
                for line in self.emitter.translate(fn, insn, own):
                    rust = convert_line(line, blocks)
                    if rust is not None:
                        self.out.append("        " + rust)
            # The source falls through into the next labelled block by order;
            # the structured Rust loop needs that transition made explicit.
            if blk.insns:
                last = blk.insns[-1][1]
                if last.mnemonic not in ("call", "jmp", "ret", "retf", "iret",
                                         "iretd", "hlt", "ud2") and last.mnemonic not in xdis.COND_JUMPS:
                    nxt = last.addr + last.size
                    # `blocks` is keyed by "%08x" strings, not integers.
                    if "%08x" % nxt in blocks:
                        self.out.append("        { block = %d; continue 'blocks; }"
                                        % blocks["%08x" % nxt])
                    else:
                        self.fallthroughs.add(nxt)
                        self.out.append("        cpu.eip = 0x%xu32; return;" % nxt)
            self.out.append("      }")
        self.out.append("      _ => unreachable!(),")
        self.out.append("    }")
        self.out.append("  }")
        self.out.append("}")
        self.out.append("")
        return cont_of



# The generated crate's ABI surface.  It was formerly parsed out of a header;
# it now lives here so the Rust emitter is the single source of truth.  These
# declarations must match the symbols exported by `src/x86rt_wrappers.rs`,
# `src/x87.rs` and `src/exports.rs`.
RUNTIME_EXTERNS = """    pub fn oto_x86_adc(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32;
    pub fn oto_x86_add(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32;
    pub fn oto_x86_and(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32;
    pub fn x86_bad_cont(r#fn: u32);
    pub fn x86_bad_target(addr: u32);
    pub fn oto_x86_bt(c: *mut Cpu, a: u32, bit: u32, size: i32) -> u32;
    pub fn oto_x86_bts(c: *mut Cpu, a: u32, bit: u32, size: i32) -> u32;
    pub fn x86_call_stdcall(target: u32, args: *mut u32, nargs: i32) -> u32;
    pub fn oto_x86_cmp(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32;
    pub fn x86_cpu() -> *mut Cpu;
    pub fn x86_cpuid(c: *mut Cpu);
    pub fn x86_d2i(bits: u64) -> u32;
    pub fn oto_x86_dec(c: *mut Cpu, a: u32, size: i32) -> u32;
    pub fn x86_dispatch(addr: u32);
    pub fn x86_dispatch_count() -> u64;
    pub fn x86_div(c: *mut Cpu, src: u32, size: i32);
    pub fn x86_enter_frame(c: *mut Cpu, size: u32, level: u32);
    pub fn x86_f2xm1(c: *mut Cpu);
    pub fn x86_fabs(c: *mut Cpu);
    pub fn x86_fchs(c: *mut Cpu);
    pub fn x86_fcos(c: *mut Cpu);
    pub fn x86_fild(c: *mut Cpu, ea: u32, bits: i32);
    pub fn x86_fist_mem(c: *mut Cpu, ea: u32, bits: i32, pop: i32);
    pub fn x86_fld(c: *mut Cpu, v: f64);
    pub fn x86_fld_const(c: *mut Cpu, which: i32);
    pub fn x86_fld_mem(c: *mut Cpu, ea: u32, bits: i32);
    pub fn x86_fld_st(c: *mut Cpu, i: i32);
    pub fn x86_fldcw(c: *mut Cpu, cw: u32);
    pub fn x86_fldenv(c: *mut Cpu, ea: u32);
    pub fn x86_fpatan(c: *mut Cpu);
    pub fn x86_fprem(c: *mut Cpu);
    pub fn x86_fptan(c: *mut Cpu);
    pub fn x86_fpu_arith(c: *mut Cpu, op: i32, a: i32, b: i32, rev: i32, pop: i32);
    pub fn x86_fpu_arith_mem(c: *mut Cpu, op: i32, ea: u32, bits: i32, rev: i32, pop: i32);
    pub fn x86_fpu_cmp(c: *mut Cpu, i: i32, pop2: i32);
    pub fn x86_fpu_cmp_mem(c: *mut Cpu, ea: u32, bits: i32, pop: i32);
    pub fn x86_fpu_sw(c: *mut Cpu) -> u32;
    pub fn x86_frndint(c: *mut Cpu);
    pub fn x86_frstor(c: *mut Cpu, ea: u32);
    pub fn x86_fs_read16(c: *mut Cpu, ea: u32) -> u32;
    pub fn x86_fs_read32(c: *mut Cpu, ea: u32) -> u32;
    pub fn x86_fs_read8(c: *mut Cpu, ea: u32) -> u32;
    pub fn x86_fs_write16(c: *mut Cpu, ea: u32, v: u32);
    pub fn x86_fs_write32(c: *mut Cpu, ea: u32, v: u32);
    pub fn x86_fs_write8(c: *mut Cpu, ea: u32, v: u32);
    pub fn x86_fsave(c: *mut Cpu, ea: u32);
    pub fn x86_fscale(c: *mut Cpu);
    pub fn x86_fsin(c: *mut Cpu);
    pub fn x86_fsqrt(c: *mut Cpu);
    pub fn x86_fst_mem(c: *mut Cpu, ea: u32, bits: i32, pop: i32);
    pub fn x86_fst_st(c: *mut Cpu, i: i32, pop: i32);
    pub fn x86_fstenv(c: *mut Cpu, ea: u32);
    pub fn x86_fxam(c: *mut Cpu);
    pub fn x86_fxch(c: *mut Cpu, i: i32);
    pub fn x86_fxtract(c: *mut Cpu);
    pub fn x86_fyl2x(c: *mut Cpu);
    pub fn x86_gs_read16(c: *mut Cpu, ea: u32) -> u32;
    pub fn x86_gs_read32(c: *mut Cpu, ea: u32) -> u32;
    pub fn x86_gs_read8(c: *mut Cpu, ea: u32) -> u32;
    pub fn x86_gs_write16(c: *mut Cpu, ea: u32, v: u32);
    pub fn x86_gs_write32(c: *mut Cpu, ea: u32, v: u32);
    pub fn x86_gs_write8(c: *mut Cpu, ea: u32, v: u32);
    pub fn x86_i2d(v: u32) -> f64;
    pub fn x86_idiv(c: *mut Cpu, src: u32, size: i32);
    pub fn x86_imul1(c: *mut Cpu, src: u32, size: i32);
    pub fn oto_x86_imul2(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32;
    pub fn oto_x86_inc(c: *mut Cpu, a: u32, size: i32) -> u32;
    pub fn x86_is_native_thunk(addr: u32) -> i32;
    pub fn oto_x86_jump(c: *mut Cpu, target: u32);
    pub fn x86_lahf(c: *mut Cpu);
    pub fn x86_leave(c: *mut Cpu);
    pub fn x86_mask(v: u32, size: i32) -> u32;
    pub fn x86_mul(c: *mut Cpu, src: u32, size: i32);
    pub fn x86_native_call(slot: u32);
    pub fn x86_native_entry(thunk: u32) -> u32;
    pub fn x86_native_invoke(thunk: u32);
    pub fn x86_native_register(nargs: i32) -> u32;
    pub fn x86_native_tail(slot: u32);
    pub fn oto_x86_neg(c: *mut Cpu, a: u32, size: i32) -> u32;
    pub fn oto_x86_or(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32;
    pub fn x86_parity(c: *mut Cpu, v: u32);
    pub fn oto_x86_peek32(c: *mut Cpu) -> u32;
    pub fn x86_pextrw(c: *mut Cpu, r: i32, idx: i32) -> u32;
    pub fn x86_pinsrw_raw(c: *mut Cpu, r: i32, idx: i32, v: u64);
    pub fn x86_pmaddwd(c: *mut Cpu, r: i32, v: u64);
    pub fn x86_pmaxsw(c: *mut Cpu, r: i32, v: u64);
    pub fn x86_pminsw(c: *mut Cpu, r: i32, v: u64);
    pub fn x86_pmovmskb(c: *mut Cpu, r: i32) -> u32;
    pub fn x86_pmulhw(c: *mut Cpu, r: i32, v: u64);
    pub fn x86_pop32(c: *mut Cpu, dst: *mut u32);
    pub fn x86_popad(c: *mut Cpu);
    pub fn x86_popfd(c: *mut Cpu);
    pub fn x86_pshufd(c: *mut Cpu, r: i32, imm: i32, src_lo: u64, src_hi: u64);
    pub fn x86_pslld(c: *mut Cpu, r: i32, cnt: i32);
    pub fn x86_psllq(c: *mut Cpu, r: i32, cnt: i32);
    pub fn x86_psllw(c: *mut Cpu, r: i32, cnt: i32);
    pub fn x86_psrad(c: *mut Cpu, r: i32, cnt: i32);
    pub fn x86_psraw(c: *mut Cpu, r: i32, cnt: i32);
    pub fn x86_psrld(c: *mut Cpu, r: i32, cnt: i32);
    pub fn x86_psrlq(c: *mut Cpu, r: i32, cnt: i32);
    pub fn x86_psrlw(c: *mut Cpu, r: i32, cnt: i32);
    pub fn oto_x86_push32(c: *mut Cpu, v: u32);
    pub fn x86_pushad(c: *mut Cpu);
    pub fn x86_pushfd(c: *mut Cpu);
    pub fn oto_x86_r8(c: *mut Cpu, i: i32) -> u32;
    pub fn oto_x86_r8_set(c: *mut Cpu, i: i32, v: u32);
    pub fn x86_rcl(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32;
    pub fn oto_x86_rcr(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32;
    pub fn x86_rdtsc(c: *mut Cpu);
    pub fn oto_x86_ret_from(c: *mut Cpu, at: u32) -> u32;
    pub fn x86_retaddr(c: *mut Cpu) -> u32;
    pub fn oto_x86_rol(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32;
    pub fn oto_x86_ror(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32;
    pub fn x86_run();
    pub fn x86_sahf(c: *mut Cpu);
    pub fn oto_x86_sar(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32;
    pub fn oto_x86_sbb(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32;
    pub fn x86_shadow_pop(c: *mut Cpu) -> u32;
    pub fn x86_shadow_push(c: *mut Cpu, ret: u32);
    pub fn oto_x86_shl(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32;
    pub fn oto_x86_shld(c: *mut Cpu, d: u32, s: u32, cnt: u32, size: i32) -> u32;
    pub fn oto_x86_shr(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32;
    pub fn oto_x86_shrd(c: *mut Cpu, d: u32, s: u32, cnt: u32, size: i32) -> u32;
    pub fn x86_shufpd(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64, imm: i32);
    pub fn oto_x86_signext(v: u32, bits: i32) -> u32;
    pub fn x86_sqrt(bits: u64) -> f64;
    pub fn x86_sse_comis(c: *mut Cpu, a: u64, b: u64);
    pub fn x86_sse_copy(c: *mut Cpu, d: i32, s: i32, size: i32);
    pub fn x86_sse_intop(c: *mut Cpu, r: i32, v: u64, op: i32);
    pub fn x86_sse_padd(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64, dwords: i32, sub: i32);
    pub fn x86_sse_load(c: *mut Cpu, ea: u32, size: i32) -> u64;
    pub fn x86_sse_load_xmm(c: *mut Cpu, r: i32, ea: u32, size: i32);
    pub fn x86_sse_setop(c: *mut Cpu, r: i32, size: i32, a: u64, b: u64, op: i32);
    pub fn x86_sse_store_xmm(c: *mut Cpu, r: i32, ea: u32, size: i32);
    pub fn x86_sse_unpck(c: *mut Cpu, r: i32, v: u64, high: i32, dwords: i32);
    pub fn x86_st_get(c: *mut Cpu, i: i32) -> f64;
    pub fn x86_string(c: *mut Cpu, kind: i32, size: i32, rep: i32);
    pub fn oto_x86_sub(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32;
    pub fn x86_szp(c: *mut Cpu, v: u32, size: i32);
    pub fn oto_x86_test(c: *mut Cpu, a: u32, b: u32, size: i32);
    pub fn x86_trace_dump();
    pub fn x86_unimpl(c: *mut Cpu, addr: u32, what: *const i8);
    pub fn x86_verbose_level() -> i32;
    pub fn x86_xmm_copy(c: *mut Cpu, d: i32, s: i32, size: i32);
    pub fn x86_xmm_get(c: *mut Cpu, r: i32, size: i32) -> u64;
    pub fn x86_xmm_get64(c: *mut Cpu, r: i32, half: i32) -> u64;
    pub fn x86_xmm_lo32(c: *mut Cpu, r: i32) -> u32;
    pub fn x86_xmm_set(c: *mut Cpu, r: i32, size: i32, v: u64);
    pub fn x86_xmm_set64(c: *mut Cpu, r: i32, half: i32, v: u64);
    pub fn x86_xmm_set_lo32(c: *mut Cpu, r: i32, v: u32);
    pub fn x86_xmm_zero(c: *mut Cpu, r: i32);
    pub fn oto_x86_xor(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32;
"""

# Forwarders for the helpers that used to be header inlines.  The generated
# code keeps calling `x86_*`; each one dispatches to the Rust implementation.
RUNTIME_INLINE = """pub unsafe fn x86_adc(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32 { oto_x86_adc(c, a, b, size) }
pub unsafe fn x86_add(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32 { oto_x86_add(c, a, b, size) }
pub unsafe fn x86_and(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32 { oto_x86_and(c, a, b, size) }
pub unsafe fn x86_bt(c: *mut Cpu, a: u32, bit: u32, size: i32) -> u32 { oto_x86_bt(c, a, bit, size) }
pub unsafe fn x86_bts(c: *mut Cpu, a: u32, bit: u32, size: i32) -> u32 { oto_x86_bts(c, a, bit, size) }
// The runtime has no btr/btc export; reuse bt() to set CF from the old bit and
// compute the value the emitter writes back to the r/m operand.
pub unsafe fn x86_btr(c: *mut Cpu, a: u32, bit: u32, size: i32) -> u32 {
    let _ = oto_x86_bt(c, a, bit, size);
    a & !(1u32 << (bit & ((size * 8) as u32 - 1)))
}
pub unsafe fn x86_btc(c: *mut Cpu, a: u32, bit: u32, size: i32) -> u32 {
    let _ = oto_x86_bt(c, a, bit, size);
    a ^ (1u32 << (bit & ((size * 8) as u32 - 1)))
}
pub unsafe fn x86_cmp(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32 { oto_x86_cmp(c, a, b, size) }
pub unsafe fn x86_dec(c: *mut Cpu, a: u32, size: i32) -> u32 { oto_x86_dec(c, a, size) }
pub unsafe fn x86_imul2(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32 { oto_x86_imul2(c, a, b, size) }
pub unsafe fn x86_inc(c: *mut Cpu, a: u32, size: i32) -> u32 { oto_x86_inc(c, a, size) }
pub unsafe fn x86_jump(c: *mut Cpu, target: u32) { oto_x86_jump(c, target) }
pub unsafe fn x86_neg(c: *mut Cpu, a: u32, size: i32) -> u32 { oto_x86_neg(c, a, size) }
pub unsafe fn x86_or(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32 { oto_x86_or(c, a, b, size) }
pub unsafe fn x86_peek32(c: *mut Cpu) -> u32 { oto_x86_peek32(c) }
pub unsafe fn x86_push32(c: *mut Cpu, v: u32) { oto_x86_push32(c, v) }
pub unsafe fn x86_r8(c: *mut Cpu, i: i32) -> u32 { oto_x86_r8(c, i) }
pub unsafe fn x86_r8_set(c: *mut Cpu, i: i32, v: u32) { oto_x86_r8_set(c, i, v) }
pub unsafe fn x86_rcr(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32 { oto_x86_rcr(c, a, cnt, size) }
pub unsafe fn x86_ret_from(c: *mut Cpu, at: u32) -> u32 { oto_x86_ret_from(c, at) }
pub unsafe fn x86_rol(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32 { oto_x86_rol(c, a, cnt, size) }
pub unsafe fn x86_ror(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32 { oto_x86_ror(c, a, cnt, size) }
pub unsafe fn x86_sar(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32 { oto_x86_sar(c, a, cnt, size) }
pub unsafe fn x86_sbb(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32 { oto_x86_sbb(c, a, b, size) }
pub unsafe fn x86_shl(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32 { oto_x86_shl(c, a, cnt, size) }
pub unsafe fn x86_shld(c: *mut Cpu, d: u32, s: u32, cnt: u32, size: i32) -> u32 { oto_x86_shld(c, d, s, cnt, size) }
pub unsafe fn x86_shr(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32 { oto_x86_shr(c, a, cnt, size) }
pub unsafe fn x86_shrd(c: *mut Cpu, d: u32, s: u32, cnt: u32, size: i32) -> u32 { oto_x86_shrd(c, d, s, cnt, size) }
pub unsafe fn x86_signext(v: u32, bits: i32) -> u32 { oto_x86_signext(v, bits) }
pub unsafe fn x86_sub(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32 { oto_x86_sub(c, a, b, size) }
pub unsafe fn x86_test(c: *mut Cpu, a: u32, b: u32, size: i32) { oto_x86_test(c, a, b, size) }
pub unsafe fn x86_xor(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32 { oto_x86_xor(c, a, b, size) }
"""

RUNTIME_HEADER = """// Generated by rust_emit.py - do not edit.
#![allow(non_snake_case, dead_code)]

use core::ffi::c_void;
use std::ptr;

pub const X86_RET_SENTINEL: u32 = 0xFFFFFFF1;

// The 80-bit extended type is 16-byte aligned; Rust [u8;16] is not. Mirror it so every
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

// PINSRW's r/m16 source is promoted to u32 for register operands, but a memory
// operand comes from x86_sse_load() as u64.  Accept both widths so the emitted
// call type-checks in either case.
pub trait PinsrwSrc {
    fn pinsrw_bits(self) -> u64;
}
impl PinsrwSrc for u32 {
    fn pinsrw_bits(self) -> u64 { self as u64 }
}
impl PinsrwSrc for u64 {
    fn pinsrw_bits(self) -> u64 { self }
}
#[inline(always)]
pub unsafe fn x86_pinsrw<S: PinsrwSrc>(c: *mut Cpu, r: i32, idx: i32, v: S) {
    x86_pinsrw_raw(c, r, idx, v.pinsrw_bits())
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


def write_all(prog, funcs, out, chunk=120):
    os.makedirs(out, exist_ok=True)
    with open(os.path.join(out, "runtime.rs"), "w") as fh:
        fh.write(RUNTIME_HEADER % RUNTIME_EXTERNS)
        fh.write(RUNTIME_INLINE)
        fh.write("\n")

    table = {f.entry: (f.entry, 0) for f in funcs}
    modules = []
    all_fallthroughs = set()
    owner_by_addr = {}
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
        all_fallthroughs.update(em.fallthroughs)
        owner_by_addr.update(em.owner_by_addr)
        with open(os.path.join(out, name + ".rs"), "w") as fh:
            fh.write("use crate::runtime::*;\n\n" + "\n".join(body))
        modules.append(name)

    # A block that runs off the end of its function sets eip to the next
    # address; that address may be an instruction inside another function's
    # block, which discovery never made an entry point.  Register it with the
    # owning function and the continuation of the block that contains it, so
    # find_entry() resumes there instead of reporting a bad target.
    for addr in sorted(all_fallthroughs):
        if addr not in table and addr in owner_by_addr:
            table[addr] = owner_by_addr[addr]

    with open(os.path.join(out, "lib.rs"), "w") as fh:
        fh.write("// Generated by rust_emit.py - do not edit.\n")
        fh.write("#![allow(unused_parens, unused_labels, unused_variables, unused_mut, unused_assignments, non_snake_case, dead_code, private_interfaces, unused_comparisons, unreachable_code)]\n")
        fh.write("pub mod runtime;\n")
        for name in modules:
            fh.write("mod %s;\n" % name)
        for name in modules:
            fh.write("pub use %s::*;\n" % name)
        fh.write("\n#[repr(C)]\npub struct X86Entry {\n    addr: u32,\n    cont: u16,\n    func: Option<unsafe extern \"C\" fn()>,\n}\n")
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
