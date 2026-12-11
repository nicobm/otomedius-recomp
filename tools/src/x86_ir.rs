//! Instruction IR shared by the recompiler front end and the Rust emitter.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::pe::ImportSym;
use crate::xdis::{is_cond_jump, Insn, Operand, Program};

pub const REG32: &[&str] = &["eax", "ecx", "edx", "ebx", "esp", "ebp", "esi", "edi"];
pub const REG16: &[&str] = &["ax", "cx", "dx", "bx", "sp", "bp", "si", "di"];
pub const REG8: &[&str] = &["al", "cl", "dl", "bl", "ah", "ch", "dh", "bh"];
pub const XMM: &[&str] = &[
    "xmm0", "xmm1", "xmm2", "xmm3", "xmm4", "xmm5", "xmm6", "xmm7",
];
pub const SEGS: &[&str] = &["es", "cs", "ss", "ds", "fs", "gs"];

fn ctype(size: usize) -> &'static str {
    match size {
        1 => "uint8_t",
        2 => "uint16_t",
        4 => "uint32_t",
        8 => "uint64_t",
        _ => "uint32_t",
    }
}

fn cc_expr(cc: &str) -> Option<&'static str> {
    Some(match cc {
        "o" => "cpu->of",
        "no" => "!cpu->of",
        "b" | "c" | "nae" => "cpu->cf",
        "ae" | "nb" | "nc" => "!cpu->cf",
        "e" | "z" => "cpu->zf",
        "ne" | "nz" => "!cpu->zf",
        "be" | "na" => "(cpu->cf || cpu->zf)",
        "a" | "nbe" => "(!cpu->cf && !cpu->zf)",
        "s" => "cpu->sf",
        "ns" => "!cpu->sf",
        "p" | "pe" => "cpu->pf",
        "np" | "po" => "!cpu->pf",
        "l" | "nge" => "(cpu->sf != cpu->of)",
        "ge" | "nl" => "cpu->sf == cpu->of",
        "le" | "ng" => "(cpu->zf || (cpu->sf != cpu->of))",
        "g" | "nle" => "(!cpu->zf && cpu->sf == cpu->of)",
        _ => return None,
    })
}

fn jcc_expr(m: &str) -> Option<&'static str> {
    match m {
        "jecxz" => Some("cpu->ecx == 0"),
        "jcxz" => Some("(cpu->ecx & 0xffffu) == 0"),
        _ => m.strip_prefix('j').and_then(cc_expr),
    }
}

fn alu_fn(m: &str) -> Option<&'static str> {
    Some(match m {
        "add" => "x86_add",
        "or" => "x86_or",
        "adc" => "x86_adc",
        "sbb" => "x86_sbb",
        "and" => "x86_and",
        "sub" => "x86_sub",
        "xor" => "x86_xor",
        "cmp" => "x86_cmp",
        _ => return None,
    })
}

fn unary_fn(m: &str) -> Option<&'static str> {
    Some(match m {
        "inc" => "x86_inc",
        "dec" => "x86_dec",
        "neg" => "x86_neg",
        _ => return None,
    })
}

fn is_shift(m: &str) -> bool {
    matches!(
        m,
        "shl" | "sal" | "shr" | "sar" | "rol" | "ror" | "rcl" | "rcr"
    )
}

fn string_id(m: &str) -> Option<i32> {
    Some(match m {
        "movs" => 0,
        "stos" => 1,
        "lods" => 2,
        "cmps" => 3,
        "scas" => 4,
        _ => return None,
    })
}

fn sse_fp_op(m: &str) -> Option<i32> {
    Some(match m {
        "addsd" | "addss" | "addpd" => 0,
        "subsd" | "subss" | "subpd" => 1,
        "mulsd" | "mulss" | "mulpd" => 2,
        "divsd" | "divss" | "divpd" => 3,
        "andpd" => 4,
        "andnpd" => 5,
        "orpd" => 6,
        "xorpd" => 7,
        _ => return None,
    })
}

fn c_u(v: u32, size: usize) -> String {
    let masked = if size >= 4 {
        v
    } else {
        v & ((1u32 << (size * 8)) - 1)
    };
    format!("0x{masked:x}u")
}

fn st_index(op: &Operand) -> Option<usize> {
    let Operand::Reg { name, .. } = op else {
        return None;
    };
    if name == "st" {
        return Some(0);
    }
    name.strip_prefix("st(")
        .and_then(|s| s.strip_suffix(')'))
        .and_then(|d| d.parse().ok())
}

fn ia_addr(op: &Operand) -> Option<u32> {
    let Operand::Mem {
        disp,
        size,
        base,
        index,
        ..
    } = op
    else {
        return None;
    };
    if base.is_some() || index.is_some() || *size != 4 {
        return None;
    }
    Some(*disp)
}

#[derive(Debug, Clone)]
pub struct Block {
    pub start: u32,
    pub insns: Vec<(u32, Insn)>,
}

#[derive(Debug, Clone)]
pub struct Func {
    pub entry: u32,
    pub addrs: Vec<u32>,
    pub name: String,
    pub blocks: Vec<Block>,
}

impl Func {
    pub fn new(entry: u32, prog: &Program) -> Self {
        let mut addrs: Vec<u32> = prog
            .funcs
            .get(&entry)
            .map(|s| s.iter().copied().collect())
            .unwrap_or_default();
        addrs.sort_unstable();
        Self {
            entry,
            addrs,
            name: format!("fn_{entry:08x}"),
            blocks: Vec::new(),
        }
    }

    pub fn split(&mut self, prog: &Program) {
        let insns: Vec<(u32, &Insn)> = self.addrs.iter().map(|&a| (a, &prog.insns[&a])).collect();
        let index: HashMap<u32, usize> =
            insns.iter().enumerate().map(|(i, &(a, _))| (a, i)).collect();
        let mut leaders = BTreeSet::new();
        if index.contains_key(&self.entry) {
            leaders.insert(self.entry);
        }
        for &a in &prog.extra_leaders {
            if index.contains_key(&a) {
                leaders.insert(a);
            }
        }
        for &(a, i) in &insns {
            let m = i.mnemonic.as_str();
            let nxt = a + i.size;
            if m == "call" || is_cond_jump(m) || m == "jmp" {
                if index.contains_key(&nxt) {
                    leaders.insert(nxt);
                }
                if let Some(Operand::Imm { val, .. }) = i.ops.first() {
                    if index.contains_key(val) {
                        leaders.insert(*val);
                    }
                }
                if let Some(tbl) = prog.jt_targets.get(&a) {
                    for &tt in tbl {
                        if index.contains_key(&tt) {
                            leaders.insert(tt);
                        }
                    }
                }
            }
        }

        self.blocks.clear();
        for &s in &leaders {
            let mut body = Vec::new();
            let mut a = s;
            while let Some(&idx) = index.get(&a) {
                let (ai, ins) = insns[idx];
                body.push((ai, ins.clone()));
                let nxt = ai + ins.size;
                let m = ins.mnemonic.as_str();
                if matches!(
                    m,
                    "call" | "jmp" | "ret" | "retf" | "iret" | "iretd" | "hlt" | "ud2"
                ) || is_cond_jump(m)
                {
                    break;
                }
                if leaders.contains(&nxt) {
                    break;
                }
                a = nxt;
            }
            self.blocks.push(Block {
                start: s,
                insns: body,
            });
        }
    }
}

pub struct Emitter<'a> {
    pub prog: &'a Program,
    pub unhandled: HashMap<String, usize>,
    pub imp_slots: HashMap<u32, (String, String)>,
}

impl<'a> Emitter<'a> {
    pub fn new(prog: &'a Program) -> Self {
        let mut imp_slots = HashMap::new();
        for (dll, funcs) in prog.pe.imports() {
            for (sym, slot, _) in funcs {
                let name = match sym {
                    ImportSym::Ordinal(ord) => format!("#{ord}"),
                    ImportSym::Name(n) => n,
                };
                imp_slots.insert(prog.base + slot, (dll.clone(), name));
            }
        }
        Self {
            prog,
            unhandled: HashMap::new(),
            imp_slots,
        }
    }

    pub fn ea(&self, op: &Operand) -> String {
        let Operand::Mem {
            disp,
            base,
            index,
            scale,
            ..
        } = op
        else {
            return "0x0u".into();
        };
        let mut parts = Vec::new();
        if let Some(b) = base {
            parts.push(format!("cpu->{b}"));
        }
        if let Some(idx) = index {
            if *scale == 1 {
                parts.push(format!("(uint32_t)cpu->{idx}"));
            } else {
                parts.push(format!("((uint32_t)cpu->{idx} * {scale})"));
            }
        }
        if *disp != 0 || parts.is_empty() {
            if parts.is_empty() {
                return format!("0x{disp:x}u");
            }
            parts.push(format!("0x{disp:x}u"));
        }
        format!("(uint32_t)({})", parts.join(" + "))
    }

    pub fn seg(&self, insn: &Insn) -> Option<&'static str> {
        for &p in &insn.raw {
            match p {
                0x64 => return Some("fs"),
                0x65 => return Some("gs"),
                0x26 => return Some("es"),
                0x2E => return Some("cs"),
                0x36 => return Some("ss"),
                0x3E => return Some("ds"),
                0x66 | 0x67 | 0xF0 | 0xF2 | 0xF3 => continue,
                _ => break,
            }
        }
        None
    }

    pub fn read(&self, insn: &Insn, op: &Operand, size_override: Option<usize>) -> String {
        let size = size_override.unwrap_or_else(|| {
            let s = op.size();
            if s == 0 { 4 } else { s }
        });
        match op {
            Operand::Reg { name, .. } => {
                let n = name.as_str();
                if REG32.contains(&n) {
                    return format!("(uint32_t)cpu->{n}");
                }
                if let Some(pos) = REG16.iter().position(|&r| r == n) {
                    return format!("(uint32_t)(cpu->{} & 0xFFFFu)", REG32[pos]);
                }
                if let Some(pos) = REG8.iter().position(|&r| r == n) {
                    return format!("x86_r8(cpu, {pos})");
                }
                if let Some(pos) = XMM.iter().position(|&r| r == n) {
                    return format!("x86_xmm_get(cpu, {pos}, {size})");
                }
                if let Some(i) = st_index(op) {
                    return format!("x86_st_get(cpu, {i})");
                }
                if let Some(pos) = SEGS.iter().position(|&r| r == n) {
                    return format!("(uint32_t)cpu->seg[{pos}]");
                }
                panic!("unhandled register {n}");
            }
            Operand::Imm { val, .. } => c_u(*val, size),
            Operand::Mem { .. } => {
                let ea = self.ea(op);
                match self.seg(insn) {
                    Some("fs") => format!("x86_fs_read{}(cpu, {ea})", size * 8),
                    Some("gs") => format!("x86_gs_read{}(cpu, {ea})", size * 8),
                    _ => format!("M{}({ea})", size * 8),
                }
            }
        }
    }

    pub fn write(
        &self,
        insn: &Insn,
        op: &Operand,
        expr: &str,
        size_override: Option<usize>,
    ) -> String {
        let size = size_override.unwrap_or_else(|| {
            let s = op.size();
            if s == 0 { 4 } else { s }
        });
        match op {
            Operand::Reg { name, .. } => {
                let n = name.as_str();
                if REG32.contains(&n) {
                    return match size {
                        4 => format!("cpu->{n} = (uint32_t)({expr});"),
                        2 => format!(
                            "cpu->{n} = (cpu->{n} & 0xFFFF0000u) | ((uint32_t)({expr}) & 0xFFFFu);"
                        ),
                        _ => format!(
                            "cpu->{n} = (cpu->{n} & 0xFFFFFF00u) | ((uint32_t)({expr}) & 0xFFu);"
                        ),
                    };
                }
                if let Some(pos) = REG16.iter().position(|&r| r == n) {
                    let r = REG32[pos];
                    return format!(
                        "cpu->{r} = (cpu->{r} & 0xFFFF0000u) | ((uint32_t)({expr}) & 0xFFFFu);"
                    );
                }
                if let Some(pos) = REG8.iter().position(|&r| r == n) {
                    return format!("x86_r8_set(cpu, {pos}, (uint32_t)({expr}));");
                }
                if let Some(pos) = XMM.iter().position(|&r| r == n) {
                    return format!("x86_xmm_set(cpu, {pos}, {size}, (uint64_t)({expr}));");
                }
                if let Some(pos) = SEGS.iter().position(|&r| r == n) {
                    return format!("cpu->seg[{pos}] = (uint16_t)({expr});");
                }
                panic!("unhandled register write {n}");
            }
            Operand::Mem { .. } => {
                let ea = self.ea(op);
                match self.seg(insn) {
                    Some(s @ ("fs" | "gs")) => {
                        format!("x86_{s}_write{}(cpu, {ea}, (uint32_t)({expr}));", size * 8)
                    }
                    _ => format!("M{}({ea}) = ({})({expr});", size * 8, ctype(size)),
                }
            }
            Operand::Imm { .. } => panic!("cannot write imm"),
        }
    }

    pub fn translate(&mut self, insn: &Insn, own: &HashSet<u32>) -> Vec<String> {
        let mut m = insn.mnemonic.as_str();
        let mut rep = 0;
        loop {
            if let Some(rest) = m.strip_prefix("lock ") {
                m = rest;
            } else if let Some(rest) = m.strip_prefix("rep ") {
                rep = 1;
                m = rest;
            } else if let Some(rest) = m.strip_prefix("repe ").or_else(|| m.strip_prefix("repz "))
            {
                rep = 1;
                m = rest;
            } else if let Some(rest) = m
                .strip_prefix("repne ")
                .or_else(|| m.strip_prefix("repnz "))
            {
                rep = 2;
                m = rest;
            } else {
                break;
            }
        }
        let ops = &insn.ops;
        let nxt = insn.next();
        let mut out = Vec::new();

        let go = |addr: u32, out: &mut Vec<String>| {
            if own.contains(&addr) {
                out.push(format!("goto L_{addr:08x};"));
            } else {
                out.push(format!("cpu->eip = 0x{addr:x}u; return;"));
            }
        };

        if let Some(afn) = alu_fn(m) {
            let size = non_zero(ops[0].size()).or_else(|| non_zero(ops[1].size())).unwrap_or(4);
            let a = self.read(insn, &ops[0], Some(size));
            let b = self.read(insn, &ops[1], Some(size));
            if m == "cmp" {
                out.push(format!("{afn}(cpu, {a}, {b}, {size});"));
            } else {
                let expr = format!("{afn}(cpu, {a}, {b}, {size})");
                out.push(self.write(insn, &ops[0], &expr, Some(size)));
            }
            return out;
        }

        if m == "test" {
            let size = non_zero(ops[0].size()).unwrap_or(4);
            out.push(format!(
                "x86_test(cpu, {}, {}, {size});",
                self.read(insn, &ops[0], Some(size)),
                self.read(insn, &ops[1], Some(size))
            ));
            return out;
        }

        if m == "mov" {
            let size = non_zero(ops[0].size()).or_else(|| non_zero(ops[1].size())).unwrap_or(4);
            let src = self.read(insn, &ops[1], Some(size));
            out.push(self.write(insn, &ops[0], &src, Some(size)));
            return out;
        }

        if m == "movzx" || m == "movsx" {
            let ssz = ops[1].size();
            let mut e = self.read(insn, &ops[1], Some(ssz));
            if m == "movsx" {
                if let Operand::Reg { name, .. } = &ops[1] {
                    if REG32.contains(&name.as_str()) {
                        out.push(self.write(insn, &ops[0], &e, Some(ops[0].size())));
                        return out;
                    }
                }
                e = format!("x86_signext({e}, {})", ssz * 8);
            }
            out.push(self.write(insn, &ops[0], &e, Some(ops[0].size())));
            return out;
        }

        if m == "lea" {
            let ea = self.ea(&ops[1]);
            let sz = non_zero(ops[0].size()).unwrap_or(4);
            out.push(self.write(insn, &ops[0], &ea, Some(sz)));
            return out;
        }

        if m == "xchg" {
            let size = non_zero(ops[0].size()).unwrap_or(4);
            out.push(format!(
                "{{ uint32_t a_ = {}, b_ = {};",
                self.read(insn, &ops[0], Some(size)),
                self.read(insn, &ops[1], Some(size))
            ));
            out.push(format!("  {}", self.write(insn, &ops[0], "b_", Some(size))));
            out.push(format!("  {} }}", self.write(insn, &ops[1], "a_", Some(size))));
            return out;
        }

        if let Some(ufn) = unary_fn(m) {
            let size = non_zero(ops[0].size()).unwrap_or(4);
            let expr = format!("{ufn}(cpu, {}, {size})", self.read(insn, &ops[0], Some(size)));
            out.push(self.write(insn, &ops[0], &expr, Some(size)));
            return out;
        }

        if m == "not" {
            let size = non_zero(ops[0].size()).unwrap_or(4);
            let expr = format!("~{}", self.read(insn, &ops[0], Some(size)));
            out.push(self.write(insn, &ops[0], &expr, Some(size)));
            return out;
        }

        if is_shift(m) {
            let size = non_zero(ops[0].size()).unwrap_or(4);
            let cnt = if ops.len() > 1 {
                self.read(insn, &ops[1], Some(1))
            } else {
                "1u".into()
            };
            let shift_fn = if m == "sal" { "shl" } else { m };
            let expr = format!(
                "x86_{shift_fn}(cpu, {}, {cnt}, {size})",
                self.read(insn, &ops[0], Some(size))
            );
            out.push(self.write(insn, &ops[0], &expr, Some(size)));
            return out;
        }

        if m == "shld" || m == "shrd" {
            let size = non_zero(ops[0].size()).unwrap_or(4);
            let expr = format!(
                "x86_{m}(cpu, {}, {}, {}, {size})",
                self.read(insn, &ops[0], Some(size)),
                self.read(insn, &ops[1], Some(size)),
                self.read(insn, &ops[2], Some(1))
            );
            out.push(self.write(insn, &ops[0], &expr, Some(size)));
            return out;
        }

        if matches!(m, "bt" | "bts" | "btr" | "btc") {
            let size = non_zero(ops[0].size()).unwrap_or(4);
            let e = format!(
                "x86_{m}(cpu, {}, {}, {size})",
                self.read(insn, &ops[0], Some(size)),
                self.read(insn, &ops[1], Some(size))
            );
            if m == "bt" {
                out.push(format!("{e};"));
            } else {
                out.push(self.write(insn, &ops[0], &e, Some(size)));
            }
            return out;
        }

        if matches!(m, "mul" | "div" | "idiv") {
            let size = non_zero(ops[0].size()).unwrap_or(4);
            out.push(format!("x86_{m}(cpu, {}, {size});", self.read(insn, &ops[0], Some(size))));
            return out;
        }

        if m == "imul" {
            let size = non_zero(ops[0].size()).unwrap_or(4);
            if ops.len() == 1 {
                out.push(format!("x86_imul1(cpu, {}, {size});", self.read(insn, &ops[0], Some(size))));
            } else if ops.len() == 2 {
                let expr = format!(
                    "x86_imul2(cpu, {}, {}, {size})",
                    self.read(insn, &ops[0], Some(size)),
                    self.read(insn, &ops[1], Some(size))
                );
                out.push(self.write(insn, &ops[0], &expr, Some(size)));
            } else {
                let expr = format!(
                    "x86_imul2(cpu, {}, {}, {size})",
                    self.read(insn, &ops[1], Some(size)),
                    self.read(insn, &ops[2], Some(size))
                );
                out.push(self.write(insn, &ops[0], &expr, Some(size)));
            }
            return out;
        }

        if m == "push" {
            let op = &ops[0];
            let size = if matches!(op, Operand::Imm { .. }) {
                4
            } else {
                non_zero(op.size()).unwrap_or(4)
            };
            if let Operand::Reg { name, .. } = op {
                if let Some(pos) = SEGS.iter().position(|&r| r == name) {
                    out.push(format!("x86_push32(cpu, (uint32_t)cpu->seg[{pos}]);"));
                    return out;
                }
            }
            out.push(format!("x86_push32(cpu, (uint32_t)({}));", self.read(insn, op, Some(size))));
            return out;
        }

        if m == "pop" {
            let size = non_zero(ops[0].size()).unwrap_or(4);
            if let Operand::Reg { name, .. } = &ops[0] {
                if let Some(pos) = SEGS.iter().position(|&r| r == name) {
                    out.push(format!(
                        "{{ uint32_t v_; x86_pop32(cpu, &v_); cpu->seg[{pos}] = (uint16_t)v_; }}"
                    ));
                    return out;
                }
                if REG32.contains(&name.as_str()) && size == 4 {
                    out.push(format!("x86_pop32(cpu, &cpu->{name});"));
                    return out;
                }
            }
            out.push("{ uint32_t v_; x86_pop32(cpu, &v_);".into());
            out.push(format!("  {} }}", self.write(insn, &ops[0], "v_", Some(size))));
            return out;
        }

        if matches!(m, "pushad" | "pushal") {
            out.push("x86_pushad(cpu);".into());
            return out;
        }
        if matches!(m, "popad" | "popal") {
            out.push("x86_popad(cpu);".into());
            return out;
        }
        if matches!(m, "pushfd" | "pushf") {
            out.push("x86_pushfd(cpu);".into());
            return out;
        }
        if matches!(m, "popfd" | "popf") {
            out.push("x86_popfd(cpu);".into());
            return out;
        }
        if m == "leave" {
            out.push("x86_leave(cpu);".into());
            return out;
        }
        if m == "enter" {
            if let (Operand::Imm { val: a, .. }, Operand::Imm { val: b, .. }) = (&ops[0], &ops[1]) {
                out.push(format!("x86_enter_frame(cpu, {a}, {b});"));
                return out;
            }
        }

        if m == "call" {
            let tgt = &ops[0];
            if let Operand::Imm { val, .. } = *tgt {
                out.push(format!("x86_push32(cpu, 0x{nxt:x}u);"));
                out.push(format!("cpu->eip = 0x{val:x}u; return;"));
            } else if let Some(slot) = ia_addr(tgt).filter(|s| self.imp_slots.contains_key(s)) {
                out.push(format!("x86_push32(cpu, 0x{nxt:x}u);"));
                out.push(format!("x86_native_call(0x{slot:x}u);"));
                go(nxt, &mut out);
            } else if matches!(tgt, Operand::Mem { .. }) {
                out.push(format!("{{ uint32_t ia_ = M32({});", self.ea(tgt)));
                out.push(format!("  x86_push32(cpu, 0x{nxt:x}u);"));
                out.push("  x86_jump(cpu, ia_); return; }".into());
            } else {
                out.push(format!(
                    "{{ uint32_t ia_ = (uint32_t)({});",
                    self.read(insn, tgt, Some(4))
                ));
                out.push(format!("  x86_push32(cpu, 0x{nxt:x}u);"));
                out.push("  x86_jump(cpu, ia_); return; }".into());
            }
            return out;
        }

        if m == "ret" || m == "retf" {
            if m == "retf" {
                out.push(format!("x86_unimpl(cpu, 0x{:x}u, \"retf\");", insn.addr));
                out.push("cpu->eip = 0; return;".into());
                return out;
            }
            if let Some(Operand::Imm { val, .. }) = ops.first() {
                out.push(format!(
                    "{{ uint32_t ra_ = x86_peek32(cpu); cpu->esp += 4 + {val}; cpu->eip = ra_; return; }}"
                ));
            } else {
                out.push(format!("cpu->eip = x86_ret_from(cpu, 0x{:x}u); return;", insn.addr));
            }
            return out;
        }

        if m == "jmp" {
            if let Some(tbl) = self.prog.jt_targets.get(&insn.addr) {
                out.push(format!("{{ uint32_t t_ = (uint32_t)({});", self.jt_expr(insn)));
                out.push("  switch (t_) {".into());
                let unique: BTreeSet<u32> = tbl.iter().copied().collect();
                for t in unique {
                    if own.contains(&t) {
                        out.push(format!("    case 0x{t:x}u: goto L_{t:08x};"));
                    }
                }
                out.push("    default: cpu->eip = t_; return;".into());
                out.push("  } }".into());
                return out;
            }
            if let Operand::Imm { val, .. } = ops[0] {
                go(val, &mut out);
            } else if let Some(slot) = ia_addr(&ops[0]).filter(|s| self.imp_slots.contains_key(s)) {
                out.push(format!("x86_native_tail(0x{slot:x}u); return;"));
            } else if matches!(ops[0], Operand::Mem { .. }) {
                out.push(format!(
                    "{{ uint32_t ia_ = M32({}); x86_jump(cpu, ia_); return; }}",
                    self.ea(&ops[0])
                ));
            } else {
                out.push(format!(
                    "{{ uint32_t ia_ = (uint32_t)({}); x86_jump(cpu, ia_); return; }}",
                    self.read(insn, &ops[0], Some(4))
                ));
            }
            return out;
        }

        if let Some(cond) = jcc_expr(m) {
            if let Operand::Imm { val: t, .. } = ops[0] {
                out.push(format!("if ({cond}) {{"));
                if own.contains(&t) {
                    out.push(format!("  goto L_{t:08x};"));
                } else {
                    out.push(format!("  cpu->eip = 0x{t:x}u; return;"));
                }
                out.push("}".into());
                go(nxt, &mut out);
                return out;
            }
        }

        if matches!(m, "loop" | "loope" | "loopne") {
            if let Operand::Imm { val: t, .. } = ops[0] {
                out.push("cpu->ecx--;".into());
                let cond = match m {
                    "loop" => "cpu->ecx != 0",
                    "loope" => "cpu->ecx != 0 && cpu->zf",
                    _ => "cpu->ecx != 0 && !cpu->zf",
                };
                out.push(format!("if ({cond}) {{"));
                if own.contains(&t) {
                    out.push(format!("  goto L_{t:08x};"));
                } else {
                    out.push(format!("  cpu->eip = 0x{t:x}u; return;"));
                }
                out.push("}".into());
                go(nxt, &mut out);
                return out;
            }
        }

        if let Some(cc) = m.strip_prefix("set").and_then(cc_expr) {
            out.push(self.write(insn, &ops[0], &format!("({cc}) ? 1u : 0u"), Some(1)));
            return out;
        }

        if let Some(cc) = m.strip_prefix("cmov").and_then(cc_expr) {
            let size = non_zero(ops[0].size()).unwrap_or(4);
            let src = self.read(insn, &ops[1], Some(size));
            out.push(format!("if ({cc}) {{ {} }}", self.write(insn, &ops[0], &src, Some(size))));
            return out;
        }

        match m {
            "cdq" => {
                out.push("cpu->edx = (cpu->eax & 0x80000000u) ? 0xFFFFFFFFu : 0u;".into());
                return out;
            }
            "cwde" => {
                out.push("cpu->eax = (uint32_t)(int32_t)(int16_t)(cpu->eax & 0xFFFFu);".into());
                return out;
            }
            "cbw" => {
                out.push("cpu->eax = (cpu->eax & 0xFFFF0000u) | ((uint32_t)(uint16_t)(int16_t)(int8_t)(cpu->eax & 0xFFu));".into());
                return out;
            }
            "cwd" => {
                out.push("cpu->edx = (cpu->edx & 0xFFFF0000u) | (uint32_t)((cpu->eax & 0x8000u) ? 0xFFFFu : 0u);".into());
                return out;
            }
            "nop" | "wait" | "fwait" | "fnclex" | "fclex" | "cli" | "sti" => return out,
            "cld" => {
                out.push("cpu->df = 0;".into());
                return out;
            }
            "std" => {
                out.push("cpu->df = 1;".into());
                return out;
            }
            "clc" => {
                out.push("cpu->cf = 0;".into());
                return out;
            }
            "stc" => {
                out.push("cpu->cf = 1;".into());
                return out;
            }
            "cmc" => {
                out.push("cpu->cf ^= 1;".into());
                return out;
            }
            "sahf" | "lahf" => {
                out.push(format!("x86_{m}(cpu);"));
                return out;
            }
            "cpuid" => {
                out.push("x86_cpuid(cpu);".into());
                return out;
            }
            "rdtsc" => {
                out.push("x86_rdtsc(cpu);".into());
                return out;
            }
            "xlatb" | "xlat" => {
                out.push("cpu->eax = (cpu->eax & 0xFFFFFF00u) | M8(cpu->ebx + (cpu->eax & 0xFFu));".into());
                return out;
            }
            _ => {}
        }

        let base_str = m.trim_end_matches(['b', 'w', 'd']);
        if let Some(sid) = string_id(base_str) {
            let has_imm_or_xmm = ops.iter().any(|o| {
                matches!(o, Operand::Imm { .. })
                    || matches!(o, Operand::Reg { name, .. } if name.starts_with("xmm"))
            });
            if !has_imm_or_xmm {
                let opcode = *insn.raw.last().unwrap_or(&0);
                let size = if (opcode & 1) != 0 {
                    if insn.raw[..insn.raw.len() - 1].contains(&0x66) {
                        2
                    } else {
                        4
                    }
                } else {
                    1
                };
                if rep == 0 {
                    for &p in insn.raw.iter().take(3) {
                        if p == 0xF3 {
                            rep = 1;
                        } else if p == 0xF2 {
                            rep = 2;
                        }
                    }
                }
                out.push(format!("x86_string(cpu, {sid}, {size}, {rep});"));
                return out;
            }
        }

        if m.starts_with('f') {
            if let Some(lines) = self.translate_x87(m, insn) {
                return lines;
            }
        }

        if sse_fp_op(m).is_some()
            || matches!(m, "comisd" | "ucomisd" | "comiss" | "ucomiss" | "movsd" | "movss")
            || m.starts_with("movap")
            || m.starts_with("movdq")
            || m.starts_with("movup")
            || m.starts_with("movlp")
            || m.starts_with("movhp")
            || m.starts_with("pshuf")
            || m.starts_with("psrl")
            || m.starts_with("psll")
            || m.starts_with("pextr")
            || m.starts_with("pinsr")
            || m.starts_with("pmovmsk")
            || m.starts_with("punpck")
            || m.starts_with("unpck")
            || m.starts_with("shuf")
            || m.starts_with("cvt")
            || m.starts_with("sqrt")
            || m.starts_with("stmxcsr")
            || m.starts_with("ldmxcsr")
            || m.starts_with("pxor")
            || m.starts_with("por")
            || m.starts_with("pand")
            || m.starts_with("pcmpeq")
            || m.starts_with("psub")
            || m.starts_with("padd")
            || m.starts_with("pmax")
            || m.starts_with("pmin")
            || m.starts_with("pmul")
            || m.starts_with("movd")
            || m.starts_with("movq")
        {
            if let Some(lines) = self.translate_sse(m, insn) {
                return lines;
            }
        }

        *self.unhandled.entry(m.to_string()).or_insert(0) += 1;
        let escaped = insn.opstr.replace('"', "'");
        out.push(format!(
            "x86_unimpl(cpu, 0x{:x}u, \"{m} {escaped}\");",
            insn.addr
        ));
        out
    }

    fn jt_expr(&self, insn: &Insn) -> String {
        let Operand::Mem {
            disp,
            base,
            index,
            scale,
            ..
        } = &insn.ops[0]
        else {
            return "M32(0u)".into();
        };
        let mut parts = Vec::new();
        if let Some(b) = base {
            parts.push(format!("cpu->{b}"));
        }
        if let Some(idx) = index {
            parts.push(format!("((uint32_t)cpu->{idx} * {scale})"));
        }
        parts.push(format!("0x{disp:x}u"));
        format!("M32({})", parts.join(" + "))
    }

    fn translate_x87(&self, m: &str, insn: &Insn) -> Option<Vec<String>> {
        let ops = &insn.ops;
        let memop = ops.first().filter(|o| matches!(o, Operand::Mem { .. }));
        match m {
            "fld" | "flds" | "fldl" => {
                if let Some(mo) = memop {
                    return Some(vec![format!(
                        "x86_fld_mem(cpu, {}, {});",
                        self.ea(mo),
                        mo.size() * 8
                    )]);
                }
                let i = ops.first().and_then(st_index).unwrap_or(0);
                Some(vec![format!("x86_fld_st(cpu, {i});")])
            }
            "fldz" | "fld1" | "fldpi" | "fldlg2" | "fldln2" | "fldl2e" | "fldl2t" => {
                let id = match m {
                    "fldz" => 0,
                    "fld1" => 1,
                    "fldpi" => 2,
                    "fldlg2" => 3,
                    "fldln2" => 4,
                    "fldl2e" => 5,
                    _ => 6,
                };
                Some(vec![format!("x86_fld_const(cpu, {id});")])
            }
            "fild" | "fildl" | "fildll" => memop.map(|mo| {
                vec![format!(
                    "x86_fild(cpu, {}, {});",
                    self.ea(mo),
                    mo.size() * 8
                )]
            }),
            "fst" | "fstp" | "fsts" | "fstps" | "fstl" | "fstpl" | "fstpt" => {
                let pop = i32::from(matches!(m, "fstp" | "fstps" | "fstpl" | "fstpt"));
                if let Some(mo) = memop {
                    return Some(vec![format!(
                        "x86_fst_mem(cpu, {}, {}, {pop});",
                        self.ea(mo),
                        mo.size() * 8
                    )]);
                }
                let i = ops.first().and_then(st_index).unwrap_or(0);
                Some(vec![format!("x86_fst_st(cpu, {i}, {pop});")])
            }
            "fisttp" | "fisttpl" => memop.map(|mo| {
                vec![format!(
                    "x86_fistt_mem(cpu, {}, {});",
                    self.ea(mo),
                    mo.size() * 8
                )]
            }),
            "fistp" | "fistpl" | "fistpll" => memop.map(|mo| {
                vec![format!(
                    "x86_fist_mem(cpu, {}, {}, 1);",
                    self.ea(mo),
                    mo.size() * 8
                )]
            }),
            "fist" | "fistl" => memop.map(|mo| {
                vec![format!(
                    "x86_fist_mem(cpu, {}, {}, 0);",
                    self.ea(mo),
                    mo.size() * 8
                )]
            }),
            "fxch" => {
                let i = ops
                    .get(1)
                    .and_then(st_index)
                    .or_else(|| ops.first().and_then(st_index))
                    .unwrap_or(1);
                Some(vec![format!("x86_fxch(cpu, {i});")])
            }
            "fadd" | "faddp" | "fsub" | "fsubp" | "fsubr" | "fsubrp" | "fmul" | "fmulp"
            | "fdiv" | "fdivp" | "fdivr" | "fdivrp" | "fiadd" | "fisub" | "fisubr"
            | "fimul" | "fidiv" | "fidivr" => Some(vec![self.fpu_arith(m, insn)]),
            "ftst" => Some(vec!["x86_fpu_cmp(cpu, -1, 0);".into()]),
            "ficom" | "ficomp" => memop.map(|mo| {
                vec![format!(
                    "x86_fpu_icmp_mem(cpu, {}, {}, {});",
                    self.ea(mo),
                    mo.size() * 8,
                    i32::from(m == "ficomp")
                )]
            }),
            "fcom" | "fcomp" | "fcompp" | "fucom" | "fucomp" | "fucompp" => {
                if let Some(mo) = memop {
                    let pop = i32::from(m == "fcomp");
                    return Some(vec![format!(
                        "x86_fpu_cmp_mem(cpu, {}, {}, {pop});",
                        self.ea(mo),
                        mo.size() * 8
                    )]);
                }
                let pop = if m.ends_with("pp") {
                    2
                } else {
                    i32::from(matches!(m, "fcomp" | "fucomp"))
                };
                if ops.is_empty() {
                    Some(vec![format!("x86_fpu_cmp(cpu, 1, {pop});")])
                } else {
                    let i = if ops.len() >= 2 && st_index(&ops[0]) == Some(0) {
                        st_index(&ops[1]).unwrap_or(1)
                    } else {
                        st_index(&ops[0]).unwrap_or(0)
                    };
                    Some(vec![format!("x86_fpu_cmp(cpu, {i}, {pop});")])
                }
            }
            "fchs" | "fabs" | "fsqrt" | "fsin" | "fcos" | "fptan" | "fpatan" | "fyl2x"
            | "f2xm1" | "frndint" | "fscale" | "fprem" | "fprem1" | "fxam" | "fxtract" => {
                Some(vec![format!("x86_{m}(cpu);")])
            }
            "fnstsw" | "fstsw" => {
                if let Some(mo) = memop {
                    Some(vec![format!("M16({}) = (uint16_t)x86_fpu_sw(cpu);", self.ea(mo))])
                } else {
                    Some(vec![
                        "cpu->eax = (cpu->eax & 0xFFFF0000u) | (x86_fpu_sw(cpu) & 0xFFFFu);".into(),
                    ])
                }
            }
            "fnstcw" | "fstcw" => {
                memop.map(|mo| vec![format!("M16({}) = cpu->fpu_cw;", self.ea(mo))])
            }
            "fldcw" => memop.map(|mo| vec![format!("x86_fldcw(cpu, M16({}));", self.ea(mo))]),
            "fnstenv" | "fstenv" => {
                memop.map(|mo| vec![format!("x86_fstenv(cpu, {});", self.ea(mo))])
            }
            "fldenv" => memop.map(|mo| vec![format!("x86_fldenv(cpu, {});", self.ea(mo))]),
            "fnsave" | "fsave" => {
                memop.map(|mo| vec![format!("x86_fsave(cpu, {});", self.ea(mo))])
            }
            "frstor" => memop.map(|mo| vec![format!("x86_frstor(cpu, {});", self.ea(mo))]),
            _ => None,
        }
    }

    fn fpu_arith(&self, m: &str, insn: &Insn) -> String {
        let ops = &insn.ops;
        let pop = m.ends_with('p')
            && !matches!(m, "fiadd" | "fisub" | "fisubr" | "fimul" | "fidiv" | "fidivr");
        let base = if pop { &m[..m.len() - 1] } else { m };
        let rev = base.ends_with('r');
        let base = if rev {
            &base[..base.len() - 1]
        } else {
            base
        };
        let opid = match base {
            "fadd" | "fiadd" => 0,
            "fsub" | "fisub" => 1,
            "fmul" | "fimul" => 2,
            _ => 3,
        };
        let is_int = m.starts_with("fi");
        if let Some(mo @ Operand::Mem { .. }) = ops.first() {
            if is_int {
                return format!(
                    "x86_fpu_iarith_mem(cpu, {opid}, {}, {}, {});",
                    self.ea(mo),
                    mo.size() * 8,
                    i32::from(rev)
                );
            }
            return format!(
                "x86_fpu_arith_mem(cpu, {opid}, {}, {}, {}, {});",
                self.ea(mo),
                mo.size() * 8,
                i32::from(rev),
                i32::from(pop)
            );
        }
        let a = ops
            .first()
            .and_then(st_index)
            .unwrap_or(if pop { 1 } else { 0 });
        let b = ops.get(1).and_then(st_index).unwrap_or(0);
        format!(
            "x86_fpu_arith(cpu, {opid}, {a}, {b}, {}, {});",
            i32::from(rev),
            i32::from(pop)
        )
    }

    fn xmm_idx(op: &Operand) -> Option<usize> {
        let Operand::Reg { name, .. } = op else {
            return None;
        };
        XMM.iter().position(|&r| r == name)
    }

    fn sse_read(&self, insn: &Insn, op: &Operand, size: usize) -> String {
        match op {
            Operand::Reg { .. } => {
                if let Some(idx) = Self::xmm_idx(op) {
                    format!("x86_xmm_get(cpu, {idx}, {size})")
                } else {
                    self.read(insn, op, Some(size))
                }
            }
            Operand::Mem { .. } => format!("x86_sse_load(cpu, {}, {size})", self.ea(op)),
            Operand::Imm { .. } => self.read(insn, op, Some(size)),
        }
    }

    fn sse_read_full(&self, insn: &Insn, op: &Operand) -> (String, String) {
        if let Some(r) = Self::xmm_idx(op) {
            return (
                format!("x86_xmm_get(cpu, {r}, 2)"),
                format!("x86_xmm_get64(cpu, {r}, 1)"),
            );
        }
        if matches!(op, Operand::Mem { .. }) {
            let ea = self.ea(op);
            return (
                format!("x86_sse_load(cpu, {ea}, 2)"),
                format!("x86_sse_load(cpu, {ea} + 8u, 2)"),
            );
        }
        (self.read(insn, op, Some(4)), "0u64".into())
    }

    fn translate_sse(&self, m: &str, insn: &Insn) -> Option<Vec<String>> {
        let ops = &insn.ops;
        if matches!(
            m,
            "movsd"
                | "movss"
                | "movapd"
                | "movaps"
                | "movdqa"
                | "movdqu"
                | "movupd"
                | "movups"
                | "movlpd"
                | "movlps"
                | "movhpd"
                | "movhps"
        ) {
            let size = match m {
                "movsd" | "movlpd" | "movlps" | "movhpd" | "movhps" => 2,
                "movss" => 1,
                _ => 4,
            };
            let (dst, src) = (&ops[0], &ops[1]);
            if matches!(m, "movlpd" | "movlps" | "movhpd" | "movhps") {
                let high = i32::from(m.starts_with("movh"));
                if matches!(dst, Operand::Mem { .. }) {
                    return Some(vec![format!(
                        "M64({}) = x86_xmm_get64(cpu, {}, {high});",
                        self.ea(dst),
                        Self::xmm_idx(src)?
                    )]);
                }
                return Some(vec![format!(
                    "x86_xmm_set64(cpu, {}, {high}, x86_sse_load(cpu, {}, 2));",
                    Self::xmm_idx(dst)?,
                    self.ea(src)
                )]);
            }
            if matches!(dst, Operand::Mem { .. }) {
                return Some(vec![format!(
                    "x86_sse_store_xmm(cpu, {}, {}, {size});",
                    Self::xmm_idx(src)?,
                    self.ea(dst)
                )]);
            }
            if matches!(src, Operand::Mem { .. }) {
                return Some(vec![format!(
                    "x86_sse_load_xmm(cpu, {}, {}, {size});",
                    Self::xmm_idx(dst)?,
                    self.ea(src)
                )]);
            }
            return Some(vec![format!(
                "x86_sse_copy(cpu, {}, {}, {size});",
                Self::xmm_idx(dst)?,
                Self::xmm_idx(src)?
            )]);
        }

        if let Some(opid) = sse_fp_op(m) {
            let d = Self::xmm_idx(&ops[0])?;
            if m.ends_with("pd") {
                let (lo, hi) = self.sse_read_full(insn, &ops[1]);
                return Some(vec![format!("x86_sse_pd_op(cpu, {d}, {lo}, {hi}, {opid});")]);
            }
            let size = if m.ends_with("ss") { 1 } else { 2 };
            let dv = format!("x86_xmm_get(cpu, {d}, {size})");
            let sv = self.sse_read(insn, &ops[1], size);
            return Some(vec![format!(
                "x86_sse_setop(cpu, {d}, {size}, {dv}, {sv}, {opid});"
            )]);
        }

        if matches!(m, "comisd" | "ucomisd" | "comiss" | "ucomiss") {
            let d = Self::xmm_idx(&ops[0])?;
            if m.ends_with("ss") {
                return Some(vec![format!(
                    "x86_sse_comiss(cpu, x86_xmm_get(cpu, {d}, 1), {});",
                    self.sse_read(insn, &ops[1], 1)
                )]);
            }
            return Some(vec![format!(
                "x86_sse_comis(cpu, x86_xmm_get(cpu, {d}, 2), {});",
                self.sse_read(insn, &ops[1], 2)
            )]);
        }

        if matches!(
            m,
            "pxor" | "por" | "pand" | "pandn" | "pcmpeqd" | "pcmpeqb" | "pcmpeqw"
        ) {
            let d = Self::xmm_idx(&ops[0])?;
            let id = match m {
                "pxor" => 0,
                "por" => 1,
                "pand" => 2,
                "pandn" => 3,
                "pcmpeqd" => 4,
                "pcmpeqb" => 5,
                _ => 6,
            };
            let (lo, hi) = self.sse_read_full(insn, &ops[1]);
            return Some(vec![format!(
                "x86_sse_intop(cpu, {d}, {lo}, {hi}, {id});"
            )]);
        }

        if m == "pshufd" {
            let d = Self::xmm_idx(&ops[0])?;
            let (lo, hi) = self.sse_read_full(insn, &ops[1]);
            let Operand::Imm { val: imm, .. } = ops[2] else {
                return None;
            };
            return Some(vec![format!("x86_pshufd(cpu, {d}, {imm}, {lo}, {hi});")]);
        }

        if matches!(
            m,
            "psrlq" | "psllq" | "psrld" | "pslld" | "psraw" | "psrad" | "psrlw" | "psllw"
        ) {
            let d = Self::xmm_idx(&ops[0])?;
            let cnt = match &ops[1] {
                Operand::Imm { val, .. } => format!("{val}"),
                Operand::Mem { .. } => format!("(int)x86_sse_load(cpu, {}, 2)", self.ea(&ops[1])),
                op => format!("(int)x86_xmm_lo32(cpu, {})", Self::xmm_idx(op)?),
            };
            return Some(vec![format!("x86_{m}(cpu, {d}, {cnt});")]);
        }

        if m == "pmovmskb" {
            let s = Self::xmm_idx(&ops[1])?;
            return Some(vec![self.write(
                insn,
                &ops[0],
                &format!("x86_pmovmskb(cpu, {s})"),
                Some(4),
            )]);
        }
        if m == "pextrw" {
            let s = Self::xmm_idx(&ops[1])?;
            let Operand::Imm { val: imm, .. } = ops[2] else {
                return None;
            };
            return Some(vec![self.write(
                insn,
                &ops[0],
                &format!("x86_pextrw(cpu, {s}, {imm})"),
                Some(4),
            )]);
        }
        if m == "pinsrw" {
            let d = Self::xmm_idx(&ops[0])?;
            let Operand::Imm { val: imm, .. } = ops[2] else {
                return None;
            };
            return Some(vec![format!(
                "x86_pinsrw(cpu, {d}, {imm}, {});",
                self.sse_read(insn, &ops[1], 2)
            )]);
        }
        if matches!(
            m,
            "unpcklpd" | "unpckhpd" | "punpckldq" | "punpcklqdq" | "punpckhdq" | "punpckhqdq"
        ) {
            let d = Self::xmm_idx(&ops[0])?;
            let (lo, hi) = self.sse_read_full(insn, &ops[1]);
            let high = i32::from(m[..m.len().min(7)].contains('h'));
            let qwords = i32::from(matches!(
                m,
                "unpcklpd" | "unpckhpd" | "punpcklqdq" | "punpckhqdq"
            ));
            return Some(vec![format!(
                "x86_sse_unpck(cpu, {d}, {lo}, {hi}, {high}, {qwords});"
            )]);
        }
        if m == "shufpd" {
            let d = Self::xmm_idx(&ops[0])?;
            let (lo, hi) = self.sse_read_full(insn, &ops[1]);
            let Operand::Imm { val: imm, .. } = ops[2] else {
                return None;
            };
            return Some(vec![format!("x86_shufpd(cpu, {d}, {lo}, {hi}, {imm});")]);
        }
        if m == "stmxcsr" {
            return Some(vec![format!("M32({}) = cpu->mxcsr;", self.ea(&ops[0]))]);
        }
        if m == "ldmxcsr" {
            return Some(vec![format!("cpu->mxcsr = M32({});", self.ea(&ops[0]))]);
        }
        if m == "movd" {
            let (dst, src) = (&ops[0], &ops[1]);
            if let Some(d) = Self::xmm_idx(dst) {
                return Some(vec![format!(
                    "x86_xmm_zero(cpu, {d}); x86_xmm_set_lo32(cpu, {d}, (uint32_t)({}));",
                    self.read(insn, src, Some(4))
                )]);
            }
            let s = Self::xmm_idx(src)?;
            return Some(vec![self.write(insn, dst, &format!("x86_xmm_lo32(cpu, {s})"), Some(4))]);
        }
        if m == "movq" {
            let (dst, src) = (&ops[0], &ops[1]);
            if let Some(d) = Self::xmm_idx(dst) {
                if let Some(s) = Self::xmm_idx(src) {
                    return Some(vec![format!(
                        "x86_xmm_set64(cpu, {d}, 0, x86_xmm_get64(cpu, {s}, 0)); x86_xmm_set64(cpu, {d}, 1, 0);"
                    )]);
                }
                return Some(vec![format!(
                    "x86_xmm_set64(cpu, {d}, 0, x86_sse_load(cpu, {}, 2)); x86_xmm_set64(cpu, {d}, 1, 0);",
                    self.ea(src)
                )]);
            }
            if let Some(s) = Self::xmm_idx(src) {
                return Some(vec![format!(
                    "M64({}) = x86_xmm_get64(cpu, {s}, 0);",
                    self.ea(dst)
                )]);
            }
            return None;
        }
        if m == "cvtsi2sd" {
            let d = Self::xmm_idx(&ops[0])?;
            return Some(vec![format!(
                "x86_xmm_set(cpu, {d}, 2, x86_i2d({}));",
                self.read(insn, &ops[1], Some(4))
            )]);
        }
        if m == "cvtsi2ss" {
            let d = Self::xmm_idx(&ops[0])?;
            return Some(vec![format!(
                "x86_xmm_set_lo32(cpu, {d}, x86_i2f({}));",
                self.read(insn, &ops[1], Some(4))
            )]);
        }
        if matches!(m, "cvttsd2si" | "cvtsd2si") {
            if let Operand::Reg { name, .. } = &ops[0] {
                if REG32.contains(&name.as_str()) {
                    return Some(vec![format!(
                        "cpu->{name} = (uint32_t)x86_d2i({});",
                        self.sse_read(insn, &ops[1], 2)
                    )]);
                }
            }
            return None;
        }
        if m == "sqrtsd" {
            let d = Self::xmm_idx(&ops[0])?;
            return Some(vec![format!(
                "x86_xmm_set(cpu, {d}, 2, x86_sqrt({}));",
                self.sse_read(insn, &ops[1], 2)
            )]);
        }
        if m == "cvtdq2pd" {
            let d = Self::xmm_idx(&ops[0])?;
            let src = self.sse_read(insn, &ops[1], 4);
            return Some(vec![
                format!("x86_xmm_set64(cpu, {d}, 0, x86_i2d((uint32_t)({src})));"),
                format!("x86_xmm_set64(cpu, {d}, 1, x86_i2d((uint32_t)(({src}) >> 32)));"),
            ]);
        }
        if matches!(m, "psubd" | "paddd" | "psubq" | "paddq") {
            let d = Self::xmm_idx(&ops[0])?;
            let (lo, hi) = self.sse_read_full(insn, &ops[1]);
            return Some(vec![format!(
                "x86_sse_padd(cpu, {d}, {lo}, {hi}, {}, {});",
                i32::from(m.ends_with('d')),
                i32::from(m.starts_with("psub"))
            )]);
        }
        if matches!(m, "pmaxsw" | "pminsw" | "pmulhw" | "pmaddwd") {
            let d = Self::xmm_idx(&ops[0])?;
            let (lo, hi) = self.sse_read_full(insn, &ops[1]);
            return Some(vec![format!("x86_{m}(cpu, {d}, {lo}, {hi});")]);
        }
        None
    }
}

fn non_zero(s: usize) -> Option<usize> {
    (s != 0).then_some(s)
}
