//! Binary `.x` model parser: Rust translation of the original `xmodel` module.
//! Only the frame tree is parsed (animation sets are not needed yet).

#![forbid(unsafe_code)]

use std::sync::{Mutex, OnceLock};

const MAX_FRAMES: usize = 512;
const MAX_MESHES: usize = 32;
const MAX_VERTS: usize = 32768;
const MAX_FACES: usize = 32768;
const MAX_MATS: usize = 8;
const MAX_MODELS: usize = 12;
const XM_NAME: usize = 28;

const T_NAME: u16 = 1;
const T_STRING: u16 = 2;
const T_INTEGER: u16 = 3;
const T_GUID: u16 = 5;
const T_INTLIST: u16 = 6;
const T_FLOATLIST: u16 = 7;
const T_OBRACE: u16 = 10;
const T_CBRACE: u16 = 11;
const T_DOT: u16 = 18;
const T_OBRACKET: u16 = 14;
const T_CBRACKET: u16 = 15;
const T_SEMI: u16 = 20;
const T_TEMPLATE: u16 = 31;
const T_WORD: u16 = 40;
const T_DWORD: u16 = 41;
const T_FLOAT: u16 = 42;
const T_DOUBLE: u16 = 43;
const T_CHAR: u16 = 44;
const T_UCHAR: u16 = 45;
const T_SWORD: u16 = 46;
const T_SDWORD: u16 = 47;
const T_LPSTR: u16 = 49;
const T_CSTRING: u16 = 51;
const T_ARRAY: u16 = 52;

#[derive(Clone, Default)]
struct Member {
    name: String,
    kind: i32, // scalar token, or -1 for a template
    type_name: String,
    ndims: usize,
    dim_kind: [i32; 2],
    dim_num: [i32; 2],
    dim_ref: [String; 2],
}

impl Member {
    fn blank() -> Self {
        Self {
            dim_ref: [String::new(), String::new()],
            ..Default::default()
        }
    }
}

#[derive(Clone, Default)]
struct Template {
    name: String,
    members: Vec<Member>,
    has_extra: bool,
}

#[derive(Clone)]
struct Frame {
    name: String,
    parent: i32,
    matrix: [f32; 16],
    mesh: i32,
}

impl Default for Frame {
    fn default() -> Self {
        let mut matrix = [0.0f32; 16];
        matrix[0] = 1.0; matrix[5] = 1.0; matrix[10] = 1.0; matrix[15] = 1.0;
        Self { name: String::new(), parent: 0, matrix, mesh: -1 }
    }
}

#[derive(Clone, Default)]
struct Mesh {
    name: String,
    first_vert: usize,
    nverts: i32,
    first_face: usize,
    nfaces: i32,
    nmats: i32,
    mat: [f32; MAX_MATS * 4],
}

#[derive(Clone)]
struct Model {
    used: bool,
    is_player: i32,
    src: u64,
    size: u32,
    hash: u32,
    frames: Vec<Frame>,
    nframes: usize,
    meshes: Vec<Mesh>,
    nmeshes: usize,
    verts: Box<[f32]>,
    norms: Box<[f32]>,
    uvs: Box<[f32]>,
    idx: Box<[u32]>,
    facemat: Box<[u32]>,
    nverts: usize,
    nfaces: usize,
}

impl Model {
    fn blank() -> Self {
        Self {
            used: false, is_player: 0, src: 0, size: 0, hash: 0,
            frames: vec![Frame::default(); MAX_FRAMES], nframes: 0,
            meshes: vec![Mesh::default(); MAX_MESHES], nmeshes: 0,
            verts: vec![0.0; MAX_VERTS * 3].into_boxed_slice(),
            norms: vec![0.0; MAX_VERTS * 3].into_boxed_slice(),
            uvs: vec![0.0; MAX_VERTS * 2].into_boxed_slice(),
            idx: vec![0; MAX_FACES * 3].into_boxed_slice(),
            facemat: vec![0; MAX_FACES].into_boxed_slice(),
            nverts: 0, nfaces: 0,
        }
    }
}

static MODELS: OnceLock<Mutex<Vec<Model>>> = OnceLock::new();
static CURRENT: Mutex<i32> = Mutex::new(-1);

fn models() -> &'static Mutex<Vec<Model>> {
    MODELS.get_or_init(|| Mutex::new((0..MAX_MODELS).map(|_| Model::blank()).collect()))
}

#[derive(Default)]
struct Dict {
    names: Vec<(String, i32)>,
}

impl Dict {
    fn get(&self, name: &str) -> i32 {
        self.names.iter().find(|(n, _)| n == name).map(|(_, v)| *v).unwrap_or(0)
    }
    fn put(&mut self, name: &str, value: i32) {
        if self.names.len() < 8 {
            self.names.push((name.to_owned(), value));
        }
    }
}

struct Parser<'a> {
    data: &'a [u8],
    pos: usize,
    err: bool,
    verbose: bool,
    templates: Vec<Template>,
    ilist: usize,
    irem: i32,
    flist: usize,
    frem: i32,
    cur: Model,
}

impl<'a> Parser<'a> {
    fn new(data: &'a [u8], verbose: bool) -> Self {
        Self {
            data, pos: 0, err: false, verbose, templates: Vec::new(),
            ilist: 0, irem: 0, flist: 0, frem: 0, cur: Model::blank(),
        }
    }

    fn fail(&mut self, why: &str) {
        if !self.err && self.verbose {
            eprintln!("xmodel: {why} at 0x{:x}", self.pos);
        }
        self.err = true;
    }

    fn need(&mut self, n: usize) -> bool {
        if self.pos.saturating_add(n) > self.data.len() {
            self.fail("truncated");
            false
        } else { true }
    }

    fn u16(&mut self) -> u16 {
        if !self.need(2) { return 0; }
        let v = self.data[self.pos] as u16 | ((self.data[self.pos + 1] as u16) << 8);
        self.pos += 2;
        v
    }

    fn u32(&mut self) -> u32 {
        if !self.need(4) { return 0; }
        let v = self.data[self.pos] as u32
            | ((self.data[self.pos + 1] as u32) << 8)
            | ((self.data[self.pos + 2] as u32) << 16)
            | ((self.data[self.pos + 3] as u32) << 24);
        self.pos += 4;
        v
    }

    fn f32(&mut self) -> f32 { f32::from_bits(self.u32()) }

    fn peek(&mut self) -> u16 {
        if !self.need(2) { 0 }
        else { self.data[self.pos] as u16 | ((self.data[self.pos + 1] as u16) << 8) }
    }

    fn name(&mut self) -> String {
        let n = self.u32() as usize;
        if n > 0x1000 {
            self.fail("bad string length");
            return String::new();
        }
        if !self.need(n) { return String::new(); }
        let bytes = &self.data[self.pos..self.pos + n];
        self.pos += n;
        let text = String::from_utf8_lossy(bytes).into_owned();
        text.chars().take(XM_NAME - 1).collect()
    }

    fn expect(&mut self, token: u16) {
        let t = self.u16();
        if t != token { self.fail("unexpected token"); }
    }

    fn scalar_int(&mut self) -> i32 {
        match self.peek() {
            T_INTEGER | T_DWORD | T_SDWORD => { self.u16(); self.u32() as i32 }
            T_WORD | T_SWORD => { self.u16(); self.u16() as i32 }
            T_CHAR | T_UCHAR => { self.u16(); if self.need(1) { let v = self.data[self.pos]; self.pos += 1; v as i32 } else { 0 } }
            _ => { self.fail("expected an integer dimension"); 0 }
        }
    }

    fn vs_int(&mut self) -> i32 {
        if self.irem > 0 {
            let at = self.ilist;
            let v = self.data[at] as i32
                | ((self.data[at + 1] as i32) << 8)
                | ((self.data[at + 2] as i32) << 16)
                | ((self.data[at + 3] as i32) << 24);
            self.ilist += 4;
            self.irem -= 1;
            return v;
        }
        match self.peek() {
            T_INTLIST => {
                self.u16();
                let n = self.u32() as usize;
                if !self.need(n * 4) { self.fail("bad integer list"); return 0; }
                self.ilist = self.pos;
                self.pos += n * 4;
                self.irem = n as i32;
                self.vs_int()
            }
            T_INTEGER | T_DWORD | T_SDWORD | T_WORD | T_SWORD | T_CHAR | T_UCHAR => self.scalar_int(),
            _ => { self.fail("expected an integer value"); 0 }
        }
    }

    fn vs_float(&mut self) -> f32 {
        if self.frem > 0 {
            let at = self.flist;
            let v = self.data[at] as u32
                | ((self.data[at + 1] as u32) << 8)
                | ((self.data[at + 2] as u32) << 16)
                | ((self.data[at + 3] as u32) << 24);
            self.flist += 4;
            self.frem -= 1;
            return f32::from_bits(v);
        }
        match self.peek() {
            T_FLOATLIST => {
                self.u16();
                let n = self.u32() as usize;
                if !self.need(n * 4) { self.fail("bad float list"); return 0.0; }
                self.flist = self.pos;
                self.pos += n * 4;
                self.frem = n as i32;
                self.vs_float()
            }
            T_FLOAT => { self.u16(); self.f32() }
            T_DOUBLE => {
                self.u16();
                if !self.need(8) { return 0.0; }
                let mut bits = 0u64;
                for i in (0..8).rev() { bits = (bits << 8) | self.data[self.pos + i] as u64; }
                self.pos += 8;
                f64::from_bits(bits) as f32
            }
            _ => { self.fail("expected a float value"); 0.0 }
        }
    }

    fn vs_string(&mut self) {
        let t = self.peek();
        if t != T_STRING && t != T_LPSTR && t != T_CSTRING {
            self.fail("expected a string value");
            return;
        }
        self.u16();
        let _ = self.name();
    }

    fn find_tpl(&self, name: &str) -> i32 {
        self.templates.iter().position(|t| t.name == name).map(|i| i as i32).unwrap_or(-1)
    }

    fn is_inline(&self, tpl: i32) -> bool {
        if tpl < 0 { return false; }
        let name = self.templates[tpl as usize].name.as_str();
        matches!(name, "Vector" | "Vector4" | "Quaternion" | "Matrix4x4" | "Coords2d"
            | "ColorRGBA" | "ColorRGB" | "IndexedColor" | "MeshFace" | "FloatKeys"
            | "TimedFloatKeys")
    }

    fn parse_templates(&mut self) {
        while self.peek() == T_TEMPLATE {
            self.u16();
            self.expect(T_NAME);
            let tname = self.name();
            self.expect(T_OBRACE);
            self.expect(T_GUID);
            if !self.need(16) { return; }
            self.pos += 16;
            if self.templates.len() >= 32 { self.fail("too many templates"); return; }
            let mut tp = Template { name: tname, ..Default::default() };
            while !self.err && self.peek() != T_CBRACE {
                if self.peek() == T_OBRACKET {
                    self.u16();
                    if self.peek() == T_DOT {
                        while !self.err && self.peek() != T_CBRACKET { self.u16(); }
                        self.expect(T_CBRACKET);
                        tp.has_extra = true;
                        break;
                    }
                    self.expect(T_NAME);
                    let _ = self.name();
                    self.expect(T_GUID);
                    if !self.need(16) { return; }
                    self.pos += 16;
                    self.expect(T_CBRACKET);
                    tp.has_extra = true;
                    break;
                }
                if tp.members.len() >= 8 { self.fail("too many template members"); return; }
                let mut mb = Member::blank();
                let t = self.u16();
                if t == T_ARRAY {
                    let mt = self.u16();
                    if mt == T_NAME { mb.kind = -1; mb.type_name = self.name(); }
                    else { mb.kind = mt as i32; }
                    self.expect(T_NAME);
                    mb.name = self.name();
                } else if t == T_NAME {
                    mb.kind = -1;
                    mb.type_name = self.name();
                    self.expect(T_NAME);
                    mb.name = self.name();
                } else {
                    mb.kind = t as i32;
                    self.expect(T_NAME);
                    mb.name = self.name();
                }
                if self.peek() == T_OBRACKET {
                    self.u16();
                    while !self.err && self.peek() != T_CBRACKET {
                        let dt = self.u16();
                        if mb.ndims >= 2 { self.fail("too many dimensions"); return; }
                        if dt == T_NAME {
                            mb.dim_kind[mb.ndims] = 1;
                            mb.dim_ref[mb.ndims] = self.name();
                        } else {
                            mb.dim_kind[mb.ndims] = 0;
                            mb.dim_num[mb.ndims] = self.scalar_int();
                        }
                        mb.ndims += 1;
                    }
                    self.expect(T_CBRACKET);
                }
                if self.peek() == T_SEMI { self.u16(); }
                tp.members.push(mb);
            }
            self.expect(T_CBRACE);
            self.templates.push(tp);
        }
    }

    fn member_count(&self, mb: &Member, d: &Dict) -> i32 {
        let mut n: i32 = 1;
        for i in 0..mb.ndims {
            let v = if mb.dim_kind[i] != 0 { d.get(&mb.dim_ref[i]) } else { mb.dim_num[i] };
            n = n.saturating_mul(v);
        }
        n.max(0)
    }

    fn skip_inline(&mut self, tpl: i32, parent: &mut Dict) {
        let _ = parent;
        if tpl < 0 { self.fail("unknown template"); return; }
        let members = self.templates[tpl as usize].members.clone();
        let mut d = Dict::default();
        for mb in &members {
            let n = self.member_count(mb, &d);
            if mb.kind == -1 {
                let sub = self.find_tpl(&mb.type_name);
                for _ in 0..n { if self.err { break; } self.skip_inline(sub, &mut d); }
            } else if mb.kind == T_FLOAT as i32 || mb.kind == T_DOUBLE as i32 {
                for _ in 0..n { if self.err { break; } self.vs_float(); }
            } else if mb.kind == T_LPSTR as i32 || mb.kind == T_STRING as i32 || mb.kind == T_CSTRING as i32 {
                for _ in 0..n { if self.err { break; } self.vs_string(); }
            } else {
                let mut first = 0;
                for k in 0..n { if self.err { break; } let v = self.vs_int(); if k == 0 { first = v; } }
                if n == 1 { d.put(&mb.name, first); }
            }
        }
    }

    fn skip_object_body(&mut self, tname: &str) {
        let tpl = self.find_tpl(tname);
        if tpl < 0 { self.fail("unknown template"); return; }
        let members = self.templates[tpl as usize].members.clone();
        let has_extra = self.templates[tpl as usize].has_extra;
        let mut d = Dict::default();
        for mb in &members {
            let n = self.member_count(mb, &d);
            if mb.kind == -1 {
                let sub = self.find_tpl(&mb.type_name);
                for _ in 0..n {
                    if self.err { break; }
                    if self.is_inline(sub) { self.skip_inline(sub, &mut d); }
                    else { self.read_object(); }
                }
            } else if mb.kind == T_FLOAT as i32 || mb.kind == T_DOUBLE as i32 {
                for _ in 0..n { if self.err { break; } self.vs_float(); }
            } else if mb.kind == T_LPSTR as i32 || mb.kind == T_STRING as i32 || mb.kind == T_CSTRING as i32 {
                for _ in 0..n { if self.err { break; } self.vs_string(); }
            } else {
                let mut first = 0;
                for k in 0..n { if self.err { break; } let v = self.vs_int(); if k == 0 { first = v; } }
                if n == 1 { d.put(&mb.name, first); }
            }
            if self.peek() == T_SEMI { self.u16(); }
        }
        if has_extra {
            while !self.err && self.peek() != T_CBRACE { self.read_object(); }
        }
        self.expect(T_CBRACE);
    }

    fn new_frame(&mut self, parent: i32, name: &str) -> i32 {
        if self.cur.nframes >= MAX_FRAMES { self.fail("too many frames"); return 0; }
        let mut f = Frame { parent, mesh: -1, ..Default::default() };
        f.name = name.chars().take(XM_NAME - 1).collect();
        self.cur.frames[self.cur.nframes] = f;
        let index = self.cur.nframes as i32;
        self.cur.nframes += 1;
        index
    }

    fn new_mesh(&mut self, name: &str) -> i32 {
        if self.cur.nmeshes >= MAX_MESHES { self.fail("too many meshes"); return -1; }
        let mut m = Mesh::default();
        m.first_vert = self.cur.nverts;
        m.first_face = self.cur.nfaces;
        m.name = name.chars().take(XM_NAME - 1).collect();
        self.cur.meshes[self.cur.nmeshes] = m;
        let index = self.cur.nmeshes as i32;
        self.cur.nmeshes += 1;
        index
    }

    fn read_ftm(&mut self, frame: i32) {
        for i in 0..16 { self.cur.frames[frame as usize].matrix[i] = self.vs_float(); }
        let has_extra = self.find_tpl("FrameTransformMatrix")
            .pipe(|t| if t < 0 { false } else { self.templates[t as usize].has_extra });
        if has_extra { while !self.err && self.peek() != T_CBRACE { self.read_object(); } }
        self.expect(T_CBRACE);
    }

    fn read_normals(&mut self, mesh: i32) {
        let (first, nverts) = {
            let m = &self.cur.meshes[mesh as usize];
            (m.first_vert, m.nverts)
        };
        let n = self.vs_int();
        if n != nverts && self.verbose { eprintln!("xmodel: normals {n} != verts {nverts}"); }
        for i in 0..(n * 3).max(0) as usize {
            if self.err { break; }
            let val = self.vs_float();
            if first * 3 + i < self.cur.norms.len() {
                self.cur.norms[first * 3 + i] = val;
            }
        }
        let nf = self.vs_int();
        for _ in 0..nf.max(0) {
            if self.err { break; }
            let k3 = self.vs_int();
            for _ in 0..k3.max(0) { if self.err { break; } self.vs_int(); }
        }
        while !self.err && self.peek() != T_CBRACE { self.read_object(); }
        self.expect(T_CBRACE);
    }

    fn read_uvs(&mut self, mesh: i32) {
        let (first, nverts) = {
            let m = &self.cur.meshes[mesh as usize];
            (m.first_vert, m.nverts)
        };
        let n = self.vs_int();
        if n != nverts && self.verbose { eprintln!("xmodel: uvs {n} != verts {nverts}"); }
        for i in 0..(n * 2).max(0) as usize {
            if self.err { break; }
            let val = self.vs_float();
            if first * 2 + i < self.cur.uvs.len() {
                self.cur.uvs[first * 2 + i] = val;
            }
        }
        while !self.err && self.peek() != T_CBRACE { self.read_object(); }
        self.expect(T_CBRACE);
    }

    fn read_material(&mut self, mesh: i32, slot: i32) {
        if slot >= MAX_MATS as i32 { self.skip_object_body("Material"); return; }
        for i in 0..4 { self.cur.meshes[mesh as usize].mat[slot as usize * 4 + i] = self.vs_float(); }
        self.vs_float(); // power
        for _ in 0..3 { self.vs_float(); }
        for _ in 0..3 { self.vs_float(); }
        while !self.err && self.peek() != T_CBRACE { self.read_object(); }
        self.expect(T_CBRACE);
    }

    fn read_matlist(&mut self, mesh: i32) {
        let nm = self.vs_int();
        let nf = self.vs_int();
        self.cur.meshes[mesh as usize].nmats = nm;
        let first_face = self.cur.meshes[mesh as usize].first_face;
        for i in 0..nf.max(0) as usize {
            if self.err { break; }
            let fi = self.vs_int();
            if first_face + i < self.cur.nfaces && fi >= 0 {
                self.cur.facemat[first_face + i] = fi as u32;
            }
        }
        let mut slot = 0;
        while !self.err && self.peek() != T_CBRACE {
            self.expect(T_NAME);
            let tname = self.name();
            if self.peek() == T_NAME { self.u16(); let _ = self.name(); }
            self.expect(T_OBRACE);
            if tname == "Material" { self.read_material(mesh, slot); slot += 1; }
            else { self.skip_object_body(&tname); }
        }
        self.expect(T_CBRACE);
    }

    fn read_mesh(&mut self, frame: i32, name: &str) {
        let mesh = self.new_mesh(name);
        if mesh < 0 { return; }
        self.cur.frames[frame as usize].mesh = mesh;
        let nv = self.vs_int();
        if nv < 0 || self.cur.nverts + nv as usize > MAX_VERTS { self.fail("too many vertices"); return; }
        let first_vert = self.cur.meshes[mesh as usize].first_vert;
        self.cur.meshes[mesh as usize].nverts = nv;
        self.cur.nverts += nv as usize;
        for i in 0..(nv * 3).max(0) as usize {
            if self.err { break; }
            self.cur.verts[first_vert * 3 + i] = self.vs_float();
        }
        let nf = self.vs_int();
        if nf < 0 || self.cur.nfaces + nf as usize > MAX_FACES { self.fail("too many faces"); return; }
        let first_face = self.cur.meshes[mesh as usize].first_face;
        self.cur.meshes[mesh as usize].nfaces = nf;
        self.cur.nfaces += nf as usize;
        for i in 0..nf.max(0) as usize {
            if self.err { break; }
            let k3 = self.vs_int();
            for k in 0..k3.max(0) {
                if self.err { break; }
                let idx = self.vs_int();
                if k < 3 { self.cur.idx[(first_face + i) * 3 + k as usize] = idx as u32; }
            }
            if k3 != 3 { self.fail("non-triangle face"); }
        }
        while !self.err && self.peek() != T_CBRACE {
            self.expect(T_NAME);
            let tname = self.name();
            if self.peek() == T_NAME { self.u16(); let _ = self.name(); }
            self.expect(T_OBRACE);
            match tname.as_str() {
                "MeshNormals" => self.read_normals(mesh),
                "MeshTextureCoords" => self.read_uvs(mesh),
                "MeshMaterialList" => self.read_matlist(mesh),
                _ => self.skip_object_body(&tname),
            }
        }
        self.expect(T_CBRACE);
    }

    fn read_frame(&mut self, parent: i32, name: &str) {
        let frame = self.new_frame(parent, name);
        if self.err { return; }
        while !self.err && self.peek() != T_CBRACE {
            self.expect(T_NAME);
            let tname = self.name();
            let mut iname = String::new();
            if self.peek() == T_NAME { self.u16(); iname = self.name(); }
            self.expect(T_OBRACE);
            match tname.as_str() {
                "Frame" => self.read_frame(frame, &iname),
                "FrameTransformMatrix" => self.read_ftm(frame),
                "Mesh" => self.read_mesh(frame, &iname),
                _ => self.skip_object_body(&tname),
            }
        }
        self.expect(T_CBRACE);
    }

    fn read_object(&mut self) {
        self.expect(T_NAME);
        let tname = self.name();
        let mut iname = String::new();
        if self.peek() == T_NAME { self.u16(); iname = self.name(); }
        self.expect(T_OBRACE);
        if self.err { return; }
        if tname == "Frame" { self.read_frame(-1, &iname); }
        else { self.skip_object_body(&tname); }
    }
}

trait Pipe: Sized {
    fn pipe<T>(self, f: impl FnOnce(Self) -> T) -> T { f(self) }
}
impl Pipe for i32 {}

/// Switch-style variable: unset or `0` means disabled.
fn flag(name: &str) -> bool {
    std::env::var(name)
        .map(|v| !v.is_empty() && v != "0")
        .unwrap_or(false)
}

fn model_key(data: &[u8]) -> u32 {
    let mut hash = 2166136261u32;
    let limit = data.len().min(4096);
    for &b in &data[..limit] {
        hash ^= b as u32;
        hash = hash.wrapping_mul(16777619);
    }
    hash ^ data.len() as u32
}

pub(crate) fn parse(data: &[u8], size: u32, is_player: i32) -> i32 {
    // The C parser rejected anything that was not a binary .x image before
    // allocating a model slot; without this check arbitrary pak data could be
    // mistaken for a model and replace the player slot.
    if data.len() < 16
        || data.get(..4) != Some(&b"xof "[..])
        || data.get(8..11) != Some(&b"bin"[..])
        || (size as usize) < 16
    {
        return -1;
    }
    let key = model_key(data);
    let mut list = models().lock().unwrap_or_else(|e| e.into_inner());
    let mut slot = -1i32;
    let mut reuse = false;
    for (i, m) in list.iter().enumerate() {
        if m.used && m.hash == key && m.size == size && m.is_player == is_player {
            slot = i as i32;
            reuse = true;
            break;
        }
    }
    if slot < 0 {
        if is_player != 0 { slot = 0; }
        else {
            for i in 1..MAX_MODELS {
                if !list[i].used { slot = i as i32; break; }
            }
        }
        if slot < 0 { return -1; }
        list[slot as usize] = Model::blank();
        list[slot as usize].used = true;
        list[slot as usize].is_player = is_player;
        list[slot as usize].src = data.as_ptr() as u64;
        list[slot as usize].size = size;
        list[slot as usize].hash = key;
    }
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = slot;
    if reuse {
        return if list[slot as usize].nframes != 0 { 0 } else { -1 };
    }

    let verbose = flag("OTOMEDIUS_XMODEL_DBG");
    let mut parser = Parser::new(data, verbose);
    parser.pos = 16;
    parser.parse_templates();
    if parser.err { list[slot as usize].used = false; return -1; }
    while !parser.err && parser.pos < parser.data.len() {
        let before = parser.cur.nframes;
        parser.read_object();
        if parser.err { break; }
        if parser.cur.nframes > before { break; }
    }
    if parser.err || parser.cur.nframes == 0 { list[slot as usize].used = false; return -1; }
    list[slot as usize] = parser.cur;
    list[slot as usize].used = true;
    list[slot as usize].is_player = is_player;
    list[slot as usize].src = data.as_ptr() as u64;
    list[slot as usize].size = size;
    list[slot as usize].hash = key;
    0
}

fn current_model() -> usize { CURRENT.lock().unwrap_or_else(|e| e.into_inner()).max(0) as usize }

pub(crate) fn model() -> i32 { current_model() as i32 }

pub(crate) fn mesh_global(local: i32) -> i32 {
    if local < 0 || local >= models().lock().unwrap_or_else(|e| e.into_inner())[current_model()].nmeshes as i32 { -1 }
    else { current_model() as i32 * MAX_MESHES as i32 + local }
}

fn mesh_model(m: i32) -> Option<(usize, usize)> {
    if m < 0 { return None; }
    let mi = (m as usize) / MAX_MESHES;
    let local = (m as usize) % MAX_MESHES;
    let list = models().lock().unwrap_or_else(|e| e.into_inner());
    if mi >= MAX_MODELS || !list[mi].used || local >= list[mi].nmeshes { None } else { Some((mi, local)) }
}

macro_rules! mesh_field {
    ($name:ident, $ty:ty, $body:expr) => {
        pub(crate) fn $name(m: i32) -> $ty {
            match mesh_model(m) {
                Some((mi, local)) => {
                    let list = models().lock().unwrap_or_else(|e| e.into_inner());
                    let model = &list[mi];
                    #[allow(clippy::redundant_closure_call)]
                    ($body)(model, local)
                }
                None => Default::default(),
            }
        }
    };
}

pub(crate) fn frame_count() -> i32 { models().lock().unwrap_or_else(|e| e.into_inner())[current_model()].nframes as i32 }

pub(crate) fn frame_name(i: i32) -> *const std::ffi::c_char {
    static EMPTY: [std::ffi::c_char; 1] = [0];
    let list = models().lock().unwrap_or_else(|e| e.into_inner());
    let m = &list[current_model()];
    if i < 0 || i as usize >= m.nframes { EMPTY.as_ptr() }
    else { c_name(&m.frames[i as usize].name) }
}

pub(crate) fn frame_parent(i: i32) -> i32 {
    let list = models().lock().unwrap_or_else(|e| e.into_inner());
    let m = &list[current_model()];
    if i < 0 || i as usize >= m.nframes { -1 } else { m.frames[i as usize].parent }
}

pub(crate) fn frame_matrix(i: i32) -> *const f32 {
    let list = models().lock().unwrap_or_else(|e| e.into_inner());
    let m = &list[current_model()];
    if i < 0 || i as usize >= m.nframes { core::ptr::null() }
    else { m.frames[i as usize].matrix.as_ptr() }
}

pub(crate) fn frame_mesh(i: i32) -> i32 {
    let list = models().lock().unwrap_or_else(|e| e.into_inner());
    let m = &list[current_model()];
    if i < 0 || i as usize >= m.nframes { -1 } else { m.frames[i as usize].mesh }
}

mesh_field!(mesh_count_placeholder, i32, |_: &Model, _: usize| 0);

pub(crate) fn mesh_count() -> i32 { models().lock().unwrap_or_else(|e| e.into_inner())[current_model()].nmeshes as i32 }

pub(crate) fn mesh_name(m: i32) -> *const std::ffi::c_char {
    static EMPTY: [std::ffi::c_char; 1] = [0];
    match mesh_model(m) {
        Some((mi, local)) => c_name(&models().lock().unwrap_or_else(|e| e.into_inner())[mi].meshes[local].name),
        None => EMPTY.as_ptr(),
    }
}

pub(crate) fn mesh_nverts(m: i32) -> i32 {
    match mesh_model(m) { Some((mi, l)) => models().lock().unwrap_or_else(|e| e.into_inner())[mi].meshes[l].nverts, None => 0 }
}
pub(crate) fn mesh_nfaces(m: i32) -> i32 {
    match mesh_model(m) { Some((mi, l)) => models().lock().unwrap_or_else(|e| e.into_inner())[mi].meshes[l].nfaces, None => 0 }
}
pub(crate) fn mesh_nmats(m: i32) -> i32 {
    match mesh_model(m) { Some((mi, l)) => models().lock().unwrap_or_else(|e| e.into_inner())[mi].meshes[l].nmats, None => 0 }
}

pub(crate) fn mesh_pos(m: i32) -> *const f32 {
    match mesh_model(m) { Some((mi, l)) => { let list = models().lock().unwrap_or_else(|e| e.into_inner()); let mo = &list[mi]; crate::abi::ptr_offset(mo.verts.as_ptr(), mo.meshes[l].first_vert * 3) }, None => core::ptr::null() }
}
pub(crate) fn mesh_norm(m: i32) -> *const f32 {
    match mesh_model(m) { Some((mi, l)) => { let list = models().lock().unwrap_or_else(|e| e.into_inner()); let mo = &list[mi]; crate::abi::ptr_offset(mo.norms.as_ptr(), mo.meshes[l].first_vert * 3) }, None => core::ptr::null() }
}
pub(crate) fn mesh_uv(m: i32) -> *const f32 {
    match mesh_model(m) { Some((mi, l)) => { let list = models().lock().unwrap_or_else(|e| e.into_inner()); let mo = &list[mi]; crate::abi::ptr_offset(mo.uvs.as_ptr(), mo.meshes[l].first_vert * 2) }, None => core::ptr::null() }
}
pub(crate) fn mesh_idx(m: i32) -> *const u32 {
    match mesh_model(m) { Some((mi, l)) => { let list = models().lock().unwrap_or_else(|e| e.into_inner()); let mo = &list[mi]; crate::abi::ptr_offset(mo.idx.as_ptr(), mo.meshes[l].first_face * 3) }, None => core::ptr::null() }
}
pub(crate) fn mesh_facemat(m: i32) -> *const u32 {
    match mesh_model(m) { Some((mi, l)) => { let list = models().lock().unwrap_or_else(|e| e.into_inner()); let mo = &list[mi]; crate::abi::ptr_offset(mo.facemat.as_ptr(), mo.meshes[l].first_face) }, None => core::ptr::null() }
}
pub(crate) fn mesh_matcolor(m: i32, mat: i32) -> *const f32 {
    match mesh_model(m) {
        Some((mi, l)) if mat >= 0 && mat < MAX_MATS as i32 => {
            let list = models().lock().unwrap_or_else(|e| e.into_inner());
            let mo = &list[mi];
            crate::abi::ptr_offset(mo.meshes[l].mat.as_ptr(), mat as usize * 4)
        }
        _ => core::ptr::null(),
    }
}

fn c_name(text: &str) -> *const std::ffi::c_char {
    static INTERNED: OnceLock<Mutex<std::collections::HashMap<String, &'static std::ffi::CStr>>> =
        OnceLock::new();
    let map = INTERNED.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&existing) = guard.get(text) {
        return existing.as_ptr();
    }
    let bytes = std::ffi::CString::new(text.as_bytes()).unwrap_or_default();
    let leaked: &'static std::ffi::CStr = Box::leak(bytes.into_boxed_c_str());
    guard.insert(text.to_owned(), leaked);
    leaked.as_ptr()
}
