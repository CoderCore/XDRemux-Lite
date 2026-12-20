//! XDRemux v1.5.0 黑盒 sidecar 调用 (引擎层不重写, 版本冻结)
use std::path::Path;
use std::process::Command;

pub const XDREMUX: &str = "/Users/macbook/AI/XDRemux/target/release/xdremux";
pub const XDREMUX_DEV: &str = "/Users/macbook/AI/XDRemux/target/release/xdremux-dev";

fn run(bin: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(bin)
        .args(args)
        .output()
        .map_err(|e| format!("{bin} 启动失败: {e}"))?;
    let s = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if out.status.success() {
        Ok(s)
    } else {
        Err(s.trim().to_string())
    }
}

/// 路由判定: "pro-xdr" | "sdr" —— 纯结构探针 (QTI box + 4 条 jxrs manifest + meta.data)
pub fn classify(d: &[u8]) -> Result<&'static str, String> {
    match crate::probe::probe_proxdr(d) {
        Some(_) => Ok("pro-xdr".into()),
        None => Ok("sdr".into()),
    }
}

pub fn convert(src: &Path, out: &Path) -> Result<(), String> {
    run(
        XDREMUX,
        &["convert", &src.to_string_lossy(), "-o", &out.to_string_lossy()],
    )
    .map(|_| ())
}

pub fn validate(src: &Path) -> Result<String, String> {
    let s = run(XDREMUX_DEV, &["validate", &src.to_string_lossy()])?;
    Ok(s.lines().next().unwrap_or("").to_string())
}

pub fn sips_heic(src: &Path, out: &Path) -> Result<(), String> {
    run(
        "/usr/bin/sips",
        &["-s", "format", "heic", &src.to_string_lossy(), "--out", &out.to_string_lossy()],
    )
    .map(|_| ())
}
