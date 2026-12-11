//! Instruction decoding and function discovery for the Otomedius recompiler using `iced-x86`.

use std::collections::{BTreeSet, HashMap, HashSet};

use iced_x86::{Decoder, DecoderOptions, Formatter, IntelFormatter, Mnemonic, OpKind, Register};

use crate::pe::PE;

pub fn is_cond_jump(m: &str) -> bool {
    matches!(
        m,
        "ja" | "jae"
            | "jb"
            | "jbe"
            | "jc"
            | "jcxz"
            | "jecxz"
            | "je"
            | "jg"
            | "jge"
            | "jl"
            | "jle"
            | "jna"
            | "jnae"
            | "jnb"
            | "jnbe"
            | "jnc"
            | "jne"
            | "jng"
            | "jnge"
            | "jnl"
            | "jnle"
            | "jno"
            | "jnp"
            | "jns"
            | "jnz"
            | "jo"
            | "jp"
            | "jpe"
            | "jpo"
            | "js"
            | "jz"
            | "loop"
            | "loope"
            | "loopne"
    )
}

#[derive(Debug, Clone)]
pub enum Operand {
    Reg {
        name: String,
        size: usize,
    },
    Imm {
        val: u32,
        size: usize,
    },
    Mem {
        disp: u32,
        size: usize,
        base: Option<String>,
        index: Option<String>,
        scale: u32,
    },
}

impl Operand {
    pub fn size(&self) -> usize {
        match self {
            Operand::Reg { size, .. } | Operand::Imm { size, .. } | Operand::Mem { size, .. } => {
                *size
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct Insn {
    pub addr: u32,
    pub size: u32,
    pub raw: Vec<u8>,
    pub mnemonic: String,
    pub opstr: String,
    pub ops: Vec<Operand>,
}

impl Insn {
    pub fn next(&self) -> u32 {
        self.addr + self.size
    }
}

fn reg_name(r: Register) -> String {
    match r {
        Register::ST0 => "st(0)".to_string(),
        Register::ST1 => "st(1)".to_string(),
        Register::ST2 => "st(2)".to_string(),
        Register::ST3 => "st(3)".to_string(),
        Register::ST4 => "st(4)".to_string(),
        Register::ST5 => "st(5)".to_string(),
        Register::ST6 => "st(6)".to_string(),
        Register::ST7 => "st(7)".to_string(),
        other => format!("{other:?}").to_ascii_lowercase(),
    }
}

fn reg_size(r: Register) -> usize {
    let sz = r.size();
    if sz == 0 {
        4
    } else {
        sz
    }
}

fn mnemonic_str(m: Mnemonic) -> String {
    match m {
        Mnemonic::Sal => "sal".to_string(),
        other => format!("{other:?}").to_ascii_lowercase(),
    }
}

pub fn decode_one(image: &[u8], addr: u32) -> Option<Insn> {
    let start = addr as usize;
    if start >= image.len() {
        return None;
    }
    let end = (start + 16).min(image.len());
    let slice = &image[start..end];
    let mut decoder = Decoder::with_ip(32, slice, addr as u64, DecoderOptions::NONE);
    if !decoder.can_decode() {
        return None;
    }
    let insn = decoder.decode();
    if insn.is_invalid() {
        return None;
    }
    let size = insn.len() as u32;
    let raw = slice[..insn.len()].to_vec();

    let mut formatter = IntelFormatter::new();
    let mut formatted = String::new();
    formatter.format(&insn, &mut formatted);
    let mut mnemonic = mnemonic_str(insn.mnemonic());
    if insn.has_rep_prefix() {
        mnemonic = format!("rep {mnemonic}");
    } else if insn.has_repne_prefix() {
        mnemonic = format!("repne {mnemonic}");
    }
    let opstr = formatted
        .split_once(' ')
        .map(|(_, rest)| rest.trim().to_string())
        .unwrap_or_default();

    let mut ops = Vec::with_capacity(insn.op_count() as usize);
    for idx in 0..insn.op_count() {
        let op = match insn.op_kind(idx) {
            OpKind::Register => {
                let r = insn.op_register(idx);
                Operand::Reg {
                    name: reg_name(r),
                    size: reg_size(r),
                }
            }
            OpKind::Immediate8 => Operand::Imm {
                val: insn.immediate8() as u32,
                size: 1,
            },
            OpKind::Immediate8_2nd => Operand::Imm {
                val: insn.immediate8_2nd() as u32,
                size: 1,
            },
            OpKind::Immediate16 => Operand::Imm {
                val: insn.immediate16() as u32,
                size: 2,
            },
            OpKind::Immediate32 => Operand::Imm {
                val: insn.immediate32(),
                size: 4,
            },
            OpKind::Immediate8to16 => Operand::Imm {
                val: (insn.immediate8to16() as u16) as u32,
                size: 2,
            },
            OpKind::Immediate8to32 => Operand::Imm {
                val: insn.immediate8to32() as u32,
                size: 4,
            },
            OpKind::NearBranch16 => Operand::Imm {
                val: insn.near_branch16() as u32,
                size: 2,
            },
            OpKind::NearBranch32 => Operand::Imm {
                val: insn.near_branch32(),
                size: 4,
            },
            OpKind::Memory => {
                let base = insn.memory_base();
                let index = insn.memory_index();
                let mut msize = insn.memory_size().size();
                if msize == 0 {
                    msize = 4;
                }
                Operand::Mem {
                    disp: insn.memory_displacement32(),
                    size: msize,
                    base: (base != Register::None).then(|| reg_name(base)),
                    index: (index != Register::None).then(|| reg_name(index)),
                    scale: insn.memory_index_scale(),
                }
            }
            OpKind::MemorySegSI => Operand::Mem {
                disp: 0,
                size: insn.memory_size().size().max(1),
                base: Some("si".to_string()),
                index: None,
                scale: 1,
            },
            OpKind::MemorySegESI => Operand::Mem {
                disp: 0,
                size: insn.memory_size().size().max(1),
                base: Some("esi".to_string()),
                index: None,
                scale: 1,
            },
            OpKind::MemoryESDI => Operand::Mem {
                disp: 0,
                size: insn.memory_size().size().max(1),
                base: Some("di".to_string()),
                index: None,
                scale: 1,
            },
            OpKind::MemoryESEDI => Operand::Mem {
                disp: 0,
                size: insn.memory_size().size().max(1),
                base: Some("edi".to_string()),
                index: None,
                scale: 1,
            },
            _ => Operand::Imm { val: 0, size: 4 },
        };
        ops.push(op);
    }

    Some(Insn {
        addr,
        size,
        raw,
        mnemonic,
        opstr,
        ops,
    })
}

pub struct Program {
    pub pe: PE,
    pub excluded: HashSet<u32>,
    pub base: u32,
    pub image: Vec<u8>,
    pub text: Vec<(u32, u32)>,
    pub readable: Vec<(u32, u32)>,
    pub insns: HashMap<u32, Insn>,
    pub funcs: HashMap<u32, HashSet<u32>>,
    pub continuations: HashMap<u32, u32>,
    pub jt_targets: HashMap<u32, Vec<u32>>,
    pub bad: HashMap<u32, String>,
    pub seeds: HashMap<u32, String>,
    pub weak_seeds: HashSet<u32>,
    pub prologue_seeds: HashSet<u32>,
    pub attempted: HashSet<u32>,
    pub code_ptrs: HashSet<u32>,
    pub owner: HashMap<u32, u32>,
    pub extra_leaders: HashSet<u32>,
}

impl Program {
    pub fn new(pe: PE, exclude: HashSet<u32>) -> Self {
        let base = pe.image_base;
        let raw = pe.image();
        let mut image = vec![0u8; base as usize + raw.len()];
        image[base as usize..].copy_from_slice(&raw);
        let text = pe
            .sections
            .iter()
            .filter(|s| s.executable())
            .map(|s| (base + s.va, base + s.va + s.vsize.min(s.rawsize)))
            .collect();
        let readable = pe
            .sections
            .iter()
            .filter(|s| s.readable())
            .map(|s| (base + s.va, base + s.va + s.vsize.max(s.rawsize)))
            .collect();

        Self {
            pe,
            excluded: exclude,
            base,
            image,
            text,
            readable,
            insns: HashMap::new(),
            funcs: HashMap::new(),
            continuations: HashMap::new(),
            jt_targets: HashMap::new(),
            bad: HashMap::new(),
            seeds: HashMap::new(),
            weak_seeds: HashSet::new(),
            prologue_seeds: HashSet::new(),
            attempted: HashSet::new(),
            code_ptrs: HashSet::new(),
            owner: HashMap::new(),
            extra_leaders: HashSet::new(),
        }
    }

    pub fn read32(&self, addr: u32) -> u32 {
        let a = addr as usize;
        u32::from_le_bytes([
            self.image[a],
            self.image[a + 1],
            self.image[a + 2],
            self.image[a + 3],
        ])
    }

    pub fn is_code(&self, addr: u32) -> bool {
        self.text.iter().any(|&(a, b)| a <= addr && addr < b)
    }

    pub fn is_readable(&self, addr: u32) -> bool {
        self.readable.iter().any(|&(a, b)| a <= addr && addr < b)
    }

    fn decode(&mut self, addr: u32) -> Option<Insn> {
        if let Some(i) = self.insns.get(&addr) {
            return Some(i.clone());
        }
        if !self.is_code(addr) {
            return None;
        }
        let Some(i) = decode_one(&self.image, addr) else {
            self.bad.insert(addr, "undecodable".into());
            return None;
        };
        self.insns.insert(addr, i.clone());
        Some(i)
    }

    fn jump_table(&mut self, insn: &Insn) -> Option<Vec<u32>> {
        if (insn.mnemonic != "jmp" && insn.mnemonic != "ljmp") || insn.ops.len() != 1 {
            return None;
        }
        let Operand::Mem {
            disp,
            size,
            ref base,
            ref index,
            scale,
        } = insn.ops[0]
        else {
            return None;
        };
        if base.is_some() || index.is_none() || size != 4 || scale != 4 {
            return None;
        }
        let table = disp;
        if !self.is_readable(table) {
            return None;
        }
        let mut targets = Vec::new();
        for k in 0..512u32 {
            let entry_addr = table.wrapping_add(k * 4);
            if !self.is_readable(entry_addr) {
                break;
            }
            let t = self.read32(entry_addr);
            if !self.is_code(t) {
                break;
            }
            targets.push(t);
        }
        if targets.is_empty() {
            return None;
        }
        self.jt_targets.insert(insn.addr, targets.clone());
        Some(targets)
    }

    pub fn trace_function(&mut self, entry: u32) {
        if self.funcs.contains_key(&entry) || self.attempted.contains(&entry) {
            return;
        }
        self.attempted.insert(entry);
        if self.excluded.contains(&entry) {
            return;
        }
        let mut body = HashSet::new();
        let mut work = vec![entry];
        while let Some(mut addr) = work.pop() {
            loop {
                if body.contains(&addr) {
                    break;
                }
                if let Some(&own) = self.owner.get(&addr) {
                    if own != entry {
                        break;
                    }
                }
                let Some(insn) = self.decode(addr) else {
                    break;
                };
                self.owner.insert(addr, entry);
                body.insert(addr);
                let m = insn.mnemonic.as_str();
                for op in &insn.ops {
                    if let Operand::Imm { val, .. } = *op {
                        if (0x400000..0x600000).contains(&val) && self.is_code(val) {
                            self.code_ptrs.insert(val);
                        }
                    }
                }
                if m == "call" && !insn.ops.is_empty() {
                    if let Operand::Imm { val, .. } = insn.ops[0] {
                        if self.is_code(val) {
                            self.seeds
                                .entry(val)
                                .or_insert_with(|| format!("call from {addr:08x}"));
                            self.weak_seeds.remove(&val);
                        }
                    }
                    let nxt = insn.next();
                    if !self.insns.contains_key(&nxt) && !self.funcs.contains_key(&nxt) {
                        self.continuations.insert(nxt, entry);
                        self.seeds
                            .entry(nxt)
                            .or_insert_with(|| format!("return site of {entry:08x}"));
                    }
                    addr = nxt;
                    continue;
                }
                if matches!(
                    m,
                    "ret"
                        | "retf"
                        | "iret"
                        | "iretd"
                        | "hlt"
                        | "ud2"
                        | "int3"
                        | "int"
                        | "into"
                        | "sysenter"
                ) {
                    break;
                }
                if m == "jmp" {
                    if let Some(Operand::Imm { val, .. }) = insn.ops.first() {
                        let val = *val;
                        if self.is_code(val) {
                            if let Some(&o) = self.owner.get(&val) {
                                if o != entry {
                                    break;
                                }
                            }
                            work.push(val);
                            break;
                        }
                    }
                    if let Some(tbl) = self.jump_table(&insn) {
                        for t in tbl {
                            work.push(t);
                        }
                        break;
                    }
                    self.bad.insert(addr, format!("indirect jmp {}", insn.opstr));
                    break;
                }
                if is_cond_jump(m) {
                    if let Some(Operand::Imm { val, .. }) = insn.ops.first() {
                        let val = *val;
                        if self.is_code(val) {
                            work.push(val);
                        }
                    }
                    addr = insn.next();
                    continue;
                }
                addr = insn.next();
            }
        }
        if !body.is_empty() {
            self.funcs.insert(entry, body);
        }
    }

    pub fn seed_all(&mut self) {
        let entry_va = self.base + self.pe.entry;
        self.seeds.insert(entry_va, "entry point".into());
        for (name, va) in self.pe.exports() {
            self.seeds.insert(self.base + va, format!("export {name}"));
        }
        for s in &self.pe.sections {
            if s.executable() || s.rawsize == 0 {
                continue;
            }
            let start = (self.base + s.va) as usize;
            let end = (start + s.rawsize as usize).min(self.image.len());
            if end < start + 4 {
                continue;
            }
            for k in (0..=(end - start - 4)).step_by(4) {
                let o = start + k;
                let v = u32::from_le_bytes([
                    self.image[o],
                    self.image[o + 1],
                    self.image[o + 2],
                    self.image[o + 3],
                ]);
                if self.is_code(v) && !self.seeds.contains_key(&v) {
                    self.seeds.insert(v, format!("pointer in {}+{k:x}", s.name));
                    self.weak_seeds.insert(v);
                }
            }
        }
    }

    pub fn discover(&mut self) {
        self.seed_all();

        loop {
            let pending: Vec<u32> = {
                let mut v: Vec<u32> = self
                    .seeds
                    .keys()
                    .copied()
                    .filter(|a| {
                        !self.attempted.contains(a) && !self.continuations.contains_key(a)
                    })
                    .collect();
                v.sort_unstable();
                v
            };
            if pending.is_empty() {
                break;
            }
            for a in pending {
                self.trace_function(a);
            }
        }

        let ptrs: Vec<u32> = {
            let mut v: Vec<u32> = self.code_ptrs.iter().copied().collect();
            v.sort_unstable();
            v
        };
        for a in ptrs {
            if !self.owner.contains_key(&a) {
                self.trace_function(a);
            }
        }

        let pseeds: Vec<u32> = {
            let mut v: Vec<u32> = self.prologue_seeds.iter().copied().collect();
            v.sort_unstable();
            v
        };
        for a in pseeds {
            if !self.owner.contains_key(&a) {
                self.trace_function(a);
            }
        }

        let mut leaders = HashSet::new();
        loop {
            leaders.clear();
            for (&a, i) in &self.insns {
                let m = i.mnemonic.as_str();
                if is_cond_jump(m) || m == "jmp" {
                    if let Some(Operand::Imm { val, .. }) = i.ops.first() {
                        leaders.insert(*val);
                    }
                    if let Some(tbl) = self.jt_targets.get(&a) {
                        for &t in tbl {
                            leaders.insert(t);
                        }
                    }
                }
                if m == "call" {
                    leaders.insert(i.next());
                    if let Some(Operand::Imm { val, .. }) = i.ops.first() {
                        leaders.insert(*val);
                    }
                }
            }
            let mut fresh: Vec<u32> = leaders
                .iter()
                .copied()
                .filter(|a| {
                    !self.owner.contains_key(a)
                        && !self.attempted.contains(a)
                        && !self.excluded.contains(a)
                        && self.is_code(*a)
                })
                .collect();
            fresh.sort_unstable();
            if fresh.is_empty() {
                break;
            }
            for a in fresh {
                self.trace_function(a);
            }
        }

        self.extra_leaders = leaders;
        let mut covered = vec![0u8; self.image.len()];
        for (&a, i) in &self.insns {
            let s = a as usize;
            let e = (s + i.size as usize).min(covered.len());
            for b in &mut covered[s..e] {
                *b = 1;
            }
        }
        let mut adopted = BTreeSet::new();
        for &(start, end) in &self.readable {
            if end < start + 4 {
                continue;
            }
            for k in (start..=(end - 4)).step_by(4) {
                let v = self.read32(k);
                if !self.is_code(v) {
                    continue;
                }
                if self.insns.contains_key(&v) {
                    self.extra_leaders.insert(v);
                } else if (v as usize) < covered.len()
                    && covered[v as usize] == 0
                    && !self.attempted.contains(&v)
                    && !self.excluded.contains(&v)
                {
                    adopted.insert(v);
                }
            }
        }
        for &v in &adopted {
            if !self.owner.contains_key(&v) {
                self.trace_function(v);
            }
        }
        for v in adopted {
            if self.insns.contains_key(&v) {
                self.extra_leaders.insert(v);
            }
        }
    }

    pub fn overlapping_weak(&self) -> HashSet<u32> {
        let mut bad = HashSet::new();
        for &entry in &self.weak_seeds {
            if !self.funcs.contains_key(&entry) {
                continue;
            }
            for back in 1..16u32 {
                let Some(start) = entry.checked_sub(back) else {
                    break;
                };
                if let Some(insn) = self.insns.get(&start) {
                    if start + insn.size > entry && self.owner.get(&start) != Some(&entry) {
                        bad.insert(entry);
                        break;
                    }
                }
            }
        }
        bad
    }

    pub fn coverage(&self) -> (usize, usize) {
        let total: usize = self.text.iter().map(|&(a, b)| (b - a) as usize).sum();
        let covered: usize = self.insns.values().map(|i| i.size as usize).sum();
        (covered, total)
    }
}
