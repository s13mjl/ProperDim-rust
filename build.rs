//! 把 `assets/app.ico`、`VERSIONINFO` 与 `app.manifest` 编成 Win32 资源
//! （RT_ICON / RT_GROUP_ICON / RT_VERSION / RT_MANIFEST）交给链接器，
//! 使 exe 在资源管理器里带图标与完整的「属性 → 详细信息」，并内嵌清单。
//!
//! 本机没有 Windows SDK 的 `rc.exe`，所以直接手写 `.res`（RES 文件格式）：
//!   file header : DWORD DataSize=0, DWORD HeaderSize=32, 24 字节保留
//!   entry       : DWORD DataSize, DWORD HeaderSize, Type, Name,
//!                 DWORD DataVersion, WORD MemoryFlags, WORD LanguageId,
//!                 DWORD Version, DWORD Characteristics, <data>, 4 字节对齐
//! Type/Name 用 `0xFFFF + WORD 序号`; HeaderSize 不含前两个 DWORD。
//! 版本号唯一来源是 `Cargo.toml` 的 `version`（`CARGO_PKG_VERSION`）。

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::Path;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const RT_MANIFEST: u16 = 24;
const LANG_EN_US: u16 = 0x0409;
const MEMFLAGS: u16 = 0x1030; // MOVEABLE | PURE | DISCARDABLE

fn u16le(v: u16) -> [u8; 2] { v.to_le_bytes() }
fn u32le(v: u32) -> [u8; 4] { v.to_le_bytes() }

fn push_ordinal(buf: &mut Vec<u8>, id: u16) {
    buf.extend_from_slice(&u16le(0xFFFF));
    buf.extend_from_slice(&u16le(id));
}

/// 追加一条资源；`type_id`/`name_id` 都是序号。
fn push_entry(out: &mut Vec<u8>, type_id: u16, name_id: u16, data: &[u8]) {
    let mut hdr = Vec::new();
    push_ordinal(&mut hdr, type_id);
    push_ordinal(&mut hdr, name_id);
    hdr.extend_from_slice(&u32le(0));            // DataVersion
    hdr.extend_from_slice(&u16le(MEMFLAGS));     // MemoryFlags
    hdr.extend_from_slice(&u16le(LANG_EN_US));   // LanguageId
    hdr.extend_from_slice(&u32le(0));            // Version
    hdr.extend_from_slice(&u32le(0));            // Characteristics

    out.extend_from_slice(&u32le(data.len() as u32));
    out.extend_from_slice(&u32le(hdr.len() as u32));
    out.extend_from_slice(&hdr);
    out.extend_from_slice(data);
    while out.len() % 4 != 0 { out.push(0); }
}

// ---------------------------------------------------------------------------
// 图标
// ---------------------------------------------------------------------------
fn icon_resources(ico_path: &Path) -> Result<Vec<u8>, String> {
    let ico = fs::read(ico_path).map_err(|_| "assets/app.ico 不存在，跳过图标资源".to_string())?;
    if ico.len() < 6 || u16::from_le_bytes([ico[2], ico[3]]) != 1 {
        return Err("assets/app.ico 不是有效 ICO，跳过图标资源".into());
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;

    // 解析 ICONDIR，按 (宽,高) 去重（保留后出现的，通常是 PNG 压缩的 256×256）
    struct Img { w: u8, h: u8, colors: u8, planes: u16, bpp: u16, bytes: Vec<u8> }
    let mut imgs: Vec<Img> = Vec::new();
    for i in 0..count {
        let o = 6 + i * 16;
        if o + 16 > ico.len() { break; }
        let w = ico[o];
        let h = ico[o + 1];
        let colors = ico[o + 2];
        let planes = u16::from_le_bytes([ico[o + 4], ico[o + 5]]);
        let bpp = u16::from_le_bytes([ico[o + 6], ico[o + 7]]);
        let size = u32::from_le_bytes([ico[o + 8], ico[o + 9], ico[o + 10], ico[o + 11]]) as usize;
        let off = u32::from_le_bytes([ico[o + 12], ico[o + 13], ico[o + 14], ico[o + 15]]) as usize;
        if off + size > ico.len() { continue; }
        imgs.push(Img { w, h, colors, planes, bpp, bytes: ico[off..off + size].to_vec() });
    }
    if imgs.is_empty() { return Err("assets/app.ico 中没有可用图像".into()); }

    let mut seen: BTreeSet<(u8, u8)> = BTreeSet::new();
    let mut unique: Vec<Img> = Vec::new();
    for img in imgs.into_iter().rev() {
        if seen.insert((img.w, img.h)) { unique.push(img); }
    }
    unique.reverse();

    // RT_ICON：序号从 1 开始
    let mut body = Vec::new();
    for (i, img) in unique.iter().enumerate() {
        push_entry(&mut body, RT_ICON, (i + 1) as u16, &img.bytes);
    }

    // RT_GROUP_ICON：GRPICONDIR + 每项 GRPICONDIRENTRY（末位是图标序号而不是偏移）
    let mut grp = Vec::new();
    grp.extend_from_slice(&u16le(0));                 // reserved
    grp.extend_from_slice(&u16le(1));                 // type = icon
    grp.extend_from_slice(&u16le(unique.len() as u16));
    for (i, img) in unique.iter().enumerate() {
        grp.push(img.w);
        grp.push(img.h);
        grp.push(img.colors);
        grp.push(0);
        grp.extend_from_slice(&u16le(img.planes));
        grp.extend_from_slice(&u16le(img.bpp));
        grp.extend_from_slice(&u32le(img.bytes.len() as u32));
        grp.extend_from_slice(&u16le((i + 1) as u16));
    }
    push_entry(&mut body, RT_GROUP_ICON, 1, &grp);
    Ok(body)
}

// ---------------------------------------------------------------------------
// VERSIONINFO（RT_VERSION）
// ---------------------------------------------------------------------------
fn align4(buf: &mut Vec<u8>) { while buf.len() % 4 != 0 { buf.push(0); } }

fn utf16z(s: &str) -> Vec<u8> {
    let mut v = Vec::new();
    for u in s.encode_utf16().chain(std::iter::once(0)) { v.extend_from_slice(&u16le(u)); }
    v
}

/// 组装一个版本资源块：wLength/wValueLength/wType + szKey + padding + Value + Children。
/// `value_len` 按 MS 文档语义填写（字节块是字节数，字符串是 WCHAR 数）。
fn ver_block(key: &str, value: &[u8], value_len: u16, typ: u16, children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&u16le(0));        // wLength 占位
    out.extend_from_slice(&u16le(value_len));
    out.extend_from_slice(&u16le(typ));
    for c in key.encode_utf16().chain(std::iter::once(0)) { out.extend_from_slice(&u16le(c)); }
    align4(&mut out);
    out.extend_from_slice(value);
    align4(&mut out);
    for ch in children {
        out.extend_from_slice(ch);
        align4(&mut out);
    }
    let len = out.len() as u16;
    out[0..2].copy_from_slice(&u16le(len));
    out
}

fn ver_string(key: &str, val: &str) -> Vec<u8> {
    let value = utf16z(val);
    let chars = (value.len() / 2) as u16;
    ver_block(key, &value, chars, 1, &[])
}

fn parse_version(pkg: &str) -> (u16, u16, u16, u16) {
    let mut p: Vec<u16> = pkg.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
    p.truncate(4);
    while p.len() < 4 { p.push(0); }
    (p[0], p[1], p[2], p[3])
}

fn build_version_info(pkg_version: &str) -> Vec<u8> {
    let (maj, min, pat, bld) = parse_version(pkg_version);
    let v4 = format!("{}.{}.{}.{}", maj, min, pat, bld);

    // VS_FIXEDFILEINFO（52 字节）
    let mut ffi = Vec::new();
    ffi.extend_from_slice(&u32le(0xFEEF04BD));                       // dwSignature
    ffi.extend_from_slice(&u32le(0x0001_0000));                      // dwStrucVersion
    let ms = ((maj as u32) << 16) | min as u32;
    let ls = ((pat as u32) << 16) | bld as u32;
    ffi.extend_from_slice(&u32le(ms));                               // dwFileVersionMS
    ffi.extend_from_slice(&u32le(ls));                               // dwFileVersionLS
    ffi.extend_from_slice(&u32le(ms));                               // dwProductVersionMS
    ffi.extend_from_slice(&u32le(ls));                               // dwProductVersionLS
    ffi.extend_from_slice(&u32le(0x3F));                             // dwFileFlagsMask
    ffi.extend_from_slice(&u32le(0));                                // dwFileFlags
    ffi.extend_from_slice(&u32le(0x0004_0004));                      // dwFileOS: VOS_NT_WINDOWS32
    ffi.extend_from_slice(&u32le(1));                                // dwFileType: VFT_APP
    ffi.extend_from_slice(&u32le(0));                                // dwFileSubtype
    ffi.extend_from_slice(&u32le(0));                                // dwFileDateMS
    ffi.extend_from_slice(&u32le(0));                                // dwFileDateLS
    debug_assert_eq!(ffi.len(), 52);

    let strings = vec![
        ver_string("CompanyName", "ProperDim contributors"),
        ver_string("FileDescription", "ProperDim — screen dimmer"),
        ver_string("FileVersion", &v4),
        ver_string("InternalName", "ProperDim"),
        ver_string("LegalCopyright", "GPL-3.0-or-later"),
        ver_string("OriginalFilename", "ProperDim.exe"),
        ver_string("ProductName", "ProperDim"),
        ver_string("ProductVersion", &v4),
    ];
    // 语言 0x0409 + 代码页 0x04B0（Unicode）→ 表键 "040904b0"；与 Translation 一致
    let table = ver_block("040904b0", &[], 0, 1, &strings);
    let string_info = ver_block("StringFileInfo", &[], 0, 1, &[table]);
    let translation = [0x09u8, 0x04, 0xB0, 0x04]; // DWORD 0x04B00409
    let var = ver_block("Translation", &translation, 4, 0, &[]);
    let var_info = ver_block("VarFileInfo", &[], 0, 1, &[var]);
    ver_block("VS_VERSION_INFO", &ffi, 52, 0, &[string_info, var_info])
}

// ---------------------------------------------------------------------------
// 清单（RT_MANIFEST）：版本号从 CARGO_PKG_VERSION 注入，避免两处漂移
// ---------------------------------------------------------------------------
fn to_four_part(v: &str) -> String {
    let (maj, min, pat, bld) = parse_version(v);
    format!("{}.{}.{}.{}", maj, min, pat, bld)
}

fn patch_manifest_version(text: &str, pkg_version: &str) -> String {
    let ver4 = to_four_part(pkg_version);
    if let Some(tag_start) = text.find("<assemblyIdentity") {
        if let Some(tag_end_rel) = text[tag_start..].find('>') {
            let tag_end = tag_start + tag_end_rel;
            if let Some(vpos) = text[tag_start..tag_end].find("version=\"") {
                let vs = tag_start + vpos + "version=\"".len();
                if let Some(ve_rel) = text[vs..tag_end].find('"') {
                    let ve = vs + ve_rel;
                    return format!("{}{}{}", &text[..vs], ver4, &text[ve..]);
                }
            }
        }
    }
    text.to_string()
}

fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap();
    let pkg_version = env::var("CARGO_PKG_VERSION").unwrap();
    let mut body: Vec<u8> = Vec::new();

    // 1. 图标
    let ico_path = Path::new(&manifest_dir).join("assets").join("app.ico");
    match icon_resources(&ico_path) {
        Ok(b) => body.extend_from_slice(&b),
        Err(msg) => println!("cargo:warning={}", msg),
    }

    // 2. VERSIONINFO
    let vi = build_version_info(&pkg_version);
    push_entry(&mut body, RT_VERSION, 1, &vi);

    // 3. 清单
    let manifest_path = Path::new(&manifest_dir).join("app.manifest");
    match fs::read_to_string(&manifest_path) {
        Ok(text) => {
            let patched = patch_manifest_version(&text, &pkg_version);
            push_entry(&mut body, RT_MANIFEST, 1, patched.as_bytes());
        }
        Err(_) => println!("cargo:warning=app.manifest 不存在，跳过清单资源"),
    }

    // 4. 组装 .res
    let mut res = Vec::new();
    res.extend_from_slice(&u32le(0));   // DataSize
    res.extend_from_slice(&u32le(32));  // HeaderSize
    res.extend_from_slice(&[0u8; 24]);
    res.extend_from_slice(&body);

    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("app.res");
    if fs::write(&out, &res).is_ok() {
        println!("cargo:rustc-link-arg={}", out.display());
    }
}