//! x86 -> Rust emitter for the Otomedius recompiler.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;

use crate::x86_ir::{Emitter, Func};
use crate::xdis::{is_cond_jump, Program};

fn cast_type(c: &str) -> Option<&'static str> {
    Some(match c {
        "uint8_t" => "u8",
        "uint16_t" => "u16",
        "uint32_t" => "u32",
        "uint64_t" => "u64",
        "int8_t" => "i8",
        "int16_t" => "i16",
        "int32_t" => "i32",
        "int64_t" => "i64",
        "int" => "i32",
        "double" => "f64",
        "float" => "f32",
        _ => return None,
    })
}

fn strip_outer_parens(text: &str) -> &str {
    let mut s = text.trim();
    while s.starts_with('(') && s.ends_with(')') {
        let mut depth = 0i32;
        let mut closes_at_end = false;
        for (i, ch) in s.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        closes_at_end = i == s.len() - 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        if !closes_at_end {
            break;
        }
        s = s[1..s.len() - 1].trim();
    }
    s
}

fn boolify(expr: &str) -> String {
    let expr = strip_outer_parens(expr.trim());
    let mut parts = Vec::new();
    let mut ops = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    let bytes = expr.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => depth -= 1,
            b'|' if depth == 0 && i + 1 < bytes.len() && bytes[i + 1] == b'|' => {
                ops.push("||");
                parts.push(&expr[start..i]);
                i += 2;
                start = i;
                continue;
            }
            b'&' if depth == 0 && i + 1 < bytes.len() && bytes[i + 1] == b'&' => {
                ops.push("&&");
                parts.push(&expr[start..i]);
                i += 2;
                start = i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(&expr[start..]);

    let mut out = Vec::new();
    for part in parts {
        let t = strip_outer_parens(part.trim());
        if t.is_empty() {
            continue;
        }
        let has_cmp = t.contains("==")
            || t.contains("!=")
            || t.contains("<=")
            || t.contains(">=")
            || t.contains('<')
            || t.contains('>');
        if has_cmp {
            out.push(t.to_string());
        } else {
            out.push(format!("{t} != 0"));
        }
    }
    if out.is_empty() {
        return String::new();
    }
    let mut res = out[0].clone();
    for (op, part) in ops.iter().zip(out.iter().skip(1)) {
        res.push(' ');
        res.push_str(op);
        res.push(' ');
        res.push_str(part);
    }
    res
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn replace_addr_of(mut s: String) -> String {
    // &cpu.foo -> &mut cpu.foo; &var -> &mut var
    let mut out = String::with_capacity(s.len() + 16);
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&'
            && (i + 1 >= bytes.len() || bytes[i + 1] != b'&')
            && (i == 0 || bytes[i - 1] != b'&')
            && !s[i + 1..].starts_with("mut ")
        {
            if i + 1 < bytes.len() && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'_') {
                out.push_str("&mut ");
                i += 1;
                continue;
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    s = out;
    s
}

fn replace_not_cpu(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    let mut rest = s;
    while let Some(pos) = rest.find("!cpu.") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 5..];
        let len = after
            .bytes()
            .take_while(|&b| is_ident_char(b))
            .count();
        if len > 0 {
            out.push_str("cpu.");
            out.push_str(&after[..len]);
            out.push_str(" == 0");
            rest = &after[len..];
        } else {
            out.push_str("!cpu.");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn replace_u_suffix(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 16);
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'0' && i + 1 < bytes.len() && matches!(bytes[i + 1], b'x' | b'X') {
            let start = i;
            i += 2;
            while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
                i += 1;
            }
            if i < bytes.len()
                && bytes[i] == b'u'
                && (i + 1 == bytes.len() || !is_ident_char(bytes[i + 1]))
            {
                out.push_str(&s[start..i]);
                out.push_str("u32");
                i += 1;
                continue;
            }
            out.push_str(&s[start..i]);
            continue;
        }
        if bytes[i].is_ascii_digit() && (i == 0 || !is_ident_char(bytes[i - 1])) {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i < bytes.len()
                && bytes[i] == b'u'
                && (i + 1 == bytes.len() || !is_ident_char(bytes[i + 1]))
            {
                out.push_str(&s[start..i]);
                out.push_str("u32");
                i += 1;
                continue;
            }
            out.push_str(&s[start..i]);
            continue;
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

fn find_matching_paren(s: &str, open_idx: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (off, ch) in s[open_idx..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open_idx + off);
                }
            }
            _ => {}
        }
    }
    None
}

fn replace_c_casts(mut s: String) -> String {
    loop {
        let mut found: Option<(usize, usize, &'static str)> = None;
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'(' {
                if let Some(close_rel) = s[i + 1..].find(')') {
                    let inner = &s[i + 1..i + 1 + close_rel];
                    if let Some(rust_t) = cast_type(inner) {
                        found = Some((i, i + 1 + close_rel + 1, rust_t));
                        break;
                    }
                }
            }
            i += 1;
        }
        let Some((start, mut pos, first_t)) = found else {
            break;
        };
        let mut types = vec![first_t];
        while pos < s.len() && s.as_bytes()[pos] == b'(' {
            if let Some(close_rel) = s[pos + 1..].find(')') {
                let inner = &s[pos + 1..pos + 1 + close_rel];
                if let Some(rt) = cast_type(inner) {
                    types.push(rt);
                    pos = pos + 1 + close_rel + 1;
                    continue;
                }
            }
            break;
        }
        if pos >= s.len() {
            break;
        }
        let (expr, tail) = if s.as_bytes()[pos] == b'(' {
            let Some(end) = find_matching_paren(&s, pos) else {
                break;
            };
            (&s[pos + 1..end], end + 1)
        } else {
            let mut end = pos;
            let b = s.as_bytes();
            while end < b.len() && (is_ident_char(b[end]) || b[end] == b'.') {
                end += 1;
            }
            if end < b.len() && b[end] == b'[' {
                if let Some(close_b) = s[end..].find(']') {
                    end = end + close_b + 1;
                }
            }
            if end == pos {
                break;
            }
            if end < b.len() && b[end] == b'(' {
                let Some(call_end) = find_matching_paren(&s, end) else {
                    break;
                };
                end = call_end + 1;
            }
            (&s[pos..end], end)
        };

        let mut casted = format!("({expr}) as {}", types[types.len() - 1]);
        for &ct in types[..types.len() - 1].iter().rev() {
            casted = format!("({casted}) as {ct}");
        }
        s = format!("{}{}{}", &s[..start], casted, &s[tail..]);
    }
    s
}

fn replace_ternaries(mut s: String) -> String {
    while let Some(q) = s.find(" ? ") {
        let mut depth = 0i32;
        let mut open_i = None;
        for (idx, ch) in s[..q].char_indices().rev() {
            match ch {
                ')' => depth += 1,
                '(' => {
                    if depth == 0 {
                        open_i = Some(idx);
                        break;
                    }
                    depth -= 1;
                }
                _ => {}
            }
        }
        let Some(open_idx) = open_i else {
            break;
        };
        let Some(colon_rel) = s[q..].find(" : ") else {
            break;
        };
        let colon = q + colon_rel;
        let Some(close_idx) = find_matching_paren(&s, open_idx) else {
            break;
        };
        if close_idx < colon {
            break;
        }
        let cond = boolify(strip_outer_parens(&s[open_idx + 1..q]));
        let a = s[q + 3..colon].trim();
        let b = s[colon + 3..close_idx].trim();
        s = format!(
            "{}if {cond} {{ {a} }} else {{ {b} }}{}",
            &s[..open_idx],
            &s[close_idx + 1..]
        );
    }
    s
}

fn replace_string_literals(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() {
                if bytes[j] == b'\\' && j + 1 < bytes.len() {
                    j += 2;
                    continue;
                }
                if bytes[j] == b'"' {
                    break;
                }
                j += 1;
            }
            if j < bytes.len() {
                let lit = &s[start..j];
                out.push_str(&format!("b\"{lit}\\0\".as_ptr() as *const i8"));
                i = j + 1;
                continue;
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

pub fn convert_expr(input: &str) -> String {
    let mut s = input.replace("cpu->", "cpu.");
    s = replace_addr_of(s);
    s = replace_not_cpu(&s);
    if let Some(pos) = s.find("if (") {
        if let Some(close) = find_matching_paren(&s, pos + 3) {
            if s[close + 1..].starts_with(" {") {
                let cond = boolify(&s[pos + 4..close]);
                s = format!("{}if {cond} {{{}", &s[..pos], &s[close + 3..]);
            }
        }
    }
    s = replace_u_suffix(&s);
    for (c, r) in [
        ("M8(", "mem_u8("),
        ("M16(", "mem_u16("),
        ("M32(", "mem_u32("),
        ("M64(", "mem_u64("),
        ("MF32(", "mem_f32("),
        ("MF64(", "mem_f64("),
    ] {
        s = s.replace(c, r);
    }
    s = replace_c_casts(s);
    s = replace_string_literals(&s);
    s = s.replace('~', "!");
    s = s.replace("cpu.ecx--;", "cpu.ecx -= 1;");
    s = replace_ternaries(s);
    s
}

pub fn convert_line(line: &str, blocks: &HashMap<u32, usize>) -> Option<String> {
    let s = line.trim();
    if s.is_empty() || s.starts_with("/*") {
        return None;
    }
    if s.starts_with("{ ") && s.matches(';').count() > 1 {
        let trimmed = s.strip_prefix("{ ").unwrap();
        let (inner_str, closing) = if let Some(no_end) = trimmed.strip_suffix('}') {
            (no_end, " }")
        } else {
            (trimmed, "")
        };
        let parts: Vec<String> = inner_str
            .split(';')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .filter_map(|p| convert_line(&format!("{p};"), blocks))
            .collect();
        return Some(format!("{{ {}{closing}", parts.join(" ")));
    }
    if s.starts_with("L_") && s.ends_with(": ;") {
        return None;
    }
    if let Some(rest) = s.strip_prefix("goto L_").and_then(|r| r.strip_suffix(';')) {
        if let Ok(addr) = u32::from_str_radix(rest, 16) {
            return Some(format!("{{ block = {}; continue 'blocks; }}", blocks[&addr]));
        }
    }
    if let Some(cond_raw) = s.strip_prefix("if (").and_then(|r| r.strip_suffix(") {")) {
        let cond = boolify(convert_expr(cond_raw).trim());
        return Some(format!("if {cond} {{"));
    }
    if let Some(rest) = s.strip_prefix("case 0x") {
        if let Some((hex_val, tail)) = rest.split_once("u: goto L_") {
            if let Some(addr_hex) = tail.strip_suffix(';') {
                if let Ok(addr) = u32::from_str_radix(addr_hex, 16) {
                    return Some(format!(
                        "0x{hex_val} => {{ block = {}; continue 'blocks; }},",
                        blocks[&addr]
                    ));
                }
            }
        }
    }
    if s == "switch (t_) {" {
        return Some("match t_ {".into());
    }
    if let Some(rest) = s.strip_prefix("default: ") {
        return Some(format!("_ => {{ {} }},", convert_expr(rest)));
    }
    if s == "}" || s == "} }" {
        return Some(s.to_string());
    }

    let (prefix, rest) = if let Some(r) = s.strip_prefix("{ ") {
        ("{ ", r)
    } else {
        ("", s)
    };

    if let Some(name) = rest
        .strip_prefix("uint32_t ")
        .and_then(|r| r.strip_suffix(';'))
        .filter(|n| n.bytes().all(is_ident_char))
    {
        return Some(format!("{prefix}let mut {name} = 0u32;"));
    }

    if let Some(decl_rest) = rest.strip_prefix("uint32_t ") {
        if let Some(no_semi) = decl_rest.strip_suffix(';') {
            if let Some((first_name, rhs)) = no_semi.split_once(" = ") {
                if let Some((rhs1, rhs2)) = rhs.split_once(", b_ = ") {
                    return Some(format!(
                        "{prefix}let {first_name} = {}; let b_ = {};",
                        convert_expr(rhs1),
                        convert_expr(rhs2)
                    ));
                }
                return Some(format!("{prefix}let {first_name} = {};", convert_expr(rhs)));
            }
        }
    }

    let out = convert_expr(rest);
    let (write_expr, suffix) = if let Some(stripped) = out.strip_suffix(" }") {
        (stripped, " }")
    } else {
        (out.as_str(), "")
    };

    if let Some(no_semi) = write_expr.strip_suffix(';') {
        if let Some((lhs, rhs)) = no_semi.split_once(" = ") {
            if let Some((cond, branches)) = rhs.split_once(" ? ") {
                if let Some((t_br, f_br)) = branches.split_once(" : ") {
                    let bcond = boolify(strip_outer_parens(cond));
                    return Some(format!(
                        "{prefix}{lhs} = if {bcond} {{ {} }} else {{ {} }};{suffix}",
                        t_br.trim(),
                        f_br.trim()
                    ));
                }
            }
        }
    }

    for fn_name in ["mem_u8", "mem_u16", "mem_u32", "mem_u64", "mem_f32", "mem_f64"] {
        let pat = format!("{fn_name}(");
        if let Some(rest_m) = write_expr.strip_prefix(&pat) {
            if let Some(close) = find_matching_paren(write_expr, fn_name.len()) {
                let after = &write_expr[close + 1..];
                if let Some(rhs) = after.strip_prefix(" = ").and_then(|r| r.strip_suffix(';')) {
                    let arg = &rest_m[..close - fn_name.len() - 1];
                    let setter = fn_name.replacen("mem_", "mem_set_", 1);
                    return Some(format!("{prefix}{setter}({arg}, {rhs});{suffix}"));
                }
            }
        }
    }

    Some(format!("{prefix}{out}"))
}

pub const RUNTIME_EXTERNS: &str = r#"    pub fn oto_x86_adc(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32;
    pub fn oto_x86_add(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32;
    pub fn oto_x86_and(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32;
    pub fn x86_bad_cont(r#fn: u32);
    pub fn x86_bad_target(addr: u32);
    pub fn oto_x86_bt(c: *mut Cpu, a: u32, bit: u32, size: i32) -> u32;
    pub fn oto_x86_bts(c: *mut Cpu, a: u32, bit: u32, size: i32) -> u32;
    pub fn x86_call_stdcall(target: u32, args: *const u32, nargs: i32) -> u32;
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
    pub fn x86_fistt_mem(c: *mut Cpu, ea: u32, bits: i32);
    pub fn x86_fld(c: *mut Cpu, v: f64);
    pub fn x86_fld_const(c: *mut Cpu, which: i32);
    pub fn x86_fld_mem(c: *mut Cpu, ea: u32, bits: i32);
    pub fn x86_fld_st(c: *mut Cpu, i: i32);
    pub fn x86_fldcw(c: *mut Cpu, cw: u32);
    pub fn x86_fldenv(c: *mut Cpu, ea: u32);
    pub fn x86_fpatan(c: *mut Cpu);
    pub fn x86_fprem(c: *mut Cpu);
    pub fn x86_fprem1(c: *mut Cpu);
    pub fn x86_fptan(c: *mut Cpu);
    pub fn x86_fpu_arith(c: *mut Cpu, op: i32, a: i32, b: i32, rev: i32, pop: i32);
    pub fn x86_fpu_arith_mem(c: *mut Cpu, op: i32, ea: u32, bits: i32, rev: i32, pop: i32);
    pub fn x86_fpu_iarith_mem(c: *mut Cpu, op: i32, ea: u32, bits: i32, rev: i32);
    pub fn x86_fpu_cmp(c: *mut Cpu, i: i32, pop2: i32);
    pub fn x86_fpu_cmp_mem(c: *mut Cpu, ea: u32, bits: i32, pop: i32);
    pub fn x86_fpu_icmp_mem(c: *mut Cpu, ea: u32, bits: i32, pop: i32);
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
    pub fn x86_i2d(v: u32) -> u64;
    pub fn x86_i2f(v: u32) -> u32;
    pub fn x86_idiv(c: *mut Cpu, src: u32, size: i32);
    pub fn x86_imul1(c: *mut Cpu, src: u32, size: i32);
    pub fn oto_x86_imul2(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32;
    pub fn oto_x86_inc(c: *mut Cpu, a: u32, size: i32) -> u32;
    pub fn x86_is_native_thunk(addr: u32) -> i32;
    pub fn oto_x86_jump(c: *mut Cpu, target: u32);
    pub fn x86_lahf(c: *mut Cpu);
    pub fn x86_leave(c: *mut Cpu);
    pub fn x86_mul(c: *mut Cpu, src: u32, size: i32);
    pub fn x86_native_call(slot: u32);
    pub fn x86_native_entry(thunk: u32) -> u32;
    pub fn x86_native_invoke(thunk: u32);
    pub fn x86_native_register(func: Option<unsafe extern "C" fn()>, nargs: i32) -> u32;
    pub fn x86_native_tail(slot: u32);
    pub fn oto_x86_neg(c: *mut Cpu, a: u32, size: i32) -> u32;
    pub fn oto_x86_or(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32;
    pub fn oto_x86_peek32(c: *mut Cpu) -> u32;
    pub fn x86_pextrw(c: *mut Cpu, r: i32, idx: i32) -> u32;
    pub fn x86_pinsrw_raw(c: *mut Cpu, r: i32, idx: i32, v: u64);
    pub fn x86_pmaddwd(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64);
    pub fn x86_pmaxsw(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64);
    pub fn x86_pminsw(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64);
    pub fn x86_pmovmskb(c: *mut Cpu, r: i32) -> u32;
    pub fn x86_pmulhw(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64);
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
    pub fn oto_x86_rcl(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32;
    pub fn oto_x86_rcr(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32;
    pub fn x86_rdtsc(c: *mut Cpu);
    pub fn oto_x86_ret_from(c: *mut Cpu, at: u32) -> u32;
    pub fn oto_x86_rol(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32;
    pub fn oto_x86_ror(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32;
    pub fn x86_run();
    pub fn x86_sahf(c: *mut Cpu);
    pub fn oto_x86_sar(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32;
    pub fn oto_x86_sbb(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32;
    pub fn oto_x86_shl(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32;
    pub fn oto_x86_shld(c: *mut Cpu, d: u32, s: u32, cnt: u32, size: i32) -> u32;
    pub fn oto_x86_shr(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32;
    pub fn oto_x86_shrd(c: *mut Cpu, d: u32, s: u32, cnt: u32, size: i32) -> u32;
    pub fn x86_shufpd(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64, imm: i32);
    pub fn oto_x86_signext(v: u32, bits: i32) -> u32;
    pub fn x86_sqrt(bits: u64) -> u64;
    pub fn x86_sse_comis(c: *mut Cpu, a: u64, b: u64);
    pub fn x86_sse_comiss(c: *mut Cpu, a: u64, b: u64);
    pub fn x86_sse_copy(c: *mut Cpu, d: i32, s: i32, size: i32);
    pub fn x86_sse_intop(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64, op: i32);
    pub fn x86_sse_padd(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64, dwords: i32, sub: i32);
    pub fn x86_sse_pd_op(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64, op: i32);
    pub fn x86_sse_load(c: *mut Cpu, ea: u32, size: i32) -> u64;
    pub fn x86_sse_load_xmm(c: *mut Cpu, r: i32, ea: u32, size: i32);
    pub fn x86_sse_setop(c: *mut Cpu, r: i32, size: i32, a: u64, b: u64, op: i32);
    pub fn x86_sse_store_xmm(c: *mut Cpu, r: i32, ea: u32, size: i32);
    pub fn x86_sse_unpck(c: *mut Cpu, r: i32, v_lo: u64, v_hi: u64, high: i32, qwords: i32);
    pub fn x86_st_get(c: *mut Cpu, i: i32) -> f64;
    pub fn x86_string(c: *mut Cpu, kind: i32, size: i32, rep: i32);
    pub fn oto_x86_sub(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32;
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
"#;

pub const RUNTIME_INLINE: &str = r#"pub unsafe fn x86_adc(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32 { oto_x86_adc(c, a, b, size) }
pub unsafe fn x86_add(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32 { oto_x86_add(c, a, b, size) }
pub unsafe fn x86_and(c: *mut Cpu, a: u32, b: u32, size: i32) -> u32 { oto_x86_and(c, a, b, size) }
pub unsafe fn x86_bt(c: *mut Cpu, a: u32, bit: u32, size: i32) -> u32 { oto_x86_bt(c, a, bit, size) }
pub unsafe fn x86_bts(c: *mut Cpu, a: u32, bit: u32, size: i32) -> u32 { oto_x86_bts(c, a, bit, size) }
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
pub unsafe fn x86_rcl(c: *mut Cpu, a: u32, cnt: u32, size: i32) -> u32 { oto_x86_rcl(c, a, cnt, size) }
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
"#;

pub const RUNTIME_HEADER_PREFIX: &str = r#"// Generated by otomedius-tools - do not edit.
#![allow(non_snake_case, dead_code)]

use core::ffi::c_void;
use std::ptr;

pub const X86_RET_SENTINEL: u32 = 0xFFFFFFF1;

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
"#;

pub const RUNTIME_HEADER_SUFFIX: &str = r#"}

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
"#;

pub struct RustEmitter<'a> {
    pub prog: &'a Program,
    pub emitter: Emitter<'a>,
    pub out: Vec<String>,
    pub fallthroughs: BTreeSet<u32>,
    pub owner_by_addr: HashMap<u32, (u32, usize)>,
}

impl<'a> RustEmitter<'a> {
    pub fn new(prog: &'a Program) -> Self {
        Self {
            prog,
            emitter: Emitter::new(prog),
            out: Vec::new(),
            fallthroughs: BTreeSet::new(),
            owner_by_addr: HashMap::new(),
        }
    }

    pub fn function(&mut self, fn_ir: &mut Func) -> BTreeMap<u32, usize> {
        fn_ir.split(self.prog);
        let own: HashSet<u32> = fn_ir.addrs.iter().copied().collect();
        let mut cont_of = BTreeMap::new();
        let mut cid = 0usize;
        for blk in &fn_ir.blocks {
            if blk.start == fn_ir.entry {
                continue;
            }
            cid += 1;
            cont_of.insert(blk.start, cid);
        }
        let mut blocks = HashMap::new();
        blocks.insert(fn_ir.entry, 0usize);
        for (&a, &n) in &cont_of {
            blocks.insert(a, n);
        }

        self.out.push("#[unsafe(no_mangle)]".into());
        self.out.push(format!("pub unsafe extern \"C\" fn {}() {{", fn_ir.name));
        self.out.push("  let cpu = &mut *x86_cpu();".into());
        if !cont_of.is_empty() {
            self.out.push("  let mut block: u32 = match cpu.cont {".into());
            for (&a, &n) in &cont_of {
                self.out.push(format!("    {n} => {},", blocks[&a]));
            }
            self.out.push("    _ => 0,".into());
            self.out.push("  };".into());
            self.out.push("  cpu.cont = 0;".into());
        } else {
            self.out.push("  let mut block: u32 = 0;".into());
        }
        self.out.push("  'blocks: loop {".into());
        self.out.push("    match block {".into());
        for blk in &fn_ir.blocks {
            let blk_id = blocks[&blk.start];
            self.out.push(format!("      {blk_id} => {{"));
            for (addr, insn) in &blk.insns {
                self.owner_by_addr.insert(*addr, (fn_ir.entry, blk_id));
                for line in self.emitter.translate(insn, &own) {
                    if let Some(rust) = convert_line(&line, &blocks) {
                        self.out.push(format!("        {rust}"));
                    }
                }
            }
            if let Some((_, last)) = blk.insns.last() {
                let m = last.mnemonic.as_str();
                if !matches!(
                    m,
                    "call" | "jmp" | "ret" | "retf" | "iret" | "iretd" | "hlt" | "ud2"
                ) && !is_cond_jump(m)
                {
                    let nxt = last.addr + last.size;
                    if let Some(&b) = blocks.get(&nxt) {
                        self.out.push(format!("        {{ block = {b}; continue 'blocks; }}"));
                    } else {
                        self.fallthroughs.insert(nxt);
                        self.out.push(format!("        cpu.eip = 0x{nxt:x}u32; return;"));
                    }
                }
            }
            self.out.push("      }".into());
        }
        self.out.push("      _ => unreachable!(),".into());
        self.out.push("    }".into());
        self.out.push("  }".into());
        self.out.push("}".into());
        self.out.push(String::new());
        cont_of
    }
}

pub fn write_all(
    prog: &Program,
    funcs: &mut [Func],
    out_dir: &Path,
    chunk: usize,
) -> std::io::Result<(usize, usize)> {
    fs::create_dir_all(out_dir)?;
    let runtime_src = format!(
        "{RUNTIME_HEADER_PREFIX}{RUNTIME_EXTERNS}{RUNTIME_HEADER_SUFFIX}{RUNTIME_INLINE}\n"
    );
    fs::write(out_dir.join("runtime.rs"), runtime_src)?;

    let mut table: BTreeMap<u32, (u32, usize)> =
        funcs.iter().map(|f| (f.entry, (f.entry, 0))).collect();
    let mut modules = Vec::new();
    let mut all_fallthroughs = BTreeSet::new();
    let mut owner_by_addr = HashMap::new();

    for (chunk_idx, part) in funcs.chunks_mut(chunk).enumerate() {
        let name = format!("gen_{chunk_idx:03}");
        let mut em = RustEmitter::new(prog);
        for f in part.iter_mut() {
            let conts = em.function(f);
            for (addr, cid) in conts {
                table.entry(addr).or_insert((f.entry, cid));
            }
        }
        all_fallthroughs.extend(em.fallthroughs);
        owner_by_addr.extend(em.owner_by_addr);
        fs::write(
            out_dir.join(format!("{name}.rs")),
            format!("use crate::runtime::*;\n\n{}", em.out.join("\n")),
        )?;
        modules.push(name);
    }

    for addr in all_fallthroughs {
        if !table.contains_key(&addr) {
            if let Some(&owner) = owner_by_addr.get(&addr) {
                table.insert(addr, owner);
            }
        }
    }

    let mut lib_rs = String::new();
    lib_rs.push_str("// Generated by otomedius-tools - do not edit.\n");
    lib_rs.push_str("#![allow(unused_parens, unused_labels, unused_variables, unused_mut, unused_assignments, non_snake_case, dead_code, private_interfaces, unused_comparisons, unreachable_code)]\n");
    lib_rs.push_str("pub mod runtime;\n");
    for name in &modules {
        lib_rs.push_str(&format!("mod {name};\n"));
    }
    for name in &modules {
        lib_rs.push_str(&format!("pub use {name}::*;\n"));
    }
    lib_rs.push_str("\n#[repr(C)]\npub struct X86Entry {\n    addr: u32,\n    cont: u16,\n    func: Option<unsafe extern \"C\" fn()>,\n}\n");
    lib_rs.push_str("unsafe impl Sync for X86Entry {}\n");
    lib_rs.push_str(&format!(
        "\n#[unsafe(no_mangle)]\npub static x86_entries: [X86Entry; {}] = [\n",
        table.len()
    ));
    let names: HashMap<u32, &str> = funcs.iter().map(|f| (f.entry, f.name.as_str())).collect();
    for (&addr, &(owner, cont)) in &table {
        lib_rs.push_str(&format!(
            "  X86Entry {{ addr: 0x{addr:08x}u32, cont: {cont}u16, func: Some({}) }},\n",
            names[&owner]
        ));
    }
    lib_rs.push_str("];\n");
    lib_rs.push_str(&format!(
        "#[unsafe(no_mangle)]\npub static x86_entry_count: u32 = {};\n",
        table.len()
    ));
    fs::write(out_dir.join("lib.rs"), lib_rs)?;

    let cargo_toml = "[package]\nname = \"otomedius-gen\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
        [workspace]\n\n\
        [lib]\nname = \"otomedius_gen\"\npath = \"lib.rs\"\ncrate-type = [\"staticlib\"]\n\n\
        [profile.release]\nopt-level = 1\ndebug = false\nlto = false\ncodegen-units = 256\npanic = \"abort\"\n";
    fs::write(out_dir.join("Cargo.toml"), cargo_toml)?;

    Ok((modules.len(), table.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::PE;
    use crate::xdis::{decode_one, Program};
    use std::collections::HashSet;

    fn make_dummy_prog(bytes: &[u8]) -> Program {
        let mut pe_bytes = vec![0u8; 0x1000];
        pe_bytes[0] = b'M';
        pe_bytes[1] = b'Z';
        pe_bytes[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        let off = 0x80;
        pe_bytes[off..off + 4].copy_from_slice(b"PE\0\0");
        pe_bytes[off + 4..off + 6].copy_from_slice(&0x14Cu16.to_le_bytes());
        pe_bytes[off + 6..off + 8].copy_from_slice(&1u16.to_le_bytes());
        pe_bytes[off + 20..off + 22].copy_from_slice(&0xE0u16.to_le_bytes());
        let opt = off + 24;
        pe_bytes[opt..opt + 2].copy_from_slice(&0x10Bu16.to_le_bytes());
        pe_bytes[opt + 16..opt + 20].copy_from_slice(&0x1000u32.to_le_bytes());
        pe_bytes[opt + 28..opt + 32].copy_from_slice(&0x0040_0000u32.to_le_bytes());
        pe_bytes[opt + 32..opt + 36].copy_from_slice(&0x1000u32.to_le_bytes());
        pe_bytes[opt + 36..opt + 40].copy_from_slice(&0x200u32.to_le_bytes());
        pe_bytes[opt + 56..opt + 60].copy_from_slice(&0x2000u32.to_le_bytes());
        pe_bytes[opt + 60..opt + 64].copy_from_slice(&0x200u32.to_le_bytes());
        let sec = opt + 0xE0;
        pe_bytes[sec..sec + 5].copy_from_slice(b".text");
        pe_bytes[sec + 8..sec + 12].copy_from_slice(&0x1000u32.to_le_bytes());
        pe_bytes[sec + 12..sec + 16].copy_from_slice(&0x1000u32.to_le_bytes());
        pe_bytes[sec + 16..sec + 20].copy_from_slice(&0x200u32.to_le_bytes());
        pe_bytes[sec + 20..sec + 24].copy_from_slice(&0x200u32.to_le_bytes());
        pe_bytes[sec + 36..sec + 40].copy_from_slice(&0x6000_0020u32.to_le_bytes());
        pe_bytes[0x200..0x200 + bytes.len()].copy_from_slice(bytes);
        let pe = PE::from_bytes(pe_bytes).unwrap();
        Program::new(pe, HashSet::new())
    }

    fn emit_one(bytes: &[u8]) -> String {
        let prog = make_dummy_prog(bytes);
        let insn = decode_one(&prog.image, 0x0040_1000).expect("decode failed");
        let mut em = Emitter::new(&prog);
        let own = HashSet::from([0x0040_1000]);
        let blocks = HashMap::new();
        em.translate(&insn, &own)
            .into_iter()
            .filter_map(|l| convert_line(&l, &blocks))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn emits_key_x86_sse_x87_patterns() {
        assert_eq!(emit_one(&[0xF3, 0xA5]), "x86_string(cpu, 0, 4, 1);"); // rep movsd
        assert_eq!(emit_one(&[0xF3, 0xAA]), "x86_string(cpu, 1, 1, 1);"); // rep stosb
        assert!(emit_one(&[0x99]).contains("cpu.edx = if")); // cdq
        assert!(emit_one(&[0x66, 0x98]).contains("0xFFu32")); // cbw
        assert!(emit_one(&[0xD1, 0xE0]).contains("x86_shl")); // sal eax, 1
        assert!(emit_one(&[0xD1, 0xD0]).contains("x86_rcl")); // rcl eax, 1
        let s = emit_one(&[0xF2, 0x0F, 0x10, 0x00]);
        assert!(s.contains("x86_sse_load_xmm(cpu, 0,") && s.contains("cpu.eax") && s.contains(", 2)"), "got: {s}"); // movsd xmm0, [eax]
        let s = emit_one(&[0xF2, 0x0F, 0x11, 0x00]);
        assert!(s.contains("x86_sse_store_xmm(cpu, 0,") && s.contains("cpu.eax") && s.contains(", 2)"), "got: {s}"); // movsd [eax], xmm0
        let s = emit_one(&[0x0F, 0x29, 0x00]);
        assert!(s.contains("x86_sse_store_xmm(cpu, 0,") && s.contains("cpu.eax") && s.contains(", 4)"), "got: {s}"); // movaps [eax], xmm0
        assert!(emit_one(&[0xF2, 0x0F, 0x2A, 0xC0]).contains("x86_i2d")); // cvtsi2sd xmm0, eax
        assert!(emit_one(&[0xF3, 0x0F, 0x2A, 0xC0]).contains("x86_i2f")); // cvtsi2ss xmm0, eax
        assert!(emit_one(&[0xF2, 0x0F, 0x51, 0xC0]).contains("x86_sqrt")); // sqrtsd xmm0, xmm0
        assert!(emit_one(&[0x0F, 0x2F, 0xC1]).contains("x86_sse_comiss")); // comiss xmm0, xmm1
        assert_eq!(emit_one(&[0x66, 0x0F, 0xD7, 0xC8]), "cpu.ecx = (x86_pmovmskb(cpu, 0)) as u32;"); // pmovmskb ecx, xmm0
        assert_eq!(emit_one(&[0x66, 0x0F, 0xC5, 0xD0, 0x02]), "cpu.edx = (x86_pextrw(cpu, 0, 2)) as u32;"); // pextrw edx, xmm0, 2
        assert!(emit_one(&[0xDA, 0x00]).contains("x86_fpu_iarith_mem")); // fiadd dword ptr [eax]
        assert!(emit_one(&[0xD8, 0xD1]).contains("x86_fpu_cmp(cpu, 1, 0)")); // fcom st(1)
    }
}
