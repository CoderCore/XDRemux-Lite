//! 0xC0DE Exif 植入手术 (plant8.py 的 Rust 移植, 配方经字节级验证)
use crate::probe::{self, EXIF_ITEM};

pub const TAG: u16 = 0xC0DE;

pub struct PlantResult {
    pub delta: usize,
    pub moved: usize,
}

/// 在 exif item (0x2741) 末端插入 [pad][base64 payload+NUL], 平移后续 iloc 条目与 mdat 尺寸
pub fn plant(d: &mut Vec<u8>, b64: &str) -> Result<PlantResult, String> {
    // 约定: ASCII base64 + NUL 终止 (与 Python 黄金产物字节一致, 读取端 trim)
    let payload = format!("{b64}\0");

    // --- iloc 与 exif 条目 ---
    let (_, _, ents) = probe::iloc_entries(d);
    let ex = ents
        .iter()
        .find(|(_, id, _, _)| *id == EXIF_ITEM)
        .ok_or("无 exif iloc 条目")?;
    let ex_pos = ex.0;
    let (off0, ln0) = (ex.2 as usize, ex.3 as usize);
    let tiff = off0 + 10;
    if d.get(tiff..tiff + 4) != Some(b"II*\0".as_slice()) {
        return Err("exif off+10 不是 TIFF 头".into());
    }
    let ins = off0 + ln0; // exif item 末端

    // --- IFD0 检查 + 追加条目 ---
    let offi = u32::from_le_bytes(d[tiff + 4..tiff + 8].try_into().unwrap()) as usize;
    let ifd = tiff + offi;
    let n = u16::from_le_bytes(d[ifd..ifd + 2].try_into().unwrap()) as usize;
    if !(12..=13).contains(&n) {
        return Err(format!("IFD0 n={n} 异常"));
    }
    let last = u16::from_le_bytes(d[ifd + 2 + 12 * (n - 1)..ifd + 4 + 12 * (n - 1)].try_into().unwrap());
    if last == TAG {
        return Err("already planted".into());
    }
    if last >= TAG {
        return Err("tag 顺序破坏".into());
    }

    // --- 插入量 ---
    let tiff_len = ln0 - 10;
    let pad = (4 - (tiff_len % 4)) % 4;
    let delta = pad + payload.len();
    let new_rel = (tiff_len + pad) as u32;

    // IFD0: n+1, 新条目 (LE)
    d[ifd..ifd + 2].copy_from_slice(&((n + 1) as u16).to_le_bytes());
    let ee = ifd + 2 + 12 * n;
    d[ee..ee + 2].copy_from_slice(&TAG.to_le_bytes());
    d[ee + 2..ee + 4].copy_from_slice(&2u16.to_le_bytes()); // ASCII
    d[ee + 4..ee + 8].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    d[ee + 8..ee + 12].copy_from_slice(&new_rel.to_le_bytes());

    // --- 插入 + 平移 ---
    let mut extra = vec![0u8; pad];
    extra.extend_from_slice(payload.as_bytes());
    d.splice(ins..ins, extra);

    // exif len += delta
    let ln_f = ex_pos + 12;
    let v = u32::from_be_bytes(d[ln_f..ln_f + 4].try_into().unwrap()) as usize + delta;
    d[ln_f..ln_f + 4].copy_from_slice(&(v as u32).to_be_bytes());

    let mut moved = 0usize;
    for (p, id, off, len) in &ents {
        if *id == EXIF_ITEM {
            continue;
        }
        let off = *off as usize;
        if off >= ins {
            let v = (off + delta) as u32;
            d[*p + 8..*p + 12].copy_from_slice(&v.to_be_bytes());
            moved += 1;
        }
        let _ = len;
    }

    // mdat size += delta
    let mt = d[..60000].windows(4).position(|w| w == b"mdat").ok_or("no mdat")?;
    let ms = mt - 4;
    let v = u32::from_be_bytes(d[ms..ms + 4].try_into().unwrap()) as usize + delta;
    d[ms..ms + 4].copy_from_slice(&(v as u32).to_be_bytes());

    Ok(PlantResult { delta, moved })
}
