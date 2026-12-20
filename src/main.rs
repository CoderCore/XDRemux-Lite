//! oppoxdr2hdr — OPPO ProXDR → 苹果标准 HDR HEIC / Google Ultra HDR JPEG 双向中的正向引擎
//!
//! 引擎为 vendored XDRemux v1.5.0 crates (crates/), 本 CLI 只暴露两个正向转换。
//! SDR 输入: 与原始项目一致 —— 直接报错, 不做任何转换。
//!
//! 用法:
//!   oppoxdr2hdr convert <input.heic> [-o <out.heic|out.jpg>]
//!   oppoxdr2hdr probe <file>
//!
//! ABA 逆向研究代码见 aba_research/ (独立 crate, 不参与本 CLI)。

use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn run_convert(input: &Path, output: &Path) -> Result<PathBuf, String> {
    use xdremux_engine::{ConversionRequest, OutputContainer};
    use xdremux_runtime::PortableRuntime;
    // 输出容器按扩展名推断 (与原 CLI container_for_output 一致)
    let container = match output.extension().and_then(|v| v.to_str()) {
        Some(e) if e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg") => {
            OutputContainer::Jpeg
        }
        _ => OutputContainer::Heif,
    };
    let source = std::fs::read(input)
        .map_err(|e| format!("读取 {}: {e}", input.display()))?;
    let runtime = PortableRuntime::new();
    let request = ConversionRequest {
        container,
        ..ConversionRequest::default()
    };
    runtime
        .convert_proxdr_file(&source, output, request, |_| {})
        .map(|receipt| receipt.output)
        .map_err(|e| e.to_string())
}

fn run_probe(input: &Path) -> Result<String, String> {
    use xdremux_runtime::analyze_proxdr;
    let source = std::fs::read(input)
        .map_err(|e| format!("读取 {}: {e}", input.display()))?;
    match analyze_proxdr(&source) {
        Ok(_) => Ok("pro-xdr".to_string()),
        Err(_) => Ok("sdr/iso (非 ProXDR)".to_string()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(|s| s.as_str()) {
        Some("convert") => {
            let input = args.get(1).map(|s| Path::new(s.as_str()));
            let output = args
                .iter()
                .position(|a| a == "-o")
                .and_then(|i| args.get(i + 1))
                .map(PathBuf::from);
            match input {
                Some(input) => {
                    let output = output.unwrap_or_else(|| {
                        let mut p = input.to_path_buf();
                        p.set_extension("heic");
                        p
                    });
                    match run_convert(input, &output) {
                        Ok(p) => Ok(format!("converted: {} -> {}", input.display(), p.display())),
                        Err(e) => Err(e),
                    }
                }
                None => Err("用法: oppoxdr2hdr convert <input.heic> [-o <out.heic|out.jpg>]".into()),
            }
        }
        Some("probe") => args
            .get(1)
            .map(|p| run_probe(Path::new(p)))
            .unwrap_or_else(|| Err("用法: oppoxdr2hdr probe <file>".into())),
        _ => Err(
            "oppoxdr2hdr {convert|probe}\n\
             convert <input.heic> [-o <out.heic|out.jpg>]   ProXDR→苹果HEIC / Google Ultra HDR JPG\n\
             probe <file>                                     ProXDR 探测 (SDR → 直接报错转换)"
                .into(),
        ),
    };
    match result {
        Ok(msg) => {
            println!("{msg}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
