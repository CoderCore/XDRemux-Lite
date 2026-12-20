//! ProXDR / ISO 文件探测: box 扫描、尾部区解剖、manifest 校验
use std::path::Path;

pub const EXIF_ITEM: u16 = 0x2741;

#[derive(Debug, Clone)]
pub struct ProXdrRegions {
    pub qti_start: usize,      // 'QTI ' box 起点 (含 4B size)
    pub tail_start: usize,     // 尾部区起点 = QTI box 结束
    pub tail_total: usize,     // u32 BE @ 尾部区头
    pub hdr: [u8; 144],        // 尾部区头 144B
    pub gm_off: usize,         // gain map 段 (尾部区相对)
    pub gm_len: usize,
    pub json_off: usize,       // manifest JSON 起点 (尾部区相对)
    pub json: Vec<u8>,         // manifest JSON (含尾部 jxrs trailer 之前的纯 JSON)
}

/// box 尺寸 (处理 ln==1 的 64 位扩展), 返回 (ln, header_extra)
pub fn box_size(d: &[u8], k: usize) -> Option<(usize, usize)> {
    let ln32 = u32::from_be_bytes(d[k..k + 4].try_into().ok()?) as usize;
    if ln32 == 1 {
        let ln64 = u64::from_be_bytes(d[k + 8..k + 16].try_into().ok()?) as usize;
        Some((ln64, 16))
    } else {
        Some((ln32, 8))
    }
}

pub fn top_boxes(d: &[u8], limit: usize) -> Vec<(String, usize, usize)> {
    let mut out = vec![];
    let mut k = 0usize;
    let end = limit.min(d.len());
    while k + 8 <= end {
        let (ln, hdr) = match box_size(d, k) {
            Some(x) => x,
            None => break,
        };
        let typ = String::from_utf8_lossy(&d[k + 4..k + 8]).into_owned();
        if ln < hdr || k + ln > end + 16 {
            break;
        }
        out.push((typ, k, k + ln));
        k += ln;
    }
    out
}

fn meta_range(d: &[u8]) -> Option<(usize, usize)> {
    let p = d[..1024.min(d.len())].windows(4).position(|w| w == b"meta")?;
    if !(p >= 4 && p + 4 < 1024) {
        return None;
    }
    let s = p - 4;
    let (ln, hdr) = box_size(d, s)?;
    if ln < hdr || s + ln > d.len() {
        return None;
    }
    Some((s, s + ln))
}

pub fn meta_range_pub(d: &[u8]) -> (usize, usize) {
    meta_range(d).expect("no meta box")
}

/// iloc 条目: 16B 步长 [id2][ref2][cnt2][x2][off4 BE][len4 BE], off/len = 绝对文件偏移
pub fn iloc_entries(d: &[u8]) -> (usize, usize, Vec<(usize, u16, u32, u32)>) {
    let (ms, me) = meta_range(d).expect("no meta box");
    let il = d[ms..me]
        .windows(4)
        .position(|w| w == b"iloc")
        .expect("no iloc");
    let ils = ms + il - 4;
    let (ln, _) = box_size(d, ils).expect("iloc size");
    let ile = ils + ln;
    let mut ents = vec![];
    let mut p = ils + 16;
    while p + 16 <= ile {
        let id = u16::from_be_bytes(d[p..p + 2].try_into().unwrap());
        let off = u32::from_be_bytes(d[p + 8..p + 12].try_into().unwrap()) as usize;
        let len = u32::from_be_bytes(d[p + 12..p + 16].try_into().unwrap()) as usize;
        ents.push((p, id, off as u32, len as u32));
        p += 16;
    }
    (ils, ile, ents)
}

/// ProXDR 探测 + 尾部解剖。要求: 有 QTI box、jxrs manifest 且含 local.hdr.meta.data
pub fn probe_proxdr(d: &[u8]) -> Option<ProXdrRegions> {
    // QTI box 必须是顶级 box (ProXDR 尾部, 位置可能很深)
    let boxes = top_boxes(d, d.len());
    let qti = boxes.iter().find(|(t, _, _)| t == "QTI ");
    let qti = qti?;
    let qti_start = qti.1;
    let qti_end = qti.2;
    // jxrs footer
    let j = d.windows(5).position(|w| w == b"\0jxrs");
    let j = j?;
    if j < qti_end {
        return None;
    }
    let u24 = (d[j + 5] as usize) | ((d[j + 6] as usize) << 8) | ((d[j + 7] as usize) << 16);
    let json = d.get(j - u24..j)?;
    let ok = std::str::from_utf8(json)
        .map(|t| t.contains("local.hdr.meta.data") && t.contains("local.hdr.linear.mask"))
        .unwrap_or(false);
    if !ok {
        return None;
    }
    let json_len = json.len();
    let tail_start = qti_end;
    let tail_total = u32::from_be_bytes(d[tail_start..tail_start + 4].try_into().unwrap()) as usize;
    if tail_start + tail_total != d.len() {
        return None;
    }
    let json_off = tail_total - json.len();
    let gm_len = tail_total - 144 - 51 - 144 - json.len();
    Some(ProXdrRegions {
        qti_start,
        tail_start,
        tail_total,
        hdr: d[tail_start..tail_start + 144].try_into().unwrap(),
        gm_off: 144,
        gm_len,
        json_off,
        json: json.to_vec(),
    })
}

pub fn is_json_iso(d: &[u8]) -> bool {
    // 苹果标准: 无 QTI 顶级 box + 尾部小 manifest (2 条) 或无 jxrs
    let boxes = top_boxes(d, 60000);
    if boxes.iter().any(|(t, _, _)| t == "QTI ") {
        return false;
    }
    let j = d.windows(5).position(|w| w == b"\0jxrs");
    match j {
        Some(j) => {
            let json = &d[j - 293..j].to_vec();
            std::str::from_utf8(&json).map(|s| !s.contains("local.hdr.meta.data")).unwrap_or(false)
        }
        None => true,
    }
}

/// 从 ISO/ProXDR 文件读 0xC0DE 载荷 (base64 文本)
pub fn read_pxdr_tail(d: &[u8]) -> Option<String> {
    let (_, _, ents) = iloc_entries(d);
    let (_, _, off, len) = ents.iter().find(|(_, id, _, _)| *id == EXIF_ITEM)?;
    let off = *off as usize;
    let tiff = off + 10;
    if d.get(tiff..tiff + 4) != Some(b"II*\0") {
        return None;
    }
    let _len = *len as usize;
    let offi = u32::from_le_bytes(d[tiff + 4..tiff + 8].try_into().unwrap()) as usize;
    let ifd = tiff + offi;
    let n = u16::from_le_bytes(d[ifd..ifd + 2].try_into().unwrap()) as usize;
    for k in 0..n {
        let e = ifd + 2 + 12 * k;
        let tag = u16::from_le_bytes(d[e..e + 2].try_into().unwrap());
        if tag != 0xC0DE {
            continue;
        }
        let cnt = u32::from_le_bytes(d[e + 4..e + 8].try_into().unwrap()) as usize;
        let val = u32::from_le_bytes(d[e + 8..e + 12].try_into().unwrap()) as usize;
        let s = std::str::from_utf8(&d[tiff + val..tiff + val + cnt.saturating_sub(1)]).ok()?;
        return Some(s.trim_end_matches('\0').to_string());
    }
    None
}

pub fn read_file(p: &Path) -> Vec<u8> {
    std::fs::read(p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}
