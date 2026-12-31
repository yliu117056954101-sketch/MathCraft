# MathCraft —— LaTeX 公式编辑器（WPS 文字加载项）

MathCraft 是一个本地离线的公式编辑器：**LaTeX 源码输入 + 实时预览**，以 WPS 任务窗格加载项形式运行；
单击文档里的公式图片即可载入源码修改，点「确定」原地替换；也可以把光标放到正文里直接新建公式。

- 引擎内核（`engine/`）是纯 Rust 的 `eqx` crate：LaTeX 子集解析 → 排版 → 渲染 PNG；可被其它外壳复用。
- WPS 版外壳在 `wps/`：`eqx → WASM`、任务窗格网页、管理页、本地服务（127.0.0.1:8799）、托盘程序（`wps/tray`）、离线安装器。
- 当前版本：**1.8.6**。
- **PES 绑定**：`project-id: 1512b8`（本地专家库 `1512b8-MathCraft`，一项目一专家）。

## 背景：为什么会有 MathCraft

- **真实需求**：日常办公写文档经常要敲公式。MathType 是事实标准，但它要收费，而且对 WPS 文字、较新版本 Word 的支持并不好——加载项失效、编辑体验割裂、图片与正文基线错位这类问题经常遇到。
- **第一性原理**：公式编辑这件事拆开看并不神秘——LaTeX 源码 → 解析成语法树 → 排版 → 渲染成图片 → 把图片写进文档并记下源码。既然现成工具不好用，不如从零自己写一套：引擎（`engine/`，纯 Rust 的 `eqx` crate）、WPS 任务窗格外壳（`wps/`）、离线安装器，以及不打开 WPS 直接改 `.docx` 的命令行（`cli/`）。所有源码都在这一个仓库里，不依赖任何商业组件，离线可用。
- **当前定位（请务必知悉）**：这是**初版**，是个人为了日常办公自用而写的，可能存在不少 bug，也远未覆盖 MathType 的全部能力（例如矩阵增删行列、OLE 双击直接编辑、EMF 矢量等尚未实现；WPS 任务窗格写入的公式仍为 PNG——WPS 的 `InlineShapes.AddPicture` 不支持 SVG，加载项 JS 也没有改写当前文档 OOXML 的接口；SVG 矢量自 1.8.6 起由 mathcraft-cli 默认写入 docx，`--no-vector` 可退回 PNG）。目前仅供**自己自用**，不保证兼容性与长期维护；如果拿它处理重要文档，请先备份、先在副本上试。
- **开源精神**：做这个项目也受到 ArtCraft 团队（WordCraft、PdfCraft 等 Craft 系列，GitHub：`storytold`）的感染——他们用纯 Rust 从零重写 Word、PDF 等日常办公软件并开源，把工具的选择权交还给用户。我现在日常也在用他们的 PdfCraft、CADCraft 和 SolidCraft，确实很方便，于是萌生了「公式编辑也可以自己做一个」的想法，这就是 MathCraft 的由来。MathCraft 是在「公式编辑」这个更小的切口上，按同样的思路做的一次个人尝试；因此也把源码公开，若对你有用，欢迎自取、修改。

## 开发方式与工具链

### 大模型

- **DeepSeek V4.1 Flash**：本项目的代码与文档（公式引擎 `engine/`、WASM 胶水、WPS 任务窗格前端、本地服务、离线安装器、无窗口 CLI、测试脚本与 README/使用说明）由作者在 **DeepSeek V4.1 Flash** 的辅助下完成——作者负责提需求、拍板方案、准备测试文档并在真机 WPS 里验收；模型负责具体实现、排查问题与整理文档。
- MathCraft 本体**不调用任何大模型、不联网**：运行时完全离线，本地服务只监听 `127.0.0.1`。

### 工具链

| 环节 | 所用技术 / 工具 |
|---|---|
| 语言 | Rust（`engine` edition 2024；workspace 统一 release profile：`opt-level="z"`、LTO、`codegen-units=1`、`panic="abort"`、`strip`）；前端为原生 HTML / CSS / JavaScript（无框架、无打包器）；测试与辅助脚本用 Node.js、Python 3 |
| 公式引擎 `engine/`（`eqx` crate） | `tiny-skia 0.12`（`png-format` 特性）做 2D 光栅化；`ttf-parser 0.25` 解析 OTF 字形与 MATH 表；自写 LaTeX 子集解析器 → AST → 盒式排版 → PNG 渲染（写 pHYs DPI）；内置字体 `latinmodern-math.otf`；不依赖 WPS/浏览器，可独立复用 |
| WASM 胶水 `wps/wasm/` | 目标 `wasm32-unknown-unknown`、`cdylib`；**不使用 wasm-bindgen**，手写 `alloc` / `free` / `render_latex` / `render_metrics` 等导出与线性内存协议；前端用浏览器原生 `WebAssembly.instantiate` 加载 |
| WPS 加载项 `wps/addon/` | WPS 文字加载项机制（`%APPDATA%\kingsoft\wps\jsaddons\publish.xml` + `manifest.xml`）；功能区 `ribbon.xml`（customUI，`getImage` 回调，SVG 大图标）；任务窗格页面 `taskpane.html` + `editor/*.js`（原生 DOM，宽 400px）；JS API：`window.Application`、`Selection`、`InlineShapes.AddPicture`、`AlternativeText`、`Font.Position`、`PluginStorage` 等，完成插图 / 替换 / 读取源码 / 基线对齐 |
| 本地服务 `wps/service/` | Rust 标准库手写 HTTP 服务（无 Web 框架），监听 `127.0.0.1:8799`：静态 addon、`/upload-png`（临时 PNG 中转）、`/health`；更新检查/下载走内置 HTTPS 客户端（`ureq 3` + `rustls`/平台证书校验，直连 → 环境代理 → 系统代理自动回退，不调用外部 curl）；由安装器注册 HKCU 开机自启 |
| 离线安装器 `wps/installer/` | 纯 Rust + Win32 API（`advapi32` 注册表写开机自启 `MathCraftService` 与「显示功能区分组名」），`include_bytes!` 内嵌 payload 打成单文件 exe；合并写 `publish.xml`、自动清理旧版 FormulaPad、`--silent` 静默安装、`--dir <目录>` 自定义安装目录（1.8.5 起）、`--uninstall` 自删除；**无 NSIS / Inno 等第三方安装框架** |
| 无窗口 CLI `cli/`（`mathcraft-cli`） | 自写参数解析；`zip 3.0.0`（`default-features=false`，`deflate-flate2-zlib-rs` → `flate2 1.1.11` + `zlib-rs 0.6.10`）读写 docx；`serde_json 1.0.157`、`base64 0.22.1` 处理元数据；直接修改 OOXML（`word/document.xml`、`word/_rels/document.xml.rels`、`[Content_Types].xml`、`word/media/`），不依赖 WPS 或 Office |
| 测试 / 验收 | 引擎单测 `engine/examples/edit_test.rs` 等；Playwright（`playwright-core` + Chromium）跑任务窗格 mock 冒烟与布局截图（`tools/source_editor_test.mjs`、`tools/source_layout_test.mjs`）；真机验收用 Python + Pillow + ctypes（Win32 `user32` 枚举窗口、点击、截屏，`tools/wpsgui.py`）在 WPS 个人版 12.1.0.30321 上验证 |
| 构建 / 发布 | PowerShell 一键构建脚本 `tools/build-wps.ps1`（wasm → service → addon → tray → cli → payload → installer）；离线包用系统 `Compress-Archive` 生成；版本管理 Git，远程仓库与 Release 用 GitHub CLI（`gh`）；开发环境 Windows 10/11 x64 |
| 互通数据格式 | 公式元数据写入图片 alt：`formula:v1:<base64(JSON{latex,fontSize,display})>`；行内公式用 `w:position`（半磅，负值下移）对齐正文基线；PNG 写 `pHYs` DPI 让 WPS 按自然尺寸显示 |

## 目录结构

```
MathCraft/
├─ engine/                 eqx 公式引擎（独立 Rust crate，不依赖 WPS）
├─ cli/                    mathcraft-cli：无窗口直接改 .docx 写公式（给 agent/脚本）
│   ├─ src/                ast / latex / layout / render / edit / font / lib
│   ├─ examples/           edit_test、probe_*、render 示例
│   └─ assets/fonts/       latinmodern-math.otf（渲染用数学字体）
├─ wps/                    MathCraft 的 WPS 文字外壳
│   ├─ wasm/               eqx-wasm：把 eqx 编成 eqx_wasm.wasm（无 wasm-bindgen，手写内存导出）
│   ├─ addon/              WPS 加载项目录：taskpane.html、editor/、core/（宿主无关内核：公式元数据规范
│   │                      formula-meta.js、宿主适配层 host-api.js）、js/ribbon.js、ribbon.xml、
│   │                      manifest.xml、images/formula.svg、wasm/eqx_wasm.wasm（构建产物）
│   ├─ service/            mathcraft-service：8799 本地服务（静态 addon、/upload-png、/tmp）
│   └─ installer/          离线安装器：src/、readme.txt（=使用说明）、payload/（构建中间产物）
├─ docs/                   设计/规范文档（host-adapter.md：宿主适配层与公式元数据规范）
├─ tools/                  测试与辅助脚本
│   ├─ build-wps.ps1       一键构建 WPS 全链路（wasm → service → installer → release）
│   ├─ source_editor_test.mjs / source_layout_test.mjs   Playwright 冒烟 + 布局截图（mock 模式）
│   └─ wpsgui.py           WPS 窗口截图/点击辅助（真机验证用）
├─ release/                发布包（.gitignore 排除）
├─ shots/                  测试截图（.gitignore 排除）
├─ Cargo.toml              workspace：engine、wps/wasm、wps/service、wps/installer
└─ .gitignore
```

以后若给 WordCraft 等其它宿主做外壳，在根下平行新建比如 `wordcraft/`（内含它的 `wasm/`、`addon/`、
`installer/`），复用 `../engine`；不要往 `engine/` 里塞任何宿主相关代码。

## 构建（Windows + Rust）

```powershell
# 一键构建（默认 cargo 在 E:\_tools\rust\cargo\bin；可用环境变量 CARGO_BIN 覆盖）
.\tools\build-wps.ps1
```

脚本依次做：
1. `cargo build --release -p eqx-wasm --target wasm32-unknown-unknown` → 拷到 `wps\addon\wasm\eqx_wasm.wasm`
2. `cargo build --release -p mathcraft-service` → 拷到 `wps\installer\payload\mathcraft-service.exe`
3. `wps\addon` → 同步到 `wps\installer\payload\addon`
4. `cargo build --release -p mathcraft-cli` → 拷到 `wps\installer\payload\mathcraft-cli.exe`
5. `cargo build --release -p mathcraft-installer` → 拷到 `release\MathCraft-<版本>\MathCraft-Setup-<版本>.exe`

发布 zip：对 `release\MathCraft-<版本>\` 用系统 `Compress-Archive` 打包成
`release\MathCraft-<版本>-offline.zip`（内含安装器 + `使用说明.txt`）。

依赖说明：1.4.1 起 `wps/service` 新增 `ureq 3`（`rustls` + `platform-verifier` + `socks-proxy`）与
`winreg`（读取系统代理），版本已写入 `Cargo.lock`；首次在新机器上构建需能访问 crates.io
（或本机 cargo 缓存已含这些 crate）。编译 `aws-lc-sys` 需要本机有 CMake（构建机已具备）。

## 安装 / 卸载

- 安装（先完全退出 WPS）：`MathCraft-Setup-1.8.6.exe`（静默：`--silent`）。
  - **默认解到 `%LOCALAPPDATA%\MathCraft`**（与 1.8.4 及更早版本一致）；**1.8.5 起支持 `--dir <目录>` / `--dir=<目录>` 指定安装目录**（绝对路径如 `E:\_apps\MathCraft`；相对路径按当前工作目录解析成绝对路径；路径非法或不可写时中文报错并以非 0 退出码结束）。
  - 不带 `--dir` 时的目录优先级：① 安装器自身位置——在安装目录内，或在 `<安装目录>\updates\` 且上级有 `mathcraft-service.exe`（同目录覆盖升级 / 自动更新拉起的安装包）；② 注册表 `HKCU\...\Uninstall\MathCraft\InstallLocation` 已登记且有效（目录存在且含 `mathcraft-service.exe`）→ 沿用该目录（旧版 1.8.4 服务自动更新时不带 `--dir` 也能装回用户选的目录）；③ 都没有 → 默认 `%LOCALAPPDATA%\MathCraft`。
  - 自动更新：`wps/service` 拉起 `updates\MathCraft-Setup-<新版本>.exe` 时显式带 `--dir <当前安装目录>`（直接 spawn 与受限环境经任务计划兜底两条路径都带），新版本装回同一目录；按提示手动运行或双击 `updates` 里的安装包也会按自身位置推断装回同一目录。
  - 跨目录安装（`--dir` 与已登记目录不同）：允许；旧目录不会自动删除（只提示旧目录位置），HKCU Run 自启、快捷方式与卸载登记改指向新目录。确认新版本正常后可手动删除旧目录。
  - 写 `%APPDATA%\kingsoft\wps\jsaddons\publish.xml`（加载项名 `MathCraftWps`，旧条目清掉）；注册开机自启 `HKCU\...\Run\MathCraftService` 与 `MathCraftTray`；拉起本地服务 8799；开启 WPS 文字「显示功能区分组名」（保证自定义选项卡与内置选项卡等高）。
- 卸载（任一方式）：
  - **Windows 设置 → 应用 → 已安装的应用 → MathCraft 公式编辑器 → 卸载**（安装器已登记当前用户的卸载入口，无需管理员）；
  - 运行 `<安装目录>\卸载MathCraft.cmd`（默认目录即 `%LOCALAPPDATA%\MathCraft\卸载MathCraft.cmd`）；
  - 或 `<安装目录>\MathCraft-Setup-1.8.6.exe --uninstall`（静默加 `--silent`）。
  卸载按「`--dir`（如给出）→ 安装器自身位置 → 已登记 `InstallLocation` → 默认目录」定位真实安装目录（在注销卸载登记之前解析；自定义目录不会再按 `%LOCALAPPDATA%` 找错），且只删除确认含 MathCraft 程序文件的目录（盘符根/用户目录等拒绝删除）。卸载会停止 8799 服务、删开机自启、从 `publish.xml` 移除 `MathCraftWps`、注销卸载入口、删快捷方式并删除安装目录；WPS 下次打开不再加载 MathCraft。
- 浏览器本地预览（不需要 WPS）：
  ```bash
  cd wps/addon
  python -m http.server 8812 --bind 127.0.0.1
  # 打开 http://127.0.0.1:8812/taskpane.html?mock=1（带模拟文档，可测试插入/替换）
  ```

### 让另一台电脑的 agent 帮你安装（通用提示词）

把下面整段直接复制给另一台 Windows 电脑上的 AI agent（能执行命令行/下载文件即可）：

```text
请帮我在这台 Windows 电脑上安装 MathCraft 1.8.6（WPS 文字公式编辑器加载项）。步骤：
1）确认已安装 WPS 文字；
2）彻底结束所有 WPS 进程（wps.exe、wpscloudsvr.exe、promecefpluginhost.exe，
   可用 taskkill /F /IM xxx /T，或提示用户手动退出；wpscloudsvr 可能被守护进程再次拉起，
   稍等几秒再结束一次并确认进程已清零；若 WPS 里有未保存文档请先提醒用户保存）；
3）打开 Release 页下载安装包：
   https://github.com/yliu117056954101-sketch/MathCraft/releases/tag/v1.8.6
   下载 MathCraft-Setup-1.8.6.exe（或 MathCraft-1.8.6-offline.zip 解压出 exe、CLI 和使用说明）；
4）运行 MathCraft-Setup-1.8.6.exe --silent 静默安装（也可去掉 --silent 双击走图形界面；
   想装到指定目录就加 --dir 完整路径，如 --dir E:\_apps\MathCraft；不加则默认装到 %LOCALAPPDATA%\MathCraft），
   等待约 10 秒；
5）验证：curl http://127.0.0.1:8799/health 返回 {"ok":true,"name":"MathCraft",...}；
   确认安装目录（默认 %LOCALAPPDATA%\MathCraft，用了 --dir 则是该目录）里的 mathcraft-cli.exe 存在，--version 输出 mathcraft-cli 1.8.6；
   确认 %APPDATA%\kingsoft\wps\jsaddons\publish.xml 含 MathCraftWps；
6）启动 WPS 文字，若弹出加载项信任提示选信任/允许（对话框默认按钮就是「确定」，按 Enter 即可）；
   若功能区还没出现「MathCraft」选项卡，完全退出 WPS 后重新打开一次文档；
   确认功能区出现「MathCraft」选项卡，点「插入/编辑公式」能打开任务窗格（标题含 v1.8.6）。
如果失败，把报错输出和安装目录里的 service.log 末尾 20 行发给我。
```

- 安装包在公开 Release 里，下载无需 GitHub 登录；首次打开 WPS 若弹「加载项信任」选信任/允许即可（信任记录写入 `jsaddons\authaddin.json`）。
- 首次信任后 WPS 往往要**完全退出再重开一次**才会显示 MathCraft 选项卡；装前请让 WPS 里已打开的文档先保存。
- 目标机器需先装好 WPS 文字（可装在任意盘符/非标准目录，安装器不依赖 WPS 路径）；若加载项没出现，看 `%LOCALAPPDATA%\MathCraft\service.log` 与 `http://127.0.0.1:8799/health`。

## 测试

需要 Playwright（脚本里按绝对路径引用 `formula-editor/node_modules/playwright-core` 与 Chromium；换机器时改脚本顶部常量）：

```bash
cd wps/addon && python -m http.server 8812 --bind 127.0.0.1 &   # 先起静态服务
cd ../../tools
node source_editor_test.mjs     # 输入/模板/符号/错误校验/确定写回 mock/全模板全符号渲染
node source_layout_test.mjs     # 400px / 320px 任务窗格布局截图
node bridge_multidoc_test.mjs   # 假 Application：WpsBridge 不缓存旧文档/不跨文档写入（无需浏览器）
node multidoc_editor_test.mjs   # Playwright + 假 WPS：多文档标签切换时的载入/拒写/原地替换
node update_ui_test.mjs         # Playwright + 拦截 /update/*：更新面板、开关、下载/计划安装/跳过
node title_bar_test.mjs         # Playwright：290–400px 窄窗格下顶栏版本徽标不被截断、标题 tooltip 完整
node baseline_safety_test.mjs   # 纯 Node 假 WPS：行内基线只改图片单字符范围；WPS 扩散时自动回滚正文
node font_follow_test.mjs       # 纯 Node 假 WPS：跟随段落字号取值（10.5pt/混合选区/前后字符/段落/样式回退）
node manage_ui_test.mjs         # Playwright：管理界面（版本/更新开关/诊断/欢迎页/卸载确认/窄屏）
node script_metrics_test.mjs    # 普通侧上下标垂直定位回归（CLI render 指标：below/height/position 与字号等比）
node mcp_test.mjs               # MCP stdio 服务（1.8.0）：initialize/tools/list/tools/call、写保护、render 图片、docx 流程
```

MCP 测试需先 `cargo build --offline -p mathcraft-cli`（或设置 `MATHCRAFT_CLI` 指向已构建的 exe）。

真机验证：`tools/wpsgui.py` 提供窗口定位/点击/截图辅助，配合 `os.startfile` 打开测试文档
（如 `E:\_workspace\_workspace\wc_formula_test\inline\wps_test.docx`），在 WPS 里点「MathCraft」选项卡 →
「插入/编辑公式」。

## 桌面管理端：托盘 + 管理界面 + 快捷方式（1.5.0 起）

- `wps/tray`（`mathcraft-tray.exe`，纯 Win32 无额外依赖）：登录自启的托盘图标；双击/桌面快捷方式打开管理界面；右键菜单「打开管理界面 / 打开公式编辑器（独立预览）/ 检查更新… / 诊断与日志 / 打开安装目录 / 退出托盘（服务继续运行）」；单实例，`--manage`/`--pane`/`--diag`/`--quit`。
- `wps/addon/manage.html`（`manage/manage.css`、`manage/manage.js`）：服务提供的管理页，复用 `/update/*`、`/diag`、`/diag/zip`、`/sys/uninstall`；卡片包括更新（版本/开关/检查/下载/安装/跳过）、常规（基线对齐等）、欢迎页、反馈与诊断（摘要/复制/导出 zip）、加载与诊断（addonState、WPS 进程/残留、ribbon 请求、服务状态）、文件位置（路径复制）、卸载。
- 承载窗口：优先用系统 Edge 的 `--app=<url> --window-size=W,H --user-data-dir=<LOCALAPPDATA>\MathCraft\edge-profile-manage|pane` 独立应用窗口（无地址栏，专属配置目录，不混用日常浏览器配置/会话；已禁用 Edge 首启/同步提示），找不到 Edge 回退默认浏览器；不是内嵌 WebView2 控件。
- 安装器：桌面 `MathCraft.lnk` + 开始菜单 `MathCraft\MathCraft.lnk`（target 为 `mathcraft-tray.exe --manage`，图标 `addon\images\mathcraft.ico`），HKCU Run 增加 `MathCraftTray`；更新/卸载先结束托盘；卸载删除快捷方式与托盘自启；安装完成自动拉起托盘。
- 服务新增：`GET /diag/zip`（调 `mathcraft-cli doctor --zip` 返回诊断包附件）、`POST /sys/uninstall`（需请求头 `X-MathCraft-Action: confirm`）。
- 局限：独立公式编辑器仍只是浏览器/应用窗口里的预览与排版（不能写回 WPS 文档）；托盘「退出」不停止后台服务（WPS 加载项与自动更新继续工作）。

## 普通上下标垂直定位（1.5.1 修正）

1.5.0 及之前的 `engine/src/layout.rs` 普通侧上下标分支把 script 强制夹在 base 包围盒之外（另加 0.08em 间隙），导致下标整枚沉到基线以下、上标整枚悬在字母顶之上，带下标的行内公式还会把正文行高顶高（12pt `C_1` 的 `belowBaselinePt` 达 7.33、`heightPt` 16.29、行内 `w:position=-14`）。

1.5.1 起按 OpenType MATH / TeX 规则允许上下标与 base 在垂直方向重叠，使用字体的 `SuperscriptShiftUp`（cramped 用 `SuperscriptShiftUpCramped`）、`SuperscriptBaselineDropMax`、`SuperscriptBottomMin`、`SubscriptShiftDown`、`SubscriptBaselineDropMin`、`SubscriptTopMax` 常量：

- 上标：`y = max(SuperscriptShiftUp·sz, base.ascent − SuperscriptBaselineDropMax·sz, SuperscriptBottomMin·sz + sup.descent)`；
- 下标：`y = min(−SubscriptShiftDown·sz, −(base.descent + SubscriptBaselineDropMin·sz), SubscriptTopMax·sz − sub.ascent)`；
- 同时存在上下标时的 `SubSuperscriptGapMin` 间距调整保留。

实测（12pt，Latin Modern Math）：`C_1` below 7.33→3.50pt（0.292em）、height 16.29→12.46pt、position −14→−6；`C^1` height 16.29→12.33pt；`A_{ij}` below 8.74→5.20pt；`p_i` 9.45→5.32pt（descender 自动加深，符合 `SubscriptBaselineDropMin`）；`\sum_{i=1}^n` 10.15→6.00pt；`\lim_{x\to0}` 7.26→3.67pt；8/12/18/24pt 等比一致。回归测试：`tools/script_metrics_test.mjs`。

已有文档里的公式不会自动变：保存后重新单击公式并点「确定」即按新排版重渲染并重算行内 `w:position`；批量处理见 `mathcraft-cli replace` / `fix-baseline`。

## 下载/安装进度（1.5.8 起）

- 下载：`net::download_progress` 流式读响应并回报已下字节/总字节（Content-Length）；`/update/status` 返回 `downloadBytes/downloadTotal/downloadPercent`；面板在下载 POST 期间并行轮询（0.8s）显示「下载进度 42% · 2.3 MB / 5.4 MB」进度条。
- 安装：旧服务退出后，安装器在释放文件前临时绑定 `127.0.0.1:8799` 提供 `/update/status`，回报 5 步进度（`installPercent/installPhase/installStep/installTotalSteps`）；启动新服务前停止并释放端口；新服务起来后页面显示新版本并 toast「已更新到 vX」。
- 下载/安装期间服务短暂不可达时前端静默重试（0.7s），不弹「服务不可用」也不显示离线条；完成后进度条隐藏。

## 检查更新遇 403 限流与错误类型（1.5.12 起）

- **非 API 兜底**：GitHub API（60 次/小时/IP）返回 403/429 或失败时，依次改走：
  ① `https://github.com/<repo>/releases/latest` 网页 302 → `/releases/tag/vX.Y.Z`（读最终 URL 得版本号）；
  ② `https://github.com/<repo>/releases.atom`（解析首个 entry 的 tag）。成功后正常「发现新版本」，不再被 API 限额卡住；
  资产地址按固定 Release URL 拼接，校验仍走 `SHA256SUMS.txt`。设置 `MATHCRAFT_UPDATE_API` 指到自建/测试源时不启用兜底。
- **限流时间**：403/429 读取 `X-RateLimit-Reset` / `Retry-After`，消息带「约 N 秒后恢复」；`/update/status` 新增 `rateLimitReset`（Unix 秒）与 `errorKind`（`check`/`download`/`install`/`config`，非错误为空）。
- **管理页/任务窗格显示**：
  - 检查失败（`errorKind=check`）时不再显示「已是最新版本」：标题为「检查失败 · 上次成功 HH:MM:SS，最新 vX（缓存）」，最新版本标「（缓存）」，状态「检查失败」，消息附「预计 HH:MM:SS 恢复」（有 `rateLimitReset` 时）；
  - 底部提示按类型区分：只有 `install` 失败才显示「上次更新未完成…手动运行 updates 安装包」；`check` 显示「检查更新失败…不代表已是最新版本，请稍后重试」；`download` 提示重试下载；
  - 检查失败/无新版本时明确禁用下载/更新/跳过；禁用主按钮改为灰色（不再橙色）。
- **doctor**：【更新状态】按 `errorKind` 区分提示（check→稍后重试不影响已装版本；download→重试下载；install→手动运行安装包并显示限流预计恢复时间）。

## 受限环境自动改走系统任务计划（1.5.18 起）

- 若服务本身运行在受限/沙箱环境（例如安装器/服务由 AI agent 的受限 shell 启动并驻留），它直接创建的安装器子进程会在启动阶段被系统以退出码 5 终止（`CreateProcess` 也可能直接被拒）。
- 1.5.18 起，服务在发现「安装器在 1 秒内以退出码 5 退出」或创建进程被拒时，自动改经 **Windows 任务计划服务**（COM 接口，进程内调用、不派生子进程）在当前用户的正常会话里运行同一个 `updates\MathCraft-Setup-X.exe --silent`（任务名 `MathCraftUpdateInstall`，无触发器、只按需运行一次）；任务计划服务拉起的安装器不继承受限作业环境，会正常结束旧服务、覆盖文件并启动正常环境的新服务。面板显示「检测到受限环境，已改由系统任务计划在正常环境启动安装器，正在安装…」，`service.log` 记录「安装器以退出码 5 提前退出（受限环境）；改经系统任务计划在正常环境启动安装器…」「已通过任务计划服务（任务名 MathCraftUpdateInstall）启动安装器；等待其接管安装」。
- 只有任务计划方式也失败时，才显示原来的「安装失败…请手动运行 Setup --silent」提示（并注明已尝试任务计划方式及失败原因）。45 秒内未接管同样按超时提示。

## 更新编号和引用：合并为一键（1.7.6 起，稳妥版）

- 更新行精简为一个按钮「**更新编号和引用**」。点击后先扫描文档（编号计划 + 按编号更新后名字表计算的引用计划），在确认条里预览，点「应用」才写入。
- 确认条带两个小勾选框：**编号**、**引用**（不支持的项自动置灰不勾）。
  - 默认：有变化的项默认勾选；「自动更新引用」关闭且编号有变化时，引用默认不勾（可在确认条里勾上）。
  - 勾了「编号」且也勾「引用」：先改外置编号，再按新编号刷新带书签引用（编号有跳过时本次不改引用并提示）。
  - 取消勾选「编号」只勾「引用」：按文档当前（未重排）编号重新计算并刷新引用，编号保持不动。
  - 只勾「编号」：引用未勾选时若本来需要跟随，提示「引用未勾选（仍为旧编号）；可再点「更新编号和引用」刷新引用」（自动更新引用关闭时会注明）。
  - 都没勾：toast 提示后保留确认条，不写入；都最新：不出确认条，提示「编号与引用都已是最新」。
- 桥接层 `planReferences` 支持 `opts.names`（传入编号更新后的名字表，Mock 与 WPS 都支持），供预览按新编号计算引用；只刷引用时重新按当前编号扫描。
- 测试：`editor_enhance_test` 第 14 步 14a–14f（默认全勾一起更、只勾编号、只差引用、未勾任何项、取消编号只刷引用、都最新）、12a 布局断言更新；`wps_refs_test` 新增第 6 组（`planReferences({names})`）；截图 `shots/ed_update_all.png`（含 330px 窄屏无横向溢出断言）。

## 更新行：重排编号与刷新引用同排（1.7.5 起）

- 编号行标签改为「**更新**」，行内并排放两个按钮：**重排编号**、**刷新引用**（按钮名与行为不变）。
- 引用行精简为：`引用 [下拉选公式名字] [插入]`，不再放刷新按钮。
- 右侧格式摘要 `编号 (1) · 引用 (1)` 仍留在「更新」行右端；窗格较窄（≤330px）时自动隐藏，不挤压按钮。
- 行为不变：两个按钮都是先扫描文档、在确认条预览，点「应用」才写入；「重排编号」是否联动刷新引用仍由「自动更新引用」开关决定；「刷新引用」只改正文里带书签的引用。
- 测试：`editor_enhance_test` 第 12 步增加更新行/引用行布局断言（标签「更新」、两个按钮都在 `#numRow`、`#refRow` 不再含 `#btnRefreshRefs`、按钮文字保持「重排编号」「刷新引用」）。

## 顶栏设置按钮 + 自动更新开关（1.7.4 起，稳妥版）

- 「⚙ 设置」按钮从编号行移到**顶栏右侧**（「更新」按钮左边，圆形齿轮图标，悬停提示「格式与自动更新设置」）；编号行只剩「重排编号」和格式摘要。
- 设置弹窗新增「自动更新」两项开关（默认都开，localStorage `mathcraft.autoNumber` / `mathcraft.autoRefs`，值 `"1"`/`"0"`）：
  - **自动更新编号**：开 = 插入/替换公式后自动按顺序重排全篇外置编号（1.7.0 起行为）；关 = 只给当前刚插入/替换的公式取号（按它在文档中的顺序位置），其他已有编号一律不动；若按新顺序本来还有别的编号会变，错误条以警告色提示「另有 N 个编号未调整（可能重号/缺号），可点重排编号」。
  - **自动更新引用**：开 = 编号变化（自动顺延或手动「重排编号」应用）后自动刷新正文里带书签的引用；关 = 不自动刷新，手动「重排编号」后有编号变化时提示「自动更新引用已关闭，引用未刷新，可点刷新引用」，手动「刷新引用」按钮照常可用（仍先预览确认）。
- 实现：`bridges.js` 新增 `renumberCurrent(opts)`（Mock 按 `currentId`、WPS 按 `editingShape` 只应用当前公式那一条 change；返回 `totalChanges` 供提示）；提交与重排处按 `state.autoNumber` / `state.autoRefs` 分支；`applyRenumber` 的警告/关闭提示改在 `await refresh()` 之后写，避免被 refresh 清掉。
- 兼容：旧存储没有这两个键时默认开启（与 1.7.3 行为一致）；「恢复默认」重置为英文括号、引用类型带括号、两个自动开关都开。
- 测试：`editor_enhance_test` 第 12 步增设置按钮在顶栏/不在编号行、两个开关默认勾选、恢复默认勾选；新增第 13 步 13a–13c（关闭自动编号后新公式取号、旧编号保持 (99) 并提示；关闭自动引用后重排编号引用保持 (1) 并提示、手动刷新引用 (1)→(2)；恢复默认写回 `1`）；其余前端与 Rust 回归通过。

## 引用类型进设置 + 单一「插入」按钮（1.7.3 起）

- 引用行精简为：`引用 [下拉选公式名字] [插入] [刷新引用]`——移除原来的 `(1)` / `1` 两个按钮；点「插入」按当前设置插入带书签引用。
- 设置弹窗新增「引用类型」：**带括号 `(1)`**（默认，eqref）或 **纯数字 `1`**（ref）；与编号格式、引用括号一起保存（localStorage `mathcraft.refKind`），带即时预览（纯数字时预览为 `1`，引用括号不生效）。
- 「恢复默认」重置为编号英文 `(1)`、引用英文 `(1)`、引用类型带括号；旧设置无 `refKind` 时默认带括号（与 1.7.2 行为一致）。
- 书签按引用类型区分：带括号 `mc_e_*`，纯数字 `mc_r_*`；后续自动/手动刷新照常工作（编号变化时纯数字引用跟着变数字）。
- 测试：`editor_enhance_test` 第 11 步改用「插入」按钮 + 设置切换类型；第 12 步新增 12e（纯数字引用：设置预览 `1`、保存 `refKind=ref`、插入文本 `1` 且书签 `mc_r_1_*`）；其余前端与 Rust 回归通过。

## 格式设置：编号/引用括号分开配置（1.7.2 起，稳妥版）

- 工具栏编号行去掉原来的行内括号切换，改为一个「⚙ 设置」按钮；点开**格式设置**弹窗：
  - **编号格式**：行间公式右侧外置编号的括号——英文 `(1)` / 中文 `（1）`；
  - **引用格式**：正文里引用公式编号的括号——英文 `(1)` / 中文 `（1）`（纯数字引用 `1` 不带括号，不受影响）；
  - 带即时预览、「恢复默认 / 取消 / 保存」；保存后立即生效并写入 localStorage（`mathcraft.numberBracket`、`mathcraft.refBracket`）。
- 两者独立：可以编号中文 `（1）`、引用英文 `(1)`（或相反）；编号行右侧文字显示当前格式（`编号 (1) · 引用 (1)`）。编号不只影响新公式预览/导出，引用影响面板插入与刷新的 eq 引用文本。
- 取消 / 点遮罩 / × 关闭不保存；「恢复默认」只把草稿恢复为英文 `(1)`，要保存才生效。保存只影响之后新插入的编号/引用与预览；文档里已有的编号与引用在点「重排编号」/「刷新引用」时按新格式统一（重排会顺带刷新带书签引用）。
- 兼容旧设置：旧版只有 `mathcraft.numberBracket`；升级后若没有 `refBracket`，引用默认跟随旧编号值（旧 zh 用户继续中文）；新用户默认均英文。
- 测试：`editor_enhance_test` 第 12 步 12a–12d（设置初始/取消不保存/分离保存并实际插入编号与引用验证/恢复默认/旧存储迁移）；其余前端与 Rust 回归通过。

## 正文引用：面板插入 + 自动刷新（1.7.1 起，稳妥版）

- 编号行下方新增「引用」行：下拉选公式名字（`\tag{名字}` 与 `\label{名字}` 自动进入下拉，显示 `名字（编号）`），把光标放在正文要引用的位置后点：
  - `(1)`：插入 eq 引用（英文 `(1)` / 中文 `（1）`，跟随编号括号设置）；
  - `1`：插入纯数字引用（如 `1`）。
  - 插入的是真实文本 + 一个不可见书签（`mc_e_`/`mc_r_` 开头，编码类型与名字，≤40 字符）；有选区时先折叠到选区末尾，不覆盖已选正文。
- **自动刷新**：插入/替换公式使编号顺延、或「重排编号」应用后，面板会自动刷新正文里带书签的引用（只改这些书签范围的文本，其他正文不动），并按新文本长度重建书签。
- 「刷新引用」按钮：手动扫描所有 MathCraft 引用书签，先在确认条预览（如 `(9) → (1)`，含未解析数量），点「应用」才写入；没有变化提示「引用已是最新」。
- **安全边界**：名字解析与编号同源（`\tag{名字}` 或 `\label{名字}`，重名会提示）；找不到对应公式的引用列入未解析并提示、原样保留；找不到书签或文本被改过的引用跳过并告警；只操作带 `mc_e_/mc_r_` 书签的文本范围。
- 说明：面板引用用书签跟踪，仅作用于当前 WPS 文档；CLI 的 `{eqref:name}` / `{ref:name}` 占位符仍由 `mathcraft-cli refs` 处理（面板不改这类占位符）；宿主无书签能力时仍插入文本并明确提示后续不会自动更新。
- 测试：`tools/wps_refs_test.mjs` 5 组假文档（插入/刷新与倒序重建书签/未解析与缺书签/幂等/无书签降级）；`number_plan_test` 增 label 与书签编解码往返；`editor_enhance_test` 第 11 步 11a–11d（Mock 端到端）。

## 命名编号自动顺延（1.7.0 起，稳妥版）

- **规则**：行间外置编号公式的 `\tag{...}` 支持两种写法：
  - `\tag{energy}`（非纯数字）= **命名编号**：名字只是标识，源码与 alt 始终保留 `\tag{energy}`；文档里显示按公式在文档中的顺序自动生成的编号；括号样式沿用 `( )` / `（ ）` 设置。
  - `\tag{3}`（纯数字）= **手动编号**：仍显示 3（保持旧行为），但占一个顺序位置，避免和自动号撞车并保证后续顺延。
  - `\tag*{A}` = 字面标记：不加括号、不参与计数、不改写（旧行为不变）。
- **刷新时机**：
  - 面板每次插入/替换公式成功后自动扫描全篇外置编号并顺延（只在「外置编号版式」段落里改图后编号文本，不改源码、alt 与正文）；有跳过时错误条常驻提示，可点「重排编号」重试。
  - 工具栏「重排编号」按钮：先扫描并在面板内显示确认条（将改几处、示例 `(9) → (1)`、重名/无法识别提示），点「应用」才写入；没有变化提示「编号已是最新」。
  - 直接在 WPS 里删掉公式图片后点一下「重排编号」即可（显式触发，不隐式全篇改写）。
  - 命名编号公式的预览：已有缓存的显示其编号，新建/未知显示 `(自动)`，提交后自动写实际编号。
- **安全边界**：只认「段落有居中/右对齐制表位 + 图后是短编号文本 + 图是行间公式」的外置编号段；行内公式、图内编号、`\tag*`、正文一律不动；应用前逐处核对旧编号仍一致，不一致跳过并告警；按文档位置倒序写入，编号长度变化也不会错位；非外置的带 tag 公式只计数报告（`nonExternal`）不修改。
- **CLI**：`number` / `refs` 支持命名 tag（alt 保留名字、显示顺序号、`--update-refs` 与 `{ref:名字}`/`{eqref:名字}` 可用 `\tag` 名字解析）；`--force` 重排时命名 tag 的 alt 仍保留名字。注意 CLI `number` 的旧行为「给每个行间公式编号」保持不变（未带 `\tag` 的行间公式也会被编号并占位）。
- **范围**：面板按钮为全篇连续编号；按章/节编号走 CLI `number --style chapter|section`。
- 测试：`tools/number_plan_test.mjs`（规则 4 组）、`tools/wps_renumber_test.mjs`（假 WPS 文档 5 组：扫描/应用/旧值跳过/中文括号/重名）、`editor_enhance_test` 第 10 步 10a–10e（Mock 端到端）、CLI 单测 20 项。

## 外置编号对齐修正（1.6.10 起）

- **问题**：1.6.9 面板插入的行间外置编号仍会偏低（公式图被基线位移下移，编号上移值写成 `.5` 磅后又被回滚）。
- **原因（WPS 实测，KWPS 12.1）**：`Font.Position` 只存整磅（10.5→10、11.5→12，`.5` 银行家取整）；1.6.9 把编号上移写成 `10.5` 这类半磅值，读回 `10` 与期望不等就被判失败回滚成 0。同时外置编号的公式图仍走了基线位移，与 CLI 的 `pos=0` 口径不一致。
- **修正**：
  - 外置编号公式图**不做基线位移**（`_addPicture` 对 `numberTag` 跳过 `_applyBaseline`，`_insertNumbered` 用 `_zeroShapePos` 确认清零），与 CLI `number` 一致。
  - 编号上移量取**整磅** `Math.round(图高/2 + 图位移 − 0.30×字号)`，写入后按 ±0.51 容差读回；没落位逐字符重试，只有扩散到 tab/正文才回滚（`_styleNumberRange`）。
  - 替换公式（`replaceFormula`）重写图后编号后同样补设字号与上移，换图高度变化时编号重新居中。
- 测试：`number_layout_test` 增至 14 项（编号上移整磅 11pt/10pt、WPS 银行家取整模拟、替换按新图高重设、外置图不位移）。
- 已按 1.6.9 插入的旧公式：升级后逐个进入编辑点一次「确定」（或 CLI `number --force`）即可按新口径重排居中。

## 编号括号可选与垂直对齐加固（1.6.9 起）

- **编号括号可选**：面板工具栏下新增「编号括号」`( )` / `（ ）` 切换（localStorage 记住，默认英文）；行间 + 顶层 `\tag{编号}` 时，编号文本按所选样式写入（`(1)` / `（1）`），`\tag*` 仍不加括号；面板预览改为「公式本体居中 + 右侧编号文本」叠显，切换括号可见预览同步变化。
  - CLI：`number --paren en|zh`（默认 en）；`refs --paren en|zh` 控制 `{eqref:name}` 的括号（`number --update-refs` 跟随 `--paren`）；`norm_ref_num` 同时识别半角 `()` 与全角 `（）`。
  - 说明：中文括号仅用于**外置编号**（真实文本，由 Word/WPS 用中文字体渲染）；回退图内编号/`--inline-tag` 时内置数学字体没有全角括号字形，仍为图片内英文括号。
- **垂直对齐加固**：
  - 面板 `_applyBaseline` 优先用图形自身 Range 的 Start/End 构造候选范围（`TypeText("\t")` 后 caret 可能过期导致基线位移没命中）；`_insertNumbered` 插图后校验并补做基线位移，并读取图片**实际**字符位移计算编号上移量 = 图高/2 + 图位移 − 0.30×字号，因此无论宿主是否给图片 run 应用 `w:position`，编号都与公式垂直居中。
  - CLI 外置编号段改用「图不做基线位移（无 `w:position`）+ 编号上移 = 图高/2 − 0.30×字号」方案（`number_position_half_pt`），与宿主是否支持图片 run 的 `w:position` 无关；`list` 的 `positionOk`、`numberLayout` 与 `check_document_baseline` / `fix_baseline_xml` 都识别这种编号段（不再误报行间缺 position、不会把编号文本的 `w:position` 清掉）；`redraw`/`retex` 对外置编号段渲染后也置 `pos=0`。
- 测试：`editor_enhance_test` 新增第 9 步（英文/中文括号预览与导出、行内不显示右侧编号）；CLI 单测 19 项（更新 `number_position_half_pt` 期望、全角括号 `norm_ref_num`/`update_ref_tokens`）；`number_layout_test` 12 项；其余 UI/桥接测试全过。

## 面板编号写入修正（1.6.8 起）

- 现象：1.6.7 面板行间 `x=a+b \tag{1}` 插入后，段落制表位已生效（图已居中）但图后编号文本没写出来，只剩公式图。
- 原因与修复：图后「`tab` + 编号」原先靠 `sh.Select()` → `Selection.Collapse(0)` → 读 `Selection.Start` → `Selection.TypeText(\t(1))`；WPS 12.1 里这条路取不到位置/不落字。改为：
  1) 用 `sh.Range.End` 定位图后，`doc.Range(after, after).InsertAfter("\t" + 编号)` 直接写入（`Range.Text` / Selection 依次兜底），编号字号与垂直居中改用该 Range 设置；
  2) 空段落判定加严：`Paragraph.Range.Text` 去空白为空 **且** `Range.End − Start ≤ 1`（只认真正空段落，避免误改带正文的段落）；
  3) 两条路都失败时返回明确 `warning`（含失败原因），面板常驻错误条提示，不再只闪一下 toast。
- 测试：`tools/number_layout_test.mjs` 扩到 12 项（含 Range.InsertAfter 主路径、段落跨度>1 回退、InsertAfter 失败走 Selection 兜底、两条都失败返回 warning）。

## 行间公式编号右对齐（1.6.7 起）

- 问题：`\tag{编号}` 画在图内，编号紧贴公式右侧，无法像论文/Word 原生编号那样「公式居中、编号对齐右边距」。
- CLI `number`（默认改为**外置编号**）：独占一段的行间公式，图片只画公式本体（顶层 `\tag` 不画进图，alt 元数据仍保留 `\tag{编号}`）；整段重排为 `<w:tabs>` 两个制表位（`center` 在文本区一半 → 公式居中，`right` 在文本区右缘 → 编号贴右边距），并清零缩进、段落左对齐；run 顺序 `<w:tab/>` → 公式图 → `<w:tab/>` → 编号文本 run（默认 `(1)`，`\tag*` 不加括号；`w:sz` 同公式字号；`w:position` 按公式几何中点做垂直居中微调）。
  - 文本区宽读文档 `sectPr` 的 `pgSz w:w` − `pgMar left/right/gutter`（缺省 A4 + 1800 边距）；编号是真实文本（可搜索/复制）；`{ref:name}`/`{eqref:name}` 引用刷新不变。
  - 已是 `tab + 公式 + tab + 编号文本` 版式的段落可重复编号/重排（幂等）；保留原 `\tag` 编号（不带 `--force`）时也会外置对齐；`--force` 重排已有编号。
  - 段落里还有正文、多个公式或其它内容 → 不整行重排，回退图内编号（输出 `inlineFallback` 计数）；`--inline-tag` 强制保持图内编号（输出 `inlineTagCount`）。
  - `redraw` / `retex` 遇到外置编号段落只渲染公式本体（alt 仍保留 `\tag`），不会在图里再画一遍编号。
- 面板（WPS 桥）：行间 + 顶层 `\tag` 且光标所在段落为空 → 用段落对象设「居中 + 右对齐」制表位，插入 `<tab>` → 公式图 → `<tab>` → 编号文本（文本区宽取 `PageSetup` 页宽−左右边距；编号字号随公式，垂直居中微调带扩散检测回滚）；`AddPicture` 失败会回滚刚插入的 tab。段落非空 / 取不到页宽 / 宿主无制表位 → 回退图内编号。行内公式、替换旧式图内编号公式保持原行为；替换外置编号公式时原地换图并同步图后编号文本。
- 测试：CLI 单测 19 项（新增 `doc_text_tabs_from_sectpr`、`build_numbered_paragraph_has_tabs_and_number`、`para_formula_kind_detects_plain_numbered_mixed`、`number_position_half_pt_centers_on_formula`、`split_top_tag_ex_reports_star`）；`tools/number_layout_test.mjs`（假 WPS 9 项）；`editor_enhance_test` 第 8 步（行内/行间/`\tag*`/花括号内 tag）。

## 公式编号与交叉引用（1.6.6 起）

- 引擎：`\tag{编号}` / `\tag*{编号}`（顶层）→ `Node::Tagged`：正文照常排版，右侧间隔 1em 画编号（默认加圆括号，`\tag*` 不加）；`\label{name}` → `Node::Label`（零尺寸标签，不绘制）。正体文本（`\text`/`\mathrm`）保留原始 `-`/`*`（此前会被替换成数学减号 −/∗）。
- CLI **`number --docx FILE (--out OUT | --in-place) [--style continuous|chapter|section] [--sep .] [--start N] [--force] [--update-refs] [--dry-run]`**：
  - 给每个**行间公式**编号，把 `\tag{编号}` 写进公式 LaTeX 并重绘（编号画在公式右侧）；已带 `\tag` 的公式默认保留（`--force` 重排）；渲染失败保留原公式并入 `skipped`。
  - `--style chapter`：按文档里的 1 级标题（`w:pStyle` 含 heading1/标题1 或 `1`）里的数字自动分章，编号 `章{sep}序`（如 `1-1`、`3.2`）；`section` 按 1/2 级标题分节，编号 `章{sep}节{sep}序`；找不到标题时退化为顺序号。
  - `--start N` 连续编号起始；`--update-refs` 同时刷新正文引用。
- CLI **`refs --docx FILE (--out | --in-place) [--dry-run]`**：按公式的 `\tag` 与 `\label{name}` 刷新正文里的 `{eqref:name}` → `(编号)`、`{ref:name}` → `编号`；未找到标签的占位原样保留并在 `unresolved` 列出；已是最新则 `updated=0`（幂等）。
- 实测：在含 `Heading1 第1章 测试` 的文档里给带 `\label{energy}` 的行间积分公式 `number --style chapter --sep - --update-refs` → 公式 LaTeX 变为 `…\label{energy}\tag{1-1}`；正文 `见式 {eqref:energy} 与 {ref:energy}` → `见式 (1-1) 与 1-1`；未知引用保留在 `unresolved:["nope"]`；`refs` 再次运行 `updated=0`；`number --force --start 5` 重排为 `5`。
- CLI 单测 +3：`split_top_tag_and_labels`、`ref_tokens_update_and_unresolved`、`scan_headings_reads_style_and_number`（CLI 共 14 项）。

## 长公式自动断行与 aligned 增强（1.6.5 起）

- **自动断行**：引擎 `eqx::layout::wrap_display(node, font, max_width_em) -> Node`：顶层 `Row` 超过 `max_width_em`（em）时按原子宽度 + 原子间距贪心折行；需要断开时在已容纳的项里**从后往前找最后一个关系符/二元运算符（Rel/Bin）断在其后**（逐项量宽用 `layout(item, Style::root(true))`，原子间距 `inter_space/18*size`），找不到就硬断在最后一项；折成 `Node::Multline`（首行左、中间居中、末行右）。不超宽 / 非 Row / 只折出 1 行时原样返回。
- CLI：`render` 新增 `--max-width EM`（仅行间公式生效；PNG 与 `--svg` 都走断行；JSON 增 `maxWidthEm`）。
- **aligned 多列**：`aligned`/`align`/`split` 的列间距按「对」排布——偶数列右对齐、奇数列左对齐；同一对内 0.10em、对与对之间 1.1em（多组 `&` 对齐点分组清晰）；cases 0.95em、普通矩阵 0.55em 不变。
- **multline / 自动断行行**：各行保留当前 `display` 风格（大运算符仍是行间尺寸；此前固定按 text 风格）。
- 测试 `engine/tests/wrap_test.rs` 4 项：短公式不折、长公式折行且拼回原式、优先断在关系符后、aligned 多列组内紧/组间宽间距。

## 文档级批量操作（1.6.4 起，CLI）

- **`redraw --docx FILE (--out OUT.docx | --in-place) [--size N | --delta D] [--dry-run] [--no-baseline]`**：批量重绘全文公式（`formula:v1` 公式图片）：`--size` 统一字号、`--delta` 增减字号、都不给则保持原字号用当前引擎重排；先逐条渲染预检，**渲染失败保留原图**并记入 `skipped`（回退）；成功才替换（逆序替换保持偏移有效，旧 rId/media 清理复用）。`--dry-run` 只预检不写盘。
- **`retex --docx FILE (--out | --in-place) --find A --replace B [--dry-run]`**：对全部公式的 LaTeX 做字面替换并重绘受影响公式（未命中不动；失败保留原公式并入 `skipped`）。
- **`tex2formula --docx FILE (--out | --in-place) [--size 12] [--dry-run] [--no-baseline]`**：扫描正文文本 run 里的 `$…$`、`$$…$$`、`\(…\)`、`\[…\]`，把片段转成公式图片（同一 run 内；文本前后拆成独立 run 并保留原 `rPr`）；渲染失败的片段**保留原文**并列入 `skipped`。`--size` 默认 12。
- 输出 JSON 统一含 `total / converted|redrawn|replaced / skipped[] / skippedCount / dryRun / docx / formulaCount`。
- CLI 单测新增 `tex_segments_find_basic`、`scan_text_runs_only_plain_text`、`xml_escape_text_escapes_markup`；实测：`base.docx`（10 公式）redraw `--size 14` → redrawn 10；`--delta 2` → redrawn 10；retex `\frac→\dfrac` → matched 1 replaced 1；含 `$E=mc^2$ $$…$$ \(…\)` 的文档 tex2formula → converted 3、formulaCount 10→13。

## 源码编辑器增强（1.6.3 起）

- **语法高亮**：输入框为透明文字的 textarea，底下叠一层 `<pre id="hl">` 高亮层（`editor.css` `.src-hl`/`.hl-*`）：命令（`.hl-cmd` 蓝）、花括号（`.hl-brace` 棕）、`^`/`_`（`.hl-script` 紫）、数字（`.hl-num` 绿）、`%` 到行尾注释（`.hl-comment` 灰斜）；高亮层与输入框同步滚动，光标/选区/输入仍是原生 textarea 行为。
- **括号配对**：光标紧邻 `{` 或 `}`（光标在字符前或字符后）时，`findBraceMatch` 找到配对的另一侧，两侧加 `.hl-brace-match` 高亮；跳过 `\{` `\}` 转义（按反斜杠个数奇偶判断）。
- **命令/环境自动补全**：输入 `\fra` 等前缀时弹出候选列表（`#acList`，≤12 条，含中文说明 `HL_CMD_DESC`），`↑/↓` 选择、`Enter/Tab` 接受、`Esc` 关闭；接受后命令补成 `\frac `（带尾随空格）；`\begin{pm` / `\end{pm` 补成 `\begin{pmatrix}` 等环境名。列表以 fixed 定位贴在输入框下方（下方空间不足时翻到上方）。
- **错误定位**：`validateSource` 的每个失败分支带 `pos`；校验失败时提示追加「（第 L 行第 C 列）」，光标自动选中出错字符（`setSelectionRange(pos, pos+1)`）并在高亮层标 `.hl-err`；未知命令/环境/花括号/`\left`–`\right` 不配对均定位。
- 回归测试 `tools/editor_enhance_test.mjs`（Playwright，7 步）：高亮类别、括号配对 2 处、命令补全接受为 `\frac `、环境补全 `\begin{pmatrix}`、`{a} }` 定位第 1 行第 5 列、未知命令定位第 1 行第 1 列、Esc 关闭补全不失焦。

## SVG 矢量输出（1.6.2 起）

- 引擎：`eqx::render::render_node_svg(node, font, px_per_em, display, pad)` / `render_latex_svg(latex, px_per_em, display)` → `SvgImage { svg, width, height, below_baseline_px }`。字形轮廓经 `Font::outline_direct` 直接转成 SVG `<path d="…">`（不依赖查看端字体），分数线/根号线/边框等规则线转 `<rect>`；颜色随 `Item` 的 `color`（`\textcolor`/`\color`）输出；透明底，`viewBox` 与像素尺寸同 PNG 口径。
- CLI：`mathcraft-cli render --latex TEX --out FILE.svg --svg [--size 12] [--display]`（`--out` 写 SVG 文本；JSON 返回 `format:"svg"`、`widthPx/heightPx/widthPt/heightPt/belowBaselinePt/svgBytes`）。
- 编辑器：任务窗格工具栏新增「SVG」按钮（`#btnSvg`，在「清空」之后）：把当前公式导出为 `mathcraft-<时间>.svg` 文件（透明底）；`eqx.js` 新增 `renderSvg(latex, px, display)`，wasm 导出 `render_svg`。
- 引擎测试 `engine/tests/svg_test.rs` 4 项：结构（svg 头尾/含 path/无 NaN）、颜色与 rect（boxed 4 条、分数线）、SVG 元素数 == 布局项数、1.6.1 新命令均能出 SVG。

## 更多 LaTeX 命令（1.6.1 起）

- **字体变体**：`\mathbf` `\mathit` `\mathbb` `\mathcal` `\mathfrak` `\mathsf` `\mathtt` `\boldsymbol` `\bm`（映射到 Unicode 数学字母，由内置 Latin Modern Math 渲染；字体缺字形时回退：`\mathcal` 小写回退斜体、`\mathbb` 希腊字母回退普通斜体）。`\mathrm{…}` 修正为正体（此前走了 `Sym` 被斜体化）。
- **堆叠标注**：`\overset{上}{底}` `\underset{下}{底}` `\stackrel{上}{底}`。
- **边框/占位**：`\boxed{…}`（四边规则线）；`\phantom{…}`（含 `\hphantom` `\vphantom`：保留尺寸不绘制）。
- **手动定界符**：`\big` `\Big` `\bigg` `\Bigg` 及 `l/r/m` 变体（×1.2/1.8/2.4/3.0 倍，按数学轴居中）；同时修复 `\left[` `\right]` 解析（`[` `]` 之前不认）。
- **颜色**：`\textcolor{red}{…}`、`\color{red} …`（常用颜色名 red/blue/green/orange/purple/cyan/magenta/yellow/teal/brown/navy/olive/maroon/lime/pink/gray/black/white，或 `#RRGGBB`）；渲染与图片项带颜色，PNG/SVG 均按色绘制。
- **多行**：`\substack{a\\b}`（上下标里的多行）；环境 `gather`/`gather*`（居中）、`multline`/`multline*`（首行左、中间居中、末行右）、`split`、`eqnarray`/`eqnarray*`。`\tag`/`\notag`/`\nonumber` 目前吞掉（编号与交叉引用见后续版本）。
- 前端命令白名单（`editor.js` `KNOWN_CMDS` / `KNOWN_ENVS`）同步更新；引擎新增 `engine/tests/features_test.rs`（9 项）。

## 宿主适配层与公式元数据规范（1.6.0 起）

- **公式元数据规范 `formula:v1`**：公式图片替代文字统一写 `formula:v1:<base64(UTF-8 JSON)>`，字段 `latex`（必填）、`fontSize`（默认 12）、`display`（默认 false）；读取端忽略未知字段（向前兼容）。实现抽到宿主无关的 `wps/addon/core/formula-meta.js`（`FormulaMeta.encode/decode/normalize/isFormulaAlt`），CLI 的 `formula_alt` / `parse_formula_alt` 保持同一格式；`tools/meta_test.mjs` 做编解码/兼容/字节一致性单测。
- **宿主适配层**：编辑器前端只通过适配器契约（`state.bridge`：`getSelectedFormula / insertFormula / replaceFormula / getContextFontSize / getActiveDocKey / capabilities`）操作文档，不再在编辑器里直接访问 WPS 对象。`wps/addon/core/host-api.js` 负责宿主探测（`MathCraftHost.detect`：WPS → `window.wps.WpsApplication`/`window.Application`；Word → Office.js `Word.run`；WordCraft → `window.WordCraft`；否则 `mock`）与适配器实例化（`MathCraftHost.create`）。当前已实现 `wps`（`editor/bridges.js` 的 `WpsBridge`）与 `mock`（`MockBridge`）；`word` / `wordcraft` 已预留探测，适配器待实现（`create` 会抛带指引的错误）。
- 接入 Word / WordCraft 的完整契约、元数据字段表与步骤见 **`docs/host-adapter.md`**。

## 已是最新版本时的显示（1.5.19 起）

- 当前版本 = 最新版本（`hasUpdate=false`）时：面板/管理页的「立即更新」按钮禁用（灰色，`disabled`），「下载更新」同样禁用；`/update/status` 的 `downloaded` 恒为 `false`（旧更新包文件即使还在 `updates` 里也不再显示「已校验」）。
- 残留的「安装失败」错误（`status=error` + `errorKind=install` 但已无可用更新）不再作为主状态显示：状态改为「已是最新版本」，底部提示也不显示手动运行安装包。
- 服务端此时收到 `POST /update/install` 不再进入错误状态，而是回到 `idle` 并提示「当前已是最新版本，无需更新」。

## 失败提示只取本次日志（1.5.14 起）

- 服务启动安装器前记录 `updates\install.log` 与 `install-raw.log` 的当前字节偏移；安装器提前退出时只读取**本次新增**部分作为提示里的日志：
  - 本次安装器未写 `install.log`（启动阶段即退出）：明确写「本次安装器未写入 install.log（启动阶段即退出，未进入安装流程），install-raw.log 本次仅有 HH:MM:SS 的启动分隔行（无 stdout/stderr 输出）；上次 install.log 写入于 HH:MM:SS」——不再把上一次安装的旧日志当成「日志尾部」；
  - 本次有写入时显示「本次安装器日志：…」；只有 raw 输出时提示「本次安装器未写入 install.log，install-raw.log 本次输出：…」。
- `install-raw.log` 的分隔行带本地时间：`===== [1798212119 | 23:21:59] 服务启动安装器：… ————`。
- 提示末尾列出两个日志文件路径；45 秒超时提示保持不变。

## 更新安装失败兜底与日志（1.5.10 起）

- **安装日志**：`updates\install.log`（安装器自己写的结构化阶段日志，带时间戳：启动参数/pid → 停止旧服务 → 接管进度端口 → 释放文件 → publish.xml → 启动服务 → 退出）；`updates\install-raw.log`（服务重定向的安装器 stdout/stderr，含 panic 与分隔行）。服务启动安装器时同时写一行 `===== [时间] 服务启动安装器：…`。
- **失败兜底**：服务监视安装器子进程。正常成功时安装器会先结束旧服务；若子进程提前退出而旧服务仍在运行（例如受限/沙箱环境里子进程在启动阶段即以退出码 5 被终止，连 `main` 都没进），服务立刻把状态置为 `error`：消息含退出码、运行毫秒数、日志尾部与手动安装命令（`"updates\MathCraft-Setup-X.exe" --silent` 或双击），并写 `service.log`。45 秒仍未接管也会置 `error`。面板显示「出错」、清空进度条、按钮重新可点；`autoInstall` 处于 `error` 时不会每 4 秒盲目重试。
- **状态字段**：`/update/status` 新增 `statusAt`（最近状态变化时间）与 `installerPid`（当前安装器 pid）。
- **doctor**：新增【更新状态】段——`status=error` 时显示错误信息；`installing` 持续 ≥25 秒提示安装器可能已退出，并给出手动运行 `updates` 里安装包的路径。
- **说明**：若服务本身运行在受限作业/沙箱环境（例如由 agent 的受限 shell 直接启动安装器后，服务继承了该环境），其派生的安装器子进程可能在启动阶段被系统以退出码 5 终止；此时按面板提示手动运行 `updates` 里的 Setup（或双击）即可正常安装，装完状态恢复 idle。正常 Windows 登录自启（HKCU Run）启动的服务不受此影响。

## 文档公式基线自检与第三方约定（1.5.9 起）

- `mathcraft-cli list --docx f.docx`：每个公式新增 `positionOk`（行间须有负值 `w:position`；行内无 position 视为可接受，正值算错），末尾 `baseline` 汇总：`{ok, needsFix, displayTotal, displayMissing, displayPositive, inlineTotal, inlineMissing, inlinePositive}`。
- `mathcraft-cli doctor --docx f.docx`：诊断末尾追加【公式基线】段，列出「行间缺 `w:position` / position 为正」的旧公式或第三方生成公式（最多 5 条样例 + 总数），提示跑 `fix-baseline`；行内缺 position 只提示不算错。结论里也会带上该提醒。
- `mathcraft-cli fix-baseline` 输出新增 `displayPositionAdded` / `inlinePositionAdded`（原先没有 position 或为 0、本次补齐的行间/行内公式数）与 `message`。
- **给第三方生成器 / 校验脚本的约定（1.5.7 起）**：生成公式图片时，行内与行间都按 `render` 返回的 `positionHalfPt` 给公式图片所在 run 写 `<w:rPr><w:position w:val="…"/></w:rPr>`（负值；为 0 不写）。行间写 position 是为了让同段右侧手写编号/文字与公式数学基线对齐（图片视觉位置不变）。校验建议：行内须有负值 position（`--no-baseline` 写入的除外）；行间允许无 position（旧版 ≤1.5.6 文档）或负值 position；行间 position 为正、或要求「行间不得有 position」的旧规则请改为按深度核对。

## 行间公式与手写编号对齐（1.5.7 起）

行间公式图片同样按 `belowBaselinePt` 写 run 级 `w:position = -2*round(belowBaselinePt)`（与行内一致）：

- 图片底边不再充当段落基线，段落基线升到公式数学基线；图片视觉位置不变，同段右侧手写的编号 `(1)` 等文字与公式基线对齐（对齐 TeX/LaTeX 公式编号基线；此前编号掉到公式下沿）。
- CLI `insert/replace --display`、`fix-baseline`、任务窗格行间插入/「确定」与模板/示例、`--no-baseline` 全部同步；旧文档用 `mathcraft-cli fix-baseline --docx in.docx --out out.docx` 或重新单击公式→确定即可。
- 注意：1.5.7 起行间公式 run 也带负值 `w:position`（如 `rac` display 12pt 为 `-18`）；自定义校验若限制「行间不得有 position」需改为按公式基线深度核对。WPS 真机样例对照见 `shots/num_align_wps.png`。

## 伸缩括号横向定位（1.5.3 修正）

`engine/src/layout.rs` 的 `stretchy_delim`（供 `\binom`、矩阵等直接使用）此前用「墨迹宽度 + 0.04em」当作括号 advance，忽略了字形左右侧留白；而 `\left...\right` 用的 `layout_delim` 用的是 `advance_em`。结果 `\binom` 与 `pmatrix` 的左括号离内容远、右括号贴边甚至挤到图边，模板面板的二项式图标也偏右不对称（34px 图标墨迹边距 L9/R3）。

1.5.3 起 `stretchy_delim` 改用字形实际 advance（`advance_em(vgid)*g_size`，保留墨迹宽度兜底），与 `layout_delim` 同口径：`\binom{n}{k}` 12pt 左右边距 50/50px、`pmatrix` 64/64px，二项式图标 34px 下 L9/R10；公式的上下标、分式、基线数值不变。引擎单测：`cargo test -p eqx`（`stretchy_delim_advance_uses_glyph_advance`）。

## 更新重试与自动清残留（1.5.5 起）

- 更新面板「立即更新」在 `pendingInstall=true`（等待退出 WPS 后安装）时保持可点击：WPS 已退出会立即安装；WPS 仍在运行则重新计划并刷新提示（不再永久变灰）。
- 后台更新线程在 `pendingInstall` 且仍有 WPS 进程时，按「清理残留」同一规则自动结束无窗口旧 `wps.exe`（`diag::cleanup_plan`，有可见窗口的 WPS 永不自动结束），清完即自动安装；`已计划更新` 文案会给出有窗口/无窗口残留数量及「清理残留」/重试指引。
- 1.5.6：服务启动/轮询发现已无更新可装时自动清除遗留的 `pendingInstall` 标记；`/update/status` 仅在确有新版本可装时返回 `pendingInstall=true`（避免旧版卡住后直接覆盖装新版，遗留标记在下一版发布时误触发自动安装）。

## 残留进程清理（1.5.4 起）

管理界面 →「加载与诊断」→「清理残留」（有疑似残留时可点），二次确认后 `POST /diag/kill-residual`（带 `X-MathCraft-Action: confirm`）：

- 只结束**无可见窗口**的 `wps.exe`：无可见 WPS 时要求启动 ≥30 秒（刚启动的跳过）；有可见 WPS 时只清比最新可见实例早 >60 秒的旧实例（正常的无窗口同级子进程不动）。绝不关闭有窗口的 WPS，也不删除文档。
- 服务端用 Win32 `TerminateProcess` 直接结束（不派生子进程）；结果返回 `killed/failed/skippedRecent/wpsProcessCount/wpsVisibleCount/wpsResidualCount` 并记 `service.log` 的 `[diag]` 行。
- 加载提示文案已同步提示该入口；服务单测 2 项（清理候选规则）共 12 项，`manage_ui_test.mjs` 覆盖按钮/确认弹窗/请求头/提示。

## 加载诊断与独立入口（1.4.5 起，应对 WPS 选项卡偶发不显示）

WPS 的 Web 加载项按需异步挂载：残留旧 `wps.exe`（尤其无窗口实例）时再开新实例，可能静默不拉取 MathCraft。1.4.5 加了可观测与自救：

- 服务端：`/ribbon.xml`、`/taskpane.html`、`/editor/*` 等静态 GET 逐条写 `service.log`（`[addon] GET /ribbon.xml 200 ua=...`）；后台枚举 `wps.exe`（PID/启动时间/是否有可见窗口，识别与最新实例相差 >60s 的无窗口残留）；`/update/status` 增加 `wpsProcessCount/wpsVisibleCount/wpsResidualCount/lastRibbonRequestAt/lastAddonRequestAt/addonRequestCount/addonState/addonLoadedHint`；`GET /diag` 返回完整诊断 JSON。
- 判定 `addonState`：`loaded`（本次 WPS 启动后收到过 ribbon.xml）/ `starting`（<15s）/ `timeout`（≥15s 未收到）/ `no-wps` / `no-window` / `unknown`（服务在 WPS 启动后才重启）。`timeout` 时写日志并尝试弹 Windows 气泡通知；`loaded` 但有无窗口残留时 `addonLoadedHint` 提示完全退出 WPS 后重开。
- 更新面板：显示 `addonLoadedHint` 黄色提示条；新增「诊断」按钮（拉 `/diag`，显示并复制诊断摘要）。
- CLI：`mathcraft-cli doctor [--zip [FILE]]` 输出人话结论并导出诊断包 zip（summary/diag/service.log/update.json/publish.xml/authaddin.json/tasklist/meta）；`mathcraft-cli pane [--dry-run]` 用默认浏览器打开独立编辑器页（不依赖功能区，仅预览/排版，不写回 WPS 文档；服务未起会自动拉起）。
- 已知局限：未做常驻托盘图标；独立浏览器页不连 WPS 文档；本地 jsaddon 化/极简启动器留待评估。

## 自动更新（任务窗格「更新」按钮 + 服务 `/update/*` + CLI `update`）

任务窗格右上角「更新」面板：显示当前/最新版本与状态，三个可独立开关的设置（默认：自动检查开、自动下载关、自动安装关）：

| 设置 | 默认 | 行为 |
|---|---|---|
| 自动检查更新 | 开 | 服务启动约 12 秒后与每 24 小时查 GitHub `releases/latest` |
| 自动下载更新包 | 关 | 后台下载 `MathCraft-Setup-<ver>.exe` 到 `updates\` 并校验 SHA-256 |
| 自动安装更新 | 关 | 仅在已下载且 WPS 完全退出时静默安装；绝不强关 WPS |

- 手动操作：「立即检查 / 下载更新 / 立即更新 / 跳过此版本 / 恢复跳过」。点「立即更新」时若 WPS 正在运行，会记为「计划更新」——保存文档并完全退出 WPS 后，服务检测到 WPS 退出即自动静默安装；WPS 已退出时立即安装。
- 校验：读取该 Release 的 `SHA256SUMS.txt` 与下载文件比对，缺失或不匹配都拒绝安装。
- 跟随段落字号（1.4.4 起）：新建公式默认读取光标处/选中文字的字号（`bridges.js getContextFontSize`：选区 `Font.Size` → 首字符/前后相邻字符 → 段落/段落样式；支持 10.5pt 等小数），PNG DPI、宽高、alt `fontSize` 与 `belowBaselinePt` 都按该字号计算；窗格新增「跟随」按钮（默认高亮），点 A−/A+ 转手动，点「跟随」/「清空」/「取消」恢复跟随；单击已有公式载入时保持原字号。仅影响之后插入/替换的公式，WPS 里事后改段落字号不会自动缩放图片。
- 公式基线对齐（1.4.2 起安全化；1.5.7 起行间同样处理）：行内与行间公式都依赖 run 级 `w:position` 下移（分式/根号在基线以下的部分需要真实下移，单靠 PNG 透明底边做不到）；行间下移后同段右侧手写编号/文字与公式基线对齐（不再掉到公式下沿）。编辑器只对「插图占位的那一个字符」的范围设 `Font.Position`，前后校验相邻正文文字并检查整篇是否被扩散；检测到 WPS 把字符位置应用到正文时立即回滚为 0 并放弃本次下移（公式略高、正文不损）。更新面板底部新增「行内公式基线对齐」开关（`update.json` 的 `baselineAlign`，默认开），异常环境可关闭。
- 联网（1.4.1 起）：不调用外部 `curl.exe`，用内置 HTTPS 客户端依次尝试 **直连 → 环境代理**（`HTTPS_PROXY`/`ALL_PROXY` 等）**→ 系统代理**（Windows「Internet 选项」`ProxyEnable`/`ProxyServer`），任一可用即成功并记忆该方式。全部失败时面板 `message` 会列出每种方式各自的原因（例如直连超时、某代理连不上、环境代理变量无法解析），完整记录写入 `service.log`。
- 服务接口：`GET /update/status`、`POST /update/config|check|download|install`；设置存 `%LOCALAPPDATA%\MathCraft\update.json`，安装包存 `updates\`。
- CLI：`mathcraft-cli update`（状态）、`update --check|--download|--install`、`update --auto-check on|off --auto-download on|off --auto-install on|off`、`--skip VER / --clear-skip`。
- 注意：从 1.3.3 及更早版本升级，需先手动安装一次 1.8.6（旧版无更新接口）；1.4.0 若有更新检查报 `curl 退出码 5` 的环境问题、或 ≤1.4.1 曾被行内基线的 `w:position` 残留影响，也直接手动装 1.8.6 即可。需要能访问 GitHub（或其可用代理）。

## 无窗口写入：mathcraft-cli（给 agent / 自动化）

不需要启动 WPS、不弹任务窗格，直接改磁盘上的 `.docx`；安装后在
`%LOCALAPPDATA%\MathCraft\mathcraft-cli.exe`，构建产物在 `target\release\mathcraft-cli.exe`。

```bash
mathcraft-cli list    --docx in.docx
mathcraft-cli insert  --docx in.docx --out out.docx --latex "\frac{a}{b}"            # 行内，文末
mathcraft-cli insert  --docx in.docx --out out.docx --latex "E=mc^2" --after "设函数"
mathcraft-cli insert  --docx in.docx --out out.docx --latex "\sum_{i=1}^n i^2" --display   # 行间居中新段
mathcraft-cli insert  --docx in.docx --out out.docx --cell 1,2 --latex "\pi r^2"       # 表格第 1 行第 2 列内
mathcraft-cli insert  --docx in.docx --out out.docx --cell 2,2 --display --latex "\frac{4}{3}\pi r^3"  # 单元格内行间
mathcraft-cli replace --docx in.docx --out out.docx --index 1 --latex "\sqrt{ab}-2-1"
mathcraft-cli replace --docx in.docx --out out.docx --match "旧LaTeX" --latex "新LaTeX" --size 12
mathcraft-cli render  --latex "x^2+y^2" --out f.png
mathcraft-cli insert  --docx in.docx --out out.docx --latex "\\sum_{i=1}^n i^2" --display   # 默认即矢量：SVG + PNG 兜底（1.8.6 起）
mathcraft-cli insert  --docx in.docx --out out.docx --latex "\\frac{a}{b}" --no-vector            # 只要 PNG（旧行为）
```

- 写入公式默认同时嵌入 SVG 矢量（`word/media/imageN.svg`，`a:blip` 内 `asvg:svgBlip`）+ 同名 PNG 兜底（`word/media/imageN.png`）；不认 SVG 的旧版/阅读器自动回退 PNG。`--no-vector` 只写 PNG，`--vector` 保留兼容（1.8.6 起默认已开，可省略）；`render` 行为不变：仍默认 PNG、`--svg` 才输出 SVG。alt=`formula:v1:<base64 JSON>`（1.5.2 起 `wp:docPr` 与 `pic:cNvPr` 的 `descr`/`title` 四处同写；1.3.0–1.5.1 只写 `wp:docPr`），行内与行间都按基线**只给公式图片所在 run**写 `w:position`（与编辑器一致；`--no-baseline` 可不写）。
- `--out` 输出新文件，或 `--in-place` 原地修改；成功打印一行 JSON，失败非 0 退出。
- 定位：`--at end`（文末）、`--para N`（第 N 个正文段落，0 起，表格内段落不计）、`--after "文字"`（首个包含该文字的 run 之后，
  表格单元格内文字也可以）、`--cell R,C`（顶层表格第 R 行第 C 列，行列从 1 起；行内插到单元格末尾，`--display` 在单元格内另起居中段）。
- 表格：`list` 列出表格内公式并带 `inTable/row/col`；`replace` 可按 `--index` 或 `--match` 替换表格内公式。
- 修复旧版残留/补齐基线：`mathcraft-cli fix-baseline --docx in.docx --out out.docx`（或 `--in-place`）：删除正文文字 run / 段落标记（`w:pPr/w:rPr`）上被 ≤1.4.1 编辑器误写的 `w:position`，并按公式深度改正每个公式 run 的 `w:position`（行内/行间都写负值），原本已正确的公式 run 不动；输出统计 JSON（`formulaRunsFixed` 只计实际补写/改正的公式 run，`displayPositionAdded` / `inlinePositionAdded` 为原先无 position 或为 0、本次补齐的行间/行内公式数，`removedPositions` 只计真正删除的旧标签，`message` 为中文摘要）。
- 矢量与诊断（1.8.4 起，1.8.6 起默认矢量）：`insert`/`replace`/`redraw`/`retex`/`tex2formula` 默认写 SVG（`a:blip` 内 `asvg:svgBlip`）+ 同名 PNG 兜底（Word 2016+ 等按矢量显示，导出 PDF 不再被降采样；`redraw` 可把已有 PNG 公式整篇转矢量）；`--no-vector` 只写 PNG，`--vector` 保留兼容（默认已开，可省略）；`render` 仍默认 PNG、`--svg` 才输出 SVG。`render`/`insert`/`replace` 的 JSON 含 `warnings` 与 `unknownCommands` 及 `vector`（默认 true）；`redraw`/`retex`/`tex2formula` 增加逐条 `warnings` 与 `vector`（未知命令、`\text{中文}` 会告警；画面仍按字面文本/空白出图，兼容旧图）。`\{ \}` 与 `\lbrace \rbrace` 等定界符输出花括号本身；新增 `\otimes` 等 30+ 常见符号。

- 限制：只改磁盘文件（WPS 正开着的文档先关闭/另存再改）；合并单元格按实际格子（不是 gridSpan 列号）计列。
- 任务窗格 vs CLI（矢量）：WPS 任务窗格写入的仍是 PNG——WPS 个人版 12.1 的 `InlineShapes.AddPicture` 不支持 SVG（WPS 社区技术支持的答复是「不支持 svg，使用 png,jpg 等格式都行」），加载项 JS 也拿不到当前文档的 OOXML 部件、无法写 `asvg:svgBlip`+PNG；要在打开中的文档上做安全写回，只能继续走 PNG。需要矢量公式用 `mathcraft-cli`（对磁盘 `.docx`，默认即 SVG+PNG 兜底；`--no-vector` 退回 PNG）。
- 给 AI 客户端标准接入：`mathcraft-cli.exe mcp`（见下节「MCP 接入」）。

## MCP 接入（给 AI 客户端 / agent，1.8.0 起）

不需要单独的 exe：同一个 `mathcraft-cli.exe` 加 `mcp` 子命令，就是一个标准 MCP **stdio server**（换行分隔 JSON-RPC 2.0；stdout 只写协议、日志走 stderr；stdin 关闭即退出），内部调用既有 CLI 子命令，原有 CLI 命令与参数行为不变。

**客户端配置**（`mcp.json`；把路径换成实际用户名，或 `%LOCALAPPDATA%` 展开后的绝对路径）：

```json
{
  "mcpServers": {
    "mathcraft": {
      "command": "C:////Users////<你的用户名>////AppData////Local////MathCraft////mathcraft-cli.exe",
      "args": ["mcp"]
    }
  }
}
```

**暴露的工具**（6 个，少而稳）：

| 工具 | 类型 | 作用 / 主要参数 |
|---|---|---|
| `mathcraft_list` | 只读 | 列出 `.docx` 里公式（LaTeX/字号/行内行间/基线/外置编号段）并返回基线汇总；`docx` |
| `mathcraft_check` | 只读 | 只返回公式数量与 `baseline` 是否需修复；`docx` |
| `mathcraft_render` | 只读 | LaTeX → PNG/SVG；`latex`、`out`（可省，写临时目录）、`format`、`display`、`size`、`maxWidthEm`、`returnImage` |
| `mathcraft_number` | 写入 | 编号重排；`docx` + `out` 或 `inPlace:true`（二选一，默认只写新文件）；`style`、`sep`、`start`、`paren`、`force`、`updateRefs`、`dryRun` |
| `mathcraft_refs` | 写入 | 刷新 `{ref:name}/{eqref:name}`；`docx`、`paren`、`out`/`inPlace`/`dryRun` |
| `mathcraft_tex2formula` | 写入 | 正文 LaTeX 定界符批量转公式（默认写 SVG 矢量 + PNG 兜底）；`docx`、`size`、`vector`（默认 true；false=只写 PNG）、`out`/`inPlace`/`dryRun` |

- 安全边界：写入类默认必须给 `out`（只写新文件）或 `dryRun:true`；只有显式 `inPlace:true` 才覆盖原文档（且不能与 `out` 同时给）；不暴露需要操作 WPS GUI/窗口的能力。
- `tools/call` 的业务失败（缺文件、参数不合法、CLI 报错）返回 `isError: true` 的可读中文文本；未知工具返回 JSON-RPC `-32602`。
- `--help` 里也会列出 `mcp` 子命令；客户端看到的工具描述与 JSON Schema 由服务端 `tools/list` 提供。

## 复用引擎（给 WordCraft 等）

`engine/` 是独立的 `eqx` crate（只依赖 `tiny-skia`、`ttf-parser`）：
- 本机路径依赖：`eqx = { path = "<...>/MathCraft/engine" }`
- 或 git 依赖：`eqx = { git = "<repo>", tag = "v1.2.1", package = "eqx" }`

## 版本约定

- 版本号三处同步：`wps/installer/Cargo.toml`、`wps/service/Cargo.toml`、`wps/addon/package.json`（以及窗格标题/安装器 `VERSION`）。
- 每次发版：改版本 → `tools\build-wps.ps1` → 打 zip → commit + tag（如 `v1.8.0`）。
