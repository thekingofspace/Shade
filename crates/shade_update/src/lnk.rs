use std::path::Path;

const HEADER_SIZE: u32 = 0x4C;
const LINK_CLSID: [u8; 16] = [0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46];
const HAS_LINK_INFO: u32 = 0x02;
const HAS_NAME: u32 = 0x04;
const HAS_WORKING_DIR: u32 = 0x10;
const HAS_ICON_LOCATION: u32 = 0x40;
const IS_UNICODE: u32 = 0x80;
const FILE_ATTRIBUTE_ARCHIVE: u32 = 0x20;
const SW_SHOWNORMAL: u32 = 1;
const LINK_INFO_HEADER_SIZE: u32 = 0x24;
const VOLUME_ID_AND_LOCAL_BASE_PATH: u32 = 0x01;
const DRIVE_FIXED: u32 = 3;

pub struct ShellLink<'a> {
    pub target: &'a Path,
    pub working_dir: Option<&'a Path>,
    pub description: &'a str,
    pub icon: Option<&'a Path>,
}

fn put_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn windows_text(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\")
}

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn ansi(text: &str) -> Vec<u8> {
    text.chars().map(|character| if character.is_ascii() { character as u8 } else { b'?' }).collect()
}

fn string_data(out: &mut Vec<u8>, text: &str) {
    let units = utf16(text);
    put_u16(out, units.len().min(u16::MAX as usize) as u16);
    for unit in units.into_iter().take(u16::MAX as usize) {
        put_u16(out, unit);
    }
}

fn link_info(target: &str) -> Vec<u8> {
    let mut volume = Vec::new();
    put_u32(&mut volume, 0x11);
    put_u32(&mut volume, DRIVE_FIXED);
    put_u32(&mut volume, 0);
    put_u32(&mut volume, 0x10);
    volume.push(0);
    let mut base = ansi(target);
    base.push(0);
    let mut base_unicode = Vec::new();
    for unit in utf16(target) {
        put_u16(&mut base_unicode, unit);
    }
    put_u16(&mut base_unicode, 0);
    let volume_offset = LINK_INFO_HEADER_SIZE;
    let base_offset = volume_offset + volume.len() as u32;
    let suffix_offset = base_offset + base.len() as u32;
    let base_unicode_offset = suffix_offset + 1;
    let suffix_unicode_offset = base_unicode_offset + base_unicode.len() as u32;
    let size = suffix_unicode_offset + 2;
    let mut out = Vec::with_capacity(size as usize);
    put_u32(&mut out, size);
    put_u32(&mut out, LINK_INFO_HEADER_SIZE);
    put_u32(&mut out, VOLUME_ID_AND_LOCAL_BASE_PATH);
    put_u32(&mut out, volume_offset);
    put_u32(&mut out, base_offset);
    put_u32(&mut out, 0);
    put_u32(&mut out, suffix_offset);
    put_u32(&mut out, base_unicode_offset);
    put_u32(&mut out, suffix_unicode_offset);
    out.extend_from_slice(&volume);
    out.extend_from_slice(&base);
    out.push(0);
    out.extend_from_slice(&base_unicode);
    put_u16(&mut out, 0);
    out
}

pub fn build(link: &ShellLink) -> Vec<u8> {
    let target = windows_text(link.target);
    let mut flags = HAS_LINK_INFO | IS_UNICODE;
    if !link.description.is_empty() {
        flags |= HAS_NAME;
    }
    if link.working_dir.is_some() {
        flags |= HAS_WORKING_DIR;
    }
    if link.icon.is_some() {
        flags |= HAS_ICON_LOCATION;
    }
    let mut out = Vec::with_capacity(512);
    put_u32(&mut out, HEADER_SIZE);
    out.extend_from_slice(&LINK_CLSID);
    put_u32(&mut out, flags);
    put_u32(&mut out, FILE_ATTRIBUTE_ARCHIVE);
    out.extend_from_slice(&[0; 24]);
    put_u32(&mut out, 0);
    put_u32(&mut out, 0);
    put_u32(&mut out, SW_SHOWNORMAL);
    put_u16(&mut out, 0);
    out.extend_from_slice(&[0; 10]);
    out.extend_from_slice(&link_info(&target));
    if !link.description.is_empty() {
        string_data(&mut out, link.description);
    }
    if let Some(directory) = link.working_dir {
        string_data(&mut out, &windows_text(directory));
    }
    if let Some(icon) = link.icon {
        string_data(&mut out, &windows_text(icon));
    }
    put_u32(&mut out, 0);
    out
}

pub fn mentions(bytes: &[u8], path: &Path) -> bool {
    let needle: Vec<u8> = utf16(&windows_text(path)).into_iter().flat_map(u16::to_le_bytes).collect();
    !needle.is_empty() && bytes.windows(needle.len()).any(|window| window.eq_ignore_ascii_case(&needle))
}
