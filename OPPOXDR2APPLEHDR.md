# OPPO ProXDR ⇄ 苹果标准 HDR 双向转换方案

> 建立于 2026-12 对 OnePlus 13T（ColorOS）相机 ProXDR 照片的逆向分析。
> 测试样本：`IMG_2025-10-02_11h30m36s368.heic`（原图在 `/Volumes/Media/3-手机/3.1-手机相机/2025/2025-10/`）。
> 本文所有"已验证"结论均来自实测字节比对，推断部分已明确标注。

---

## 0. 结论速览

| 问题 | 答案 |
| --- | --- |
| ProXDR → 苹果标准有损失吗？ | **图像无损**。base + gain map 两条 HEVC 码流逐字节搬运；OPPO 私有渲染元数据（339B）被物理删除 |
| 为什么 OPPO 相册"检测到 HDR 但不渲染"？ | 正向转换把尾部 manifest 过滤成 2 条无害记录，删掉了 `local.hdr.meta.data`（144B 参数块）等；ColorOS 的 XDR 渲染管线靠读它 |
| 能逆向吗？ | ① 有原件：hybrid graft（苹果 ISO 头 + 原 ProXDR 尾）**手机实测出 HDR 效果**（2026-12-20）；② 只有苹果文件：靠**自定义 EXIF tag 0xC0DE** 保存不可再生数据（已植入验证 + ABA 回环存活），纯自包含变体待手机验证 |
| 官方工具能做逆向吗？ | 不能。`xdremux convert --target oppo` 对苹果源只加元数据，输出仍是 `iso-hdr-heif`，`inspect` 报 no ProXDR payload |

---

## 1. 格式解剖

### 1.1 OPPO ProXDR 文件布局（实测）

```
ftyp  [0:24]                    'heic' brands
meta  [24:3150]                 OPPO 私有 item graph（非标准 iloc，见 1.4）
free  [3150:3162]
mdat  [3162:611656]
      payload[0:8]   = 8B 包装 [00000000][u32 BE mdat 尺寸]   ← OPPO 私有
      payload[8:8+10]= Exif item 前缀: [u32 尺寸=6]['Exif'][0000]
      payload 内还含: base HEVC 码流(608,478B) + Exif + 其他 item
QTI   [611656:691882]           "QTI Debug Meta Data\0" 80,226B，每图不同（sha 各异），
                                正向转换原样保留
尾部区 [691882:1141482] = 449,600B（无 box 头，裸数据）:
      [0:144]     144B 头部: [u32 BE 尾部区总长][f32 1.1|1.2 量化比例][00]
                                 ["OnePlus 13T" 11B][零填充][JFIF JPEG 缩略图…]
      [144:144+G] gain map HEVC 码流 G=449,112-144
      […:-51]    51B 校验块: 33B 每图不透明数据 + 固定 'ff ffd9' + 15B 零
                 （试遍 sha1/256/512/md5 × 各数据组合均不匹配，疑似设备密钥 HMAC）
      […:len-144] 144B local.hdr.meta.data = 36 × float32 LE（见 1.2）
      [len-293:] jxrs manifest: JSON 4 条 + "jxrs" + u24(JSON 长度)
```

**manifest 4 条记录**（catalog 坐标，非物理偏移；读取器疑似按顺序+length 走读）：

```json
[{"length":449112,"name":"local.hdr.linear.mask","offset":449256,"version":1},
 {"length":144,"name":"local.hdr.meta.data","offset":144,"version":1},
 {"length":4,"name":"private.emptyspace","offset":449307,"version":1},
 {"length":47,"name":"watermark.device","offset":449303,"version":1}]
```

注意：名为 `local.hdr.linear.mask` 的 449,112B 记录实为 **gain map 码流**（名称有误导性）；物理的 51B 校验块在 manifest 中无独立命名。

### 1.2 `local.hdr.meta.data`：36 × float32 LE（144B）

6 文件采样（2025-10 ×3 + 13T ×3）归纳：

```
恒定骨架: [1]=0  [2]=144(自指块大小)  [3]=0  [5]=-1  [6]=0  [10]=0
          [18]=10  [19]=6  [23..28]=0  [35]=0
每图变量: [0]≈4.03-4.05(子版本)  [4] 1.0-5.98  [7] 0|1 标志
          [8] -12 ~ -32（负 dB，疑似最小 headroom/对比度）
          [9] 0-3.35
          [11] 48|50  [12] 0/25/27/37（整数档位）
          [13..16] ±0.35（小符号值，疑似逐通道校准 delta）
          [17] 1.2M-10M（大整数 = 手机端存储绝对偏移，非文件内位置）
          [29] 82-341（尼特级亮度统计）  [31] 0|≈0.083
          [32] 0.86-40.4  [33] 4.0-5.8（headroom 比）
```

**这 18 个变量字段就是"不可再生"的核心**：苹果文件的 XMP hdrgm 里 GainMapMin/Max/Gamma 全是默认值（0/2/1,1,1），不含真实参数。

### 1.3 144B 尾部头部

`[u32 BE 尾部区总长][f32 1.1|1.2][00]["OnePlus 13T"][零填充][JFIF JPEG 缩略图…]`
- u32 实测逐文件精确等于尾部区总长（449600/555165/452755…）
- f32 为量化档位（1.1 或 1.2）
- 缩略图可重压缩但无法字节等值

### 1.4 非标 iloc（OPPO 与 XDRemux 输出共用）

`xdremux` 生成苹果文件时**原样拷贝源文件的 iloc**，所以两边布局相同：

```
iloc box: 头 16B（无 reserved 字段——非标！标准是 18B）
条目 16B 步长，从 ils+16 起：
  [+0 id u16][+2 ref u16][+4 cnt u16][+6 2B][+8 off u32 BE][+12 len u32 BE]
off/len = 绝对文件偏移（base_offset_size=0 语义下实测即绝对值）
item 顺序: 0x2710, 0x2711, …, 0x2741(exif), …
exif item (id 0x2741): [off:off+len] = [10B 前缀][TIFF]
```

**权威解析工具**：`/Users/macbook/AI/XDRemux/target/release/xdremux-format-inspect <file>`（输出 iloc 全表 `item cnt cnt off:len`）。

### 1.5 苹果标准输出（XDRemux 产物）布局

```
ftyp  [0:40]
meta  [40:5278]   标准 ISO item graph（iinf/iloc/iprp/iref…，含 tmap/xmp/it35）
free  [5278:5290]
mdat  [5290:1380511]
      = Exif item(10B 前缀+TIFF) + 其他 items + base HEVC + gain map 12 tiles + grid + tmap + xmp(hdrgm)
QTI   [1380511:1460737]   原样保留
尾部  [1460737:1460927] = 190B: 重打包的 2 条 manifest(emptyspace+watermark) + 'jxrs'+u24
      ← 原 449,600B 尾部区只剩这 190B
```

### 1.6 正向转换丢失清单（每张图）

| 丢失 | 大小 | 可否再生 |
| --- | --- | --- |
| `local.hdr.meta.data` 36-float 参数块 | 144B | ❌（XMP 里是默认值） |
| 51B 校验块（33B 不透明 + ffd9 + 零） | 51B | ❌（算法未知） |
| 144B 头部（u32/f32/设备名/JPEG 缩略图） | ~144B | 部分（缩略图无法字节等值） |
| manifest 2 条 HDR 记录及其 catalog 坐标 | JSON | ✅ 结构已知可重造 |
| mdat 8B 包装头 | 8B | ✅ |

保留：base 码流（字节一致，已验证）、gain map 码流（字节一致，工具自带硬校验：发布前回读比对，不一致即拒发）、QTI box、device 水印记录。

---

## 2. 正向转换管线（已批量使用）

```
源目录/*.heic
  → xdremux-dev inspect 判 kind: pro-xdr
  → xdremux convert  → 双图 HDR JPEG（ISO 21496-1）或苹果标准 HEIC
  → SDR 源走 sips -s format jpeg/heic（重编码，轻微有损）
```

- XDRemux 构建：`/Users/macbook/AI/XDRemux/target/release/xdremux`（shallow clone，Rust 1.100.1）
- 2025-10 批次：707 张 = 679 ProXDR（无损 remux）+ 28 SDR（sips）
- 无损性自检：`xdremux-dev validate` → `dual-layer-jpeg` / `iso-hdr-heif`

---

## 3. 逆向转换管线（Apple → ProXDR）

### 3.1 官方工具（结论：不行）

`xdremux convert --target oppo` 作用于苹果源：输出 2.2MB、仍 `iso-hdr-heif`、inspect 无 ProXDR payload。源码里 `IsoHeifArtifactBuilder` 对 `OutputIntent::OppoGallery` 硬拒绝（"requires a ProXDR source"）。

### 3.2 路线 A：hybrid graft（需原件，已完成单张验证）

```
recon = apple[:mdat_end] + orig[QTI 起:EOF]     # 苹果 ISO 头 + 原 ProXDR 完整尾
```

- 产物：`/Users/macbook/Desktop/IMG_2025-10-02_11h30m36s368.heic`（1,910,793B，命名 B_proxd_r_recon）
- 验证：`inspect` = `kind: pro-xdr, hdr-mode: lhdr, manifest 4 条, local-hdr-info true`，与原件基线 8 项指标全同；`validate` ISO 半部仍 `iso-hdr-heif`
- **手机实测（2026-12-20）：ColorOS 相册正常出 HDR 效果** → 渲染器接受 ISO meta 头，HDR 管线只认尾部 jxrs 结构
- 限制：尾部取自原件；原件丢失则 339B 私有数据需走路线 B 的标签

### 3.3 路线 B：自定义 EXIF tag 0xC0DE（自包含，已植入验证）

**目标**：让苹果文件自携带全部不可再生数据，逆向不再依赖原件。

**tag 设计**：
- EXIF IFD0 私有 tag **0xC0DE**（49374），落在 EXIF 标准号段（Interop ≤0xA4C0）外
- 载荷 = base64( 144B 头部 + 51B 校验块 + 144B meta.data ) = 453 字符（含 NUL）

**写入方式（exiftool 走不通，直接二进制手术）**：

```
1. 解析 iloc（1.4 布局），定位 exif entry(id 0x2741): off, len
2. TIFF = off+10；IFD0 追加第 13 条: (0xC0DE, type=2 ASCII, cnt=len(payload), value=TIFF 内相对偏移)
3. 在 exif item 末端(ins = off+len)插入 [3B pad][453B payload]
4. 平移: 所有 off >= ins 的 iloc 条目 off += delta; exif len += delta; mdat box size += delta
   delta = 456（本样本）
```

**验证结果**（`/tmp/pxdr_experiment/apple_planted.heic`，1,461,383B = 原+456）：
- IFD0 n=13，0xC0DE 读回 339B，三段（头部/校验块/meta.data）字节级 PASS
- 插入点之后 1,449,302B 与原件逐字节一致；前段仅 IFD0 条目 + iloc 字段变化
- `validate` 仍 `iso-hdr-heif`；`xdremux-format-inspect` 全表解析正常
- 手术脚本：`/tmp/pxdr_experiment/plant8.py`（通用，幂等检查已内置）

**ABA 回环实测（2026-12-20，以桌面原件为基准 B₀）**：

```
B₀ 原件(1,141,482B) →A convert→ A(1,460,927B) →A+ plant8→ (1,461,383B)
→B 杂交重建(1,910,793B, 尾部=原件 529,826B 字节一致) →A' convert→ (2,229,431B)
```

| 检查 | 结果 |
| --- | --- |
| 0xC0DE 存活整环（A' IFD0=13 标签） | ✅ |
| A' 标签载荷 = 植入值（453 字符逐字节） | ✅ |
| base 码流锚点在 A' | ✅ |
| A' validate | ✅ iso-hdr-heif |
| A' 体积 | ⚠️ +768KB：B 的头（ISO mdat）已含 12 个 tile 项，转换器又从 ProXDR 尾写了一套新 tiles+grid+tmap+xmp → gain map 双份。组装 B 时裁掉头内 tile 项可解 |

**尚未闭环的部分**：
- [ ] 纯自包含变体上手机（尾部 = 0xC0DE 三段 + 苹果侧 gain map 数据 + 重造 manifest；组件桌面级字节验证已过，manifest 293B 为确定性文本）
- [ ] 679 张批量（植入标签 ± 重建 B）
- [ ] （可选）第二个 tag 存原 ftyp+meta(≈3.2KB) 以获得**字节级**完整 ProXDR——手机已证明外壳替换无害，此步只为存档完美主义

---

## 4. 已知环境坑（重要，本机特有）

1. **Python 3.9.6（CommandLineTools, Clang 21）`struct.unpack` bug**：缓冲长度 > 结构尺寸即报
   `unpack requires a buffer of N bytes`（8B 格式给 9~20B 全挂，8B 精确切片正常）。
   → 一切 `struct.unpack(fmt, buf)` 必须传**精确尺寸**切片；`unpack_from` 不受影响
2. **brew exiftool 13.55 写 EXIF 不可用**：`Can't write UNDEFINED/STRING values on this platform`；
   读可用。对含 190B 私有尾的文件写入还报 "garbage at end of file"
3. zsh：`echo ===` 报 "== not found"（`=` 开头 token 被展开），勿用
4. 网络慢时用代理 `socks5://localhost:7890`

---

## 5. 资产与路径清单

| 资产 | 路径 |
| --- | --- |
| XDRemux 仓库/构建 | `/Users/macbook/AI/XDRemux`（`target/release/xdremux`、`xdremux-dev`、`xdremux-format-inspect`） |
| 实验目录 | `/tmp/pxdr_experiment/`（A_apple/A_tagged/B_recon/A_prime.heic、pxdrtail.b64 载荷、plant8.py 手术脚本、all_iloc.txt 权威 iloc 表） |
| 桌面 ABA 三件套 | `IMG_2025-10-02_11h30m36s368.heic`（原件 B₀）、`…B_proxd_r_recon.heic`（B，手机已验证出 HDR）、`…Aprime.roundtrip.heic`（A'） |
| 2025-10 批次产物 | `/Volumes/Storage/2025-10/`（707 JPG）+ `/Volumes/Storage/2025-10/apple_heic/`（707 HEIC） |
| 13T 原图备份 | `/Volumes/Storage/13T-DCIM/heic.bak/`（1751 HEIC，.HEIC 大写） |
| 源（勿动） | `/Volumes/Media/3-手机/3.1-手机相机/2025/2025-10/`（877 文件） |
| 采样分析脚本 | `/tmp/proxdr_profile.py`、`/tmp/meta_scan.py`、`/tmp/proxdr_profile.json` |

---

## 6. 开放问题

1. 51B 校验块的算法（33B 不透明段）——若 ColorOS 渲染前校验它，路线 B 重建文件的手机兼容性取决于此
2. meta.data 18 个变量字段的语义标定（[8] dB？[29] 尼特？[33] headroom？）——可继续多采样回归
3. f32 比例档位（1.1/1.2）与 [7] 标志/相机模式的关系
4. 新拍摄照片如何在 ProXDR 侧自动植入 0xC0DE（拍摄侧 hook 或后期批量），未验证 XDRemux 对"动过刀的 ProXDR"的存活行为（装配器拒收过动刀原件，需研究其 `file-backed data outside the primary mdat` 检查）
