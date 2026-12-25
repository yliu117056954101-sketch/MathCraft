# 宿主适配层与公式元数据规范（1.6.0 起）

MathCraft 的定位是「一套公式内核 + 多个文档宿主外壳」：公式引擎（`engine/`，Rust `eqx` → WASM）与
编辑器前端（`wps/addon/editor/`）是**宿主无关的公共内核**，WPS 文字是第一个宿主；以后的 Office Word、
WordCraft 外壳只写各自的「宿主适配器」，不改内核。

```
engine/ (eqx)  ──wasm──▶  wps/addon/core/           wps/addon/editor/           wps/addon/hosts（bridges.js）
  LaTeX → 布局 → PNG/SVG    formula-meta.js（元数据）   editor.js（编辑器逻辑）  ◀── 适配器：WpsBridge / MockBridge
                            host-api.js（探测/契约）    不直接调任何宿主 API       （以后：WordBridge / WordCraftBridge）
```

## 1. 公式元数据规范 `formula:v1`

公式对象（图片）的替代文字里写入 LaTeX 源码与显示属性，**所有宿主与 CLI 共用同一格式**：

```
formula:v1:<base64(UTF-8 JSON)>
```

| 字段 | 类型 | 必填 | 说明 |
|---|---|---|---|
| `latex` | string | 是 | 规范化后的 LaTeX 源码 |
| `fontSize` | number | 否 | 字号（pt，保留 1 位小数），缺省 `12` |
| `display` | boolean | 否 | `true` 行间公式 / `false` 行内公式，缺省 `false` |

约定：

- base64 为标准 base64（含 `=` 填充），内容为 UTF-8 紧凑 JSON；字段顺序固定 `latex → fontSize → display`。
- 读取端必须忽略未知字段（向前兼容）；以后新增字段（如编号）只增不改，仍用 `formula:v1:` 前缀。
- 非 `formula:v1:` 开头、base64/JSON 解析失败、缺 `latex` 时一律按「不是公式」处理（返回 null）。
- 实现：前端 `wps/addon/core/formula-meta.js`（`FormulaMeta.encode/decode/normalize/isFormulaAlt`）；
  CLI `cli/src/main.rs` 的 `formula_alt` / `parse_formula_alt`（同格式、同字段序）；单测 `tools/meta_test.mjs`。
- 宿主落点：WPS 写 `AlternativeText`（降级尝试 `AltText`/`Title`/`Description`/`Descr`）；
  Word 写图片的 alt text / `wp:docPr/@descr`；WordCraft 写其图片对象的替代文字。

## 2. 宿主适配器契约（`wps/addon/core/host-api.js`，契约版本 1）

编辑器只通过 `state.bridge`（适配器实例）访问文档：

| 成员 | 必需 | 说明 |
|---|---|---|
| `name` | 是 | `"wps"` / `"mock"` / 未来的 `"word"` / `"wordcraft"` |
| `capabilities` | 是 | `{ insert, replace, readSelection, baseline, contextFontSize }` 能力声明（布尔） |
| `getSelectedFormula()` | 是 | 当前选区里的公式 → `{ id, shape?, latex, fontSize, display }` 或 `null` |
| `insertFormula(f)` | 是 | 在光标处写入公式；`f = { latex, fontSize, display, png, widthPt, heightPt, belowBaselinePt? }`；返回 `{ ok, id?, message? }` |
| `replaceFormula(id, f)` | 是 | 原地替换已有公式；返回 `{ ok, message? }` |
| `getContextFontSize()` | 否 | 光标处字号 → `{ size, caret, docKey? }`（缺省时编辑器退化为固定字号） |
| `getActiveDocKey()` | 否 | 当前活动文档标识（检测切换文档标签） |
| `prepareFormula(f)` | 否 | 写入前的宿主准备（如再选一次旧图） |
| `editingShape` | 否 | 适配器内部句柄（正在编辑的宿主对象） |

宿主探测（`MathCraftHost.detect(window)`）：

| 宿主 | 识别条件 | 状态 |
|---|---|---|
| `wps` | `window.wps.WpsApplication` 为函数，或旧版 `window.Application` 存在 | **已实现**（`WpsBridge`，WPS 个人版 12.1.0.30321 实测） |
| `word` | Office.js：`window.Word.run` 存在 | 未实现（`create("word")` 会抛错并指向本文档） |
| `wordcraft` | 宿主注入 `window.WordCraft` | 未实现（同上） |
| `mock` | 以上都不是（浏览器预览 / 测试 `?mock=1`） | **已实现**（`MockBridge`，内存文档） |

## 3. 接入新宿主的步骤

1. 在 `detect()` 里补识别（已有 `word` / `wordcraft` 分支）；
2. 新写一个适配器类（建议 `wps/addon/hosts/word-bridge.js`），实现上表契约：
   - `insertFormula`：把 `f.png` 以图片对象插入文档，替代文字用 `FormulaMeta.encode(...)`；
     行内公式尽量按 `f.belowBaselinePt` 做基线对齐（Word 可用 OMML/`w:position` 等宿主机制），做不到就把 `capabilities.baseline=false`；
   - `getSelectedFormula` / `replaceFormula`：读/写图片的替代文字并按 id 定位；
3. 在 `core/host-api.js` 的 `create()` 里注册该 id，并在对应外壳的页面里先加载 `core/formula-meta.js`、`core/host-api.js`、该适配器脚本；
4. 补一条 `tools/meta_test.mjs` 同格式检查 + 宿主适配器的 mock 级测试，再在真机验证读/写/替换/基线。

## 4. 不做的事

- 编辑器（`editor/editor.js`）里不再出现 `window.Application` / `Office` / `WordCraft` 等宿主对象；
- 元数据编解码只有一处实现（`core/formula-meta.js`），适配器与编辑器都调它；
- 宿主特有差异（图片格式、基线机制、选区 API）只留在适配器内部。
