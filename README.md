# OPPOXDR2HDR

OPPO ProXDR 正向转换引擎：把 XDRemux (v1.5.0, GPL-3.0) 中**实际用到的转换引擎 crates
vendor 进本项目**（path 依赖，非 shell 调外部二进制），只暴露两个功能：

| 方向 | 命令 | 产物 | 验收 |
| --- | --- | --- | --- |
| ProXDR → 苹果标准 HDR HEIC | `oppoxdr2hdr convert in.heic -o out.heic` | `valid: iso-hdr-heif` | 与冻结 `xdremux` 二进制**逐字节一致** |
| ProXDR → Google Ultra HDR JPG | `oppoxdr2hdr convert in.heic -o out.jpg` | `valid: dual-layer-jpeg`（ISO 21496-1 双层） | 同上，**逐字节一致** |

**SDR 输入**：与原始项目一致——直接抛错（`unsupported input` /
`LHDR metadata: failed to locate ... local.hdr.meta.data`），不做任何转换、零产物。

辅助命令：`oppoxdr2hdr probe <file>` → `pro-xdr` / `sdr/iso (非 ProXDR)`。

## 实现说明

- 引擎调用链与原始 CLI 相同：`PortableRuntime::new()` +
  `convert_proxdr_file(source, output, request)`，其中 `request.container` 按输出扩展名
  推断（`jpg/jpeg → Jpeg`，其余 `Heif`），等价于原 CLI 的 `container_for_output`
- 转换是无损 remux：base 与 gain map HEVC 码流逐字节搬运，容器重建为 ISO 21496-1
- 构建：`cargo build --release`（零第三方新依赖；libheif 经 pkg-config 链 brew 系统库，
  `PKG_CONFIG` 已在 `.cargo/config.toml` 指到 `/opt/homebrew/bin/pkgconf`）
- 引擎 crates 冻结在 v1.5.0（`crates/xdremux-*`），勿混入上游新版本

## 目录

```
src/                 精简 CLI (main.rs: convert / probe)
crates/              vendored XDRemux v1.5.0 引擎 (12 crates, 去掉原 CLI)
OPPOXDR2APPLEHDR.md  ABA 逆向研究分析文档 (0xC0DE 方案/格式解剖/验收记录)
OPPOXDR2APPLEHDR.md   格式解剖与 ABA 研究文档 (逆向分析结论, 唯一保留物)
```

## 验收记录（2026-12-20, 测试图 IMG_2025-10-02_11h30m36s368.heic）

- `convert → .heic`：与冻结二进制产物 `cmp` 逐字节一致
- `convert → .jpg`：与冻结二进制产物 `cmp` 逐字节一致；validate = dual-layer-jpeg
- `probe`：ProXDR 件 → `pro-xdr`；SDR 件 → `sdr/iso`
- `convert` 喂 SDR：exit 1 + 错误信息，无产物
