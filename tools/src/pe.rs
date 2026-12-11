//! Minimal PE32 reader used by the Otomedius static recompiler.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Section {
    pub name: String,
    pub va: u32,
    pub vsize: u32,
    pub raw: u32,
    pub rawsize: u32,
    pub characteristics: u32,
}

impl Section {
    pub fn end(&self) -> u32 {
        self.va.saturating_add(self.vsize.max(self.rawsize))
    }

    pub fn readable(&self) -> bool {
        (self.characteristics & 0x4000_0000) != 0
    }

    pub fn writeable(&self) -> bool {
        (self.characteristics & 0x8000_0000) != 0
    }

    pub fn executable(&self) -> bool {
        (self.characteristics & 0x2000_0000) != 0
    }
}

#[derive(Debug, Clone)]
pub struct PE {
    pub data: Vec<u8>,
    pub machine: u16,
    pub timestamp: u32,
    pub characteristics: u16,
    pub entry: u32,
    pub image_base: u32,
    pub section_align: u32,
    pub file_align: u32,
    pub size_of_image: u32,
    pub size_of_headers: u32,
    pub subsystem: u16,
    pub dll_chars: u16,
    pub stack_reserve: u32,
    pub dirs: Vec<(u32, u32)>,
    pub sections: Vec<Section>,
    pub overlay: Vec<u8>,
}

fn u16_le(d: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([d[off], d[off + 1]])
}

fn u32_le(d: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([d[off], d[off + 1], d[off + 2], d[off + 3]])
}

#[derive(Debug, Clone)]
pub enum ImportSym {
    Ordinal(u16),
    Name(String),
}

impl PE {
    pub fn open(path: &Path) -> Result<Self, String> {
        let data = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_bytes(data)
    }

    pub fn from_bytes(d: Vec<u8>) -> Result<Self, String> {
        if d.len() < 0x40 || &d[..2] != b"MZ" {
            return Err("not an MZ executable".into());
        }
        let lfanew = u32_le(&d, 0x3C) as usize;
        if lfanew + 24 > d.len() || &d[lfanew..lfanew + 4] != b"PE\0\0" {
            return Err("missing PE signature".into());
        }
        let coff = lfanew + 4;
        let machine = u16_le(&d, coff);
        let nsec = u16_le(&d, coff + 2) as usize;
        let timestamp = u32_le(&d, coff + 4);
        let optsize = u16_le(&d, coff + 16) as usize;
        let characteristics = u16_le(&d, coff + 18);
        if machine != 0x14C {
            return Err(format!("not an i386 image (machine {machine:#x})"));
        }
        let opt = coff + 20;
        let magic = u16_le(&d, opt);
        if magic != 0x10B {
            return Err(format!("not a PE32 image (magic {magic:#x})"));
        }
        let entry = u32_le(&d, opt + 16);
        let image_base = u32_le(&d, opt + 28);
        let section_align = u32_le(&d, opt + 32);
        let file_align = u32_le(&d, opt + 36);
        let size_of_image = u32_le(&d, opt + 56);
        let size_of_headers = u32_le(&d, opt + 60);
        let subsystem = u16_le(&d, opt + 68);
        let dll_chars = u16_le(&d, opt + 70);
        let stack_reserve = u32_le(&d, opt + 72);
        let ndirs = u32_le(&d, opt + 92) as usize;
        let mut dirs = Vec::new();
        for i in 0..ndirs.min(16) {
            let rva = u32_le(&d, opt + 96 + i * 8);
            let size = u32_le(&d, opt + 96 + i * 8 + 4);
            dirs.push((rva, size));
        }

        let so = opt + optsize;
        let mut sections = Vec::with_capacity(nsec);
        for i in 0..nsec {
            let o = so + i * 40;
            let name_bytes = &d[o..o + 8];
            let end = name_bytes.iter().position(|&b| b == 0).unwrap_or(8);
            let name = name_bytes[..end].iter().map(|&b| b as char).collect();
            let vsize = u32_le(&d, o + 8);
            let va = u32_le(&d, o + 12);
            let rawsize = u32_le(&d, o + 16);
            let raw = u32_le(&d, o + 20);
            let schars = u32_le(&d, o + 36);
            sections.push(Section {
                name,
                va,
                vsize,
                raw,
                rawsize,
                characteristics: schars,
            });
        }
        sections.sort_by_key(|s| s.va);

        let mut overlay_start = size_of_headers as usize;
        for s in &sections {
            if s.rawsize > 0 {
                overlay_start = overlay_start.max(s.raw as usize + s.rawsize as usize);
            }
        }
        let overlay = if overlay_start < d.len() {
            d[overlay_start..].to_vec()
        } else {
            Vec::new()
        };

        Ok(Self {
            data: d,
            machine,
            timestamp,
            characteristics,
            entry,
            image_base,
            section_align,
            file_align,
            size_of_image,
            size_of_headers,
            subsystem,
            dll_chars,
            stack_reserve,
            dirs,
            sections,
            overlay,
        })
    }

    pub fn section_of(&self, rva: u32) -> Option<&Section> {
        self.sections.iter().find(|s| s.va <= rva && rva < s.end())
    }

    pub fn rva_to_off(&self, rva: u32) -> Option<usize> {
        let Some(s) = self.section_of(rva) else {
            return (rva < self.size_of_headers).then_some(rva as usize);
        };
        let delta = rva - s.va;
        if delta >= s.rawsize {
            None
        } else {
            Some((s.raw + delta) as usize)
        }
    }

    pub fn cstr(&self, rva: u32) -> String {
        let Some(off) = self.rva_to_off(rva) else {
            return String::new();
        };
        let end = self.data[off..]
            .iter()
            .position(|&b| b == 0)
            .map(|p| off + p)
            .unwrap_or(self.data.len());
        self.data[off..end].iter().map(|&b| b as char).collect()
    }

    pub fn image(&self) -> Vec<u8> {
        let size = self.size_of_image.max(self.size_of_headers) as usize;
        let mut img = vec![0u8; size];
        let hdr_n = (self.size_of_headers as usize).min(self.data.len()).min(size);
        img[..hdr_n].copy_from_slice(&self.data[..hdr_n]);
        for s in &self.sections {
            let s_raw = s.raw as usize;
            let s_va = s.va as usize;
            if s_raw < self.data.len() && s_va < size {
                let n = (s.rawsize as usize)
                    .min(self.data.len() - s_raw)
                    .min(size - s_va);
                img[s_va..s_va + n].copy_from_slice(&self.data[s_raw..s_raw + n]);
            }
        }
        img
    }

    pub fn imports(&self) -> Vec<(String, Vec<(ImportSym, u32, Option<u16>)>)> {
        if self.dirs.len() < 2 || self.dirs[1].0 == 0 {
            return Vec::new();
        }
        let Some(mut off) = self.rva_to_off(self.dirs[1].0) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        while off + 20 <= self.data.len() {
            let ilt = u32_le(&self.data, off);
            let name_rva = u32_le(&self.data, off + 12);
            let iat = u32_le(&self.data, off + 16);
            if ilt == 0 && name_rva == 0 && iat == 0 {
                break;
            }
            let dll = self.cstr(name_rva).to_ascii_lowercase();
            let mut funcs = Vec::new();
            let mut t_opt = self.rva_to_off(if ilt != 0 { ilt } else { iat });
            let mut k = 0u32;
            while let Some(t) = t_opt {
                if t + 4 > self.data.len() {
                    break;
                }
                let v = u32_le(&self.data, t);
                if v == 0 {
                    break;
                }
                if (v & 0x8000_0000) != 0 {
                    funcs.push((ImportSym::Ordinal((v & 0xFFFF) as u16), iat + k * 4, None));
                } else {
                    let hint = self
                        .rva_to_off(v)
                        .filter(|&o| o + 2 <= self.data.len())
                        .map(|o| u16_le(&self.data, o));
                    funcs.push((ImportSym::Name(self.cstr(v + 2)), iat + k * 4, hint));
                }
                k += 1;
                t_opt = Some(t + 4);
            }
            out.push((dll, funcs));
            off += 20;
        }
        out
    }

    pub fn exports(&self) -> HashMap<String, u32> {
        let mut names = HashMap::new();
        if self.dirs.is_empty() || self.dirs[0].0 == 0 {
            return names;
        }
        let Some(off) = self.rva_to_off(self.dirs[0].0) else {
            return names;
        };
        if off + 40 > self.data.len() {
            return names;
        }
        let nfuncs = u32_le(&self.data, off + 20) as usize;
        let nnames = u32_le(&self.data, off + 24) as usize;
        let addr_funcs = u32_le(&self.data, off + 28);
        let addr_names = u32_le(&self.data, off + 32);
        let addr_ords = u32_le(&self.data, off + 36);
        let (Some(foff), Some(noff), Some(ooff)) = (
            self.rva_to_off(addr_funcs),
            self.rva_to_off(addr_names),
            self.rva_to_off(addr_ords),
        ) else {
            return names;
        };
        let mut funcs = Vec::with_capacity(nfuncs);
        for i in 0..nfuncs {
            if foff + i * 4 + 4 <= self.data.len() {
                funcs.push(u32_le(&self.data, foff + i * 4));
            }
        }
        for i in 0..nnames {
            if noff + i * 4 + 4 > self.data.len() || ooff + i * 2 + 2 > self.data.len() {
                break;
            }
            let nrva = u32_le(&self.data, noff + i * 4);
            let ordn = u16_le(&self.data, ooff + i * 2) as usize;
            if let Some(&f) = funcs.get(ordn) {
                names.insert(self.cstr(nrva), f);
            }
        }
        names
    }
}
