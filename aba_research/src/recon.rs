//! 逆向重建: graft (苹果头+原件尾) 与 selfcontained (苹果文件自包含)
use crate::probe::{self, ProXdrRegions};

/// 苹果文件的 mdat box 终点 (= ISO 头结束)
pub fn apple_head_end(d: &[u8]) -> usize {
    let mt = d[..60000].windows(4).position(|w| w == b"mdat").expect("no mdat");
    let ms = mt - 4;
    let (ln, _) = probe::box_size(d, ms).expect("mdat size");
    ms + ln
}

pub fn qti_slice(d: &[u8]) -> (usize, usize) {
    let boxes = probe::top_boxes(d, 60000);
    let (_, s, e) = boxes.into_iter().find(|(t, _, _)| t == "QTI ").expect("no QTI");
    (s, e)
}

/// graft: apple_tagged[:head_end] + orig[qti_start..]
pub fn graft(apple: &[u8], orig: &ProXdrRegions, orig_bytes: &[u8]) -> Vec<u8> {
    let head = apple_head_end(apple);
    let mut out = apple[..head].to_vec();
    out.extend_from_slice(&orig_bytes[orig.qti_start..]);
    out
}

/// manifest JSON 模板 (本设备 catalog 坐标固定; 长度随尾部总长变化)
pub fn build_manifest(rec_len: usize) -> Vec<u8> {
    let s = format!(
        "[{{\"length\":{rec_len},\"name\":\"local.hdr.linear.mask\",\"offset\":449256,\"version\":1}},{{\"length\":144,\"name\":\"local.hdr.meta.data\",\"offset\":144,\"version\":1}},{{\"length\":4,\"name\":\"private.emptyspace\",\"offset\":449307,\"version\":1}},{{\"length\":47,\"name\":\"watermark.device\",\"offset\":449303,\"version\":1}}]"
    );
    s.into_bytes()
}

/// 从 ISO 文件的 grid 项提取 gain map 码流 (12 tiles 拼接)
pub fn extract_gain_map(d: &[u8], expect_len: usize) -> Result<Vec<u8>, String> {
    // iinf: 找 item_type == 'grid' 的 item id
    let (ms, me) = probe::meta_range_pub(d);
    let iinf = d[ms..me]
        .iter()
        .position(|&b| b == b'i')
        .and_then(|r| {
            let abs = ms + r;
            (&d[abs..abs + 4] == b"iinf").then_some(abs)
        })
        .ok_or("no iinf")?;
    let iinf_end = iinf + u32::from_be_bytes(d[iinf..iinf + 4].try_into().unwrap()) as usize;
    // iinf: 头 12B (box 8 + version/flags 4)? 结构: [size4][iinf4][ver1][flags3][creation(2)][modification(2)][entry_count(2)]
    let hdr = 12usize;
    let mut grid_id: Option<u16> = None;
    let mut p = iinf + hdr;
    while p + 12 <= iinf_end {
        let iid = u16::from_be_bytes(d[p..p + 2].try_into().unwrap());
        let itype = u32::from_be_bytes(d[p + 4..p + 8].try_into().unwrap());
        if itype == u32::from_be_bytes(*b"grid") {
            grid_id = Some(iid);
            break;
        }
        p += 12;
    }
    let grid_id = grid_id.ok_or("no grid item")?;
    let (_, _, ents) = probe::iloc_entries(d);
    let (_, _, goff, glen) = ents
        .iter()
        .find(|(_, id, _, _)| *id == grid_id)
        .ok_or("grid iloc 缺失")?;
    let goff = *goff as usize;
    let glen = *glen as usize;
    // grid 负载: [ver1][flags3][rows2][cols2][tiles4][entries4] + tiles*[off4 len4]
    if glen < 16 {
        return Err("grid 过短".into());
    }
    let tiles = u32::from_be_bytes(d[goff + 8..goff + 12].try_into().unwrap()) as usize;
    let base_cand = [
        d[..60000]
            .windows(4)
            .position(|w| w == b"mdat")
            .map(|p| p - 4 + 8)
            .unwrap_or(0), // mdat 数据起点
    ];
    let mut gm = vec![];
    'outer: for &base in base_cand.iter() {
        gm.clear();
        let mut ok = true;
        for k in 0..tiles {
            let e = goff + 16 + 8 * k;
            if e + 8 > goff + glen {
                ok = false;
                break;
            }
            let doff = u32::from_be_bytes(d[e..e + 4].try_into().unwrap()) as usize;
            let dlen = u32::from_be_bytes(d[e + 4..e + 8].try_into().unwrap()) as usize;
            match d.get(base + doff..base + doff + dlen) {
                Some(seg) => gm.extend_from_slice(seg),
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && gm.len() == expect_len {
            break 'outer;
        }
    }
    if gm.len() != expect_len {
        return Err(format!("gain map 提取 {}/{} B 不匹配", gm.len(), expect_len));
    }
    Ok(gm)
}

/// selfcontained: 仅从带标签的苹果文件重建 ProXDR
/// selfcontained: 研究项, v1 未实现。
/// 阻塞点: 原件尾部区 gain map 段 (448,968B) 的编码不透明 (含序列填充/未知 NAL 包装),
/// 与苹果文件 12-tile 形态互不字节匹配; 需移植 XDRemux extractor 的 gain map 段解析
/// (discover_image_positions 路径) 才能从苹果文件重建该段。
pub fn selfcontained(_apple: &[u8]) -> Result<Vec<u8>, String> {
    Err("未实现 (v1): gain map 尾部段编码不透明, 见 docs §6 开放问题".into())
}
