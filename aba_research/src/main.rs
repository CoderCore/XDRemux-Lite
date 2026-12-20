//! oppoxdr2hdr — OPPO ProXDR ⇄ 苹果标准 HDR 双向转换管线
//! 引擎层 (convert/validate) 调用冻结的 XDRemux v1.5.0 二进制; 管线层为原生 Rust。
mod engine;
mod plant;
mod probe;
mod recon;

use std::path::{Path, PathBuf};

const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64encode(src: &[u8]) -> String {
    let mut s = String::with_capacity((src.len() + 2) / 3 * 4);
    for c in src.chunks(3) {
        let b = [c[0], c.get(1).copied().unwrap_or(0), c.get(2).copied().unwrap_or(0)];
        s.push(B64[(b[0] >> 2) as usize] as char);
        s.push(B64[((b[0] & 3) << 4 | b[1] >> 4) as usize] as char);
        if c.len() > 1 {
            s.push(B64[((b[1] & 15) << 2 | b[2] >> 6) as usize] as char);
        }
        if c.len() > 2 {
            s.push(B64[(b[2] & 63) as usize] as char);
        }
    }
    s
}
fn b64decode(s: &str) -> Option<Vec<u8>> {
    let mut t = [0u8; 256];
    for (i, &c) in B64.iter().enumerate() {
        t[c as usize] = i as u8;
    }
    let bytes: Vec<u8> = s.bytes().filter(|b| *b != b'=').map(|b| t[b as usize]).collect();
    let mut out = vec![];
    let mut buf: u32 = 0;
    let mut n = 0;
    for &b in &bytes {
        buf = (buf << 6) | b as u32;
        n += 6;
        if n >= 8 {
            out.push(((buf >> (n - 8)) & 0xff) as u8);
            n -= 8;
        }
    }
    Some(out)
}
/// 从 ProXDR 文件提取不可再生 339B (hdr144 + mask51 + meta.data144)
fn tail339(d: &[u8], r: &probe::ProXdrRegions) -> Vec<u8> {
    let t = r.tail_start;
    let mut v = r.hdr.to_vec();
    v.extend_from_slice(&d[t + r.gm_off + r.gm_len..t + r.gm_off + r.gm_len + 51]);
    v.extend_from_slice(&d[t + r.json_off - 144..t + r.json_off]);
    debug_assert_eq!(v.len(), 339);
    v
}

fn die(msg: &str) -> ! {
    eprintln!("error: {msg}");
    std::process::exit(1);
}

fn write_out(p: &Path, d: &[u8]) {
    std::fs::write(p, d).unwrap_or_else(|e| die(&format!("写 {}: {e}", p.display())));
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() < 1 {
        die(usage());
    }
    match a[0].as_str() {
        "probe" => {
            let d = probe::read_file(Path::new(&a[1]));
            match probe::probe_proxdr(&d) {
                Some(r) => println!(
                    "pro-xdr: qti@{} tail@{} total={} gm={} json@{}",
                    r.qti_start, r.tail_start, r.tail_total, r.gm_len, r.json_off
                ),
                None => println!("sdr/iso (非 ProXDR)"),
            }
        }
        // 提取 339B 载荷为 base64 (调试用)
        "payload" => {
            let d = probe::read_file(Path::new(&a[1]));
            let r = probe::probe_proxdr(&d).expect("非 ProXDR");
            print!("{}", b64encode(&tail339(&d, &r)));
        }
        // proxdr.heic -> out_apple.heic: 正向转换 + 植入标签
        "forward" => {
            let (proxdr_src, out) = (Path::new(&a[1]), Path::new(&a[2]));
            let pd = probe::read_file(proxdr_src);
            let r = probe::probe_proxdr(&pd).expect("源不是 ProXDR");
            engine::convert(proxdr_src, out).unwrap_or_else(|e| die(&e));
            let mut d = probe::read_file(out);
            let b64 = b64encode(&tail339(&pd, &r));
            let res = plant::plant(&mut d, &b64).unwrap_or_else(|e| die(&e));
            write_out(out, &d);
            let v = engine::validate(out).unwrap_or_else(|e| die(&e));
            println!(
                "OK {} delta={} moved={} | {}",
                out.display(), res.delta, res.moved, v
            );
        }
        // apple_tagged.heic -> 重建 ProXDR (graft: 原件尾部)
        "graft" => {
            let apple = probe::read_file(Path::new(&a[1]));
            let orig = probe::read_file(Path::new(&a[2]));
            let r = probe::probe_proxdr(&orig).expect("原件不是 ProXDR");
            if probe::read_pxdr_tail(&apple).is_none() {
                die("苹果文件无 0xC0DE 标签");
            }
            let out = recon::graft(&apple, &r, &orig);
            probe::probe_proxdr(&out).expect("graft 自检失败");
            write_out(Path::new(&a[3]), &out);
            println!("OK {} ({} B)", a[3], out.len());
        }
        // apple_tagged.heic -> 自包含重建 (不读原件)
        "selfcontained" => {
            let apple = probe::read_file(Path::new(&a[1]));
            let out = recon::selfcontained(&apple).unwrap_or_else(|e| die(&e));
            write_out(Path::new(&a[2]), &out);
            println!("OK {} ({} B)", a[2], out.len());
        }
        // 批量: 目录内 *.heic → out 目录 (ProXDR 走 forward, SDR 走 sips)
        "batch" => {
            let (src, dst) = (PathBuf::from(&a[1]), PathBuf::from(&a[2]));
            std::fs::create_dir_all(&dst).unwrap();
            let mut files: Vec<String> = std::fs::read_dir(&src)
                .unwrap()
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.to_lowercase().ends_with(".heic"))
                .collect();
            files.sort();
            let (mut xdr, mut sdr, mut fail) = (0, 0, 0);
            for f in &files {
                let sp = src.join(f);
                let op = dst.join(f);
                if op.exists() {
                    println!("SKIP {f}");
                    continue;
                }
                let d = probe::read_file(&sp);
                match engine::classify(&d) {
                    Ok("pro-xdr") => {
                        let r = match probe::probe_proxdr(&d) {
                            Some(r) => r,
                            None => {
                                fail += 1;
                                println!("FAIL {f} (probe)");
                                continue;
                            }
                        };
                        match engine::convert(&sp, &op) {
                            Ok(()) => {
                                let mut ad = probe::read_file(&op);
                                match plant::plant(&mut ad, &b64encode(&tail339(&d, &r))) {
                                    Ok(res) => {
                                        write_out(&op, &ad);
                                        xdr += 1;
                                        println!("XDR_OK {f} (delta={})", res.delta);
                                    }
                                    Err(e) => {
                                        fail += 1;
                                        println!("FAIL {f} plant: {e}");
                                    }
                                }
                            }
                            Err(e) => {
                                fail += 1;
                                println!("FAIL {f} convert: {e}");
                            }
                        }
                    }
                    Ok("sdr") => match engine::sips_heic(&sp, &op) {
                        Ok(()) => {
                            sdr += 1;
                            println!("SDR_OK {f}");
                        }
                        Err(e) => {
                            fail += 1;
                            println!("FAIL {f} sips: {e}");
                        }
                    },
                    Err(e) => {
                        fail += 1;
                        println!("FAIL {f} classify: {e}");
                    }
                    Ok(_) => {
                        fail += 1;
                        println!("FAIL {f} classify: 未知类别");
                    }
                }
            }
            println!("SUMMARY xdr={xdr} sdr={sdr} fail={fail}");
        }
        _ => die(usage()),
    }
}

fn usage() -> &'static str {
    "oppoxdr2hdr {probe|payload|forward|graft|selfcontained|batch} ...\n\
     forward       <proxdr.heic> <out_apple.heic>   正向转换 + 植入 0xC0DE\n\
     graft         <apple_tagged.heic> <proxdr_orig.heic> <out.heic>\n\
     selfcontained <apple_tagged.heic> <out.heic>\n\
     batch         <src_dir> <dst_dir>"
}
