# MathCraft —— LaTeX 公式编辑器（WPS 文字加载项）

MathCraft 是一个本地离线的公式编辑器：**LaTeX 源码输入 + 实时预览**，以 WPS 任务窗格加载项形式运行；
单击文档里的公式图片即可载入源码修改，点「确定」原地替换；也可以把光标放到正文里直接新建公式。

- 引擎内核（`engine/`）是纯 Rust 的 `eqx` crate：LaTeX 子集解析 → 排版 → 渲染 PNG；可被其它外壳复用。
- WPS 版外壳在 `wps/`：`eqx → WASM`、任务窗格网页、本地服务（127.0.0.1:8799）、离线安装器。
- 当前版本：**1.2.0**（`v1.2.0` tag）。

## 目录结构

```
MathCraft/
├─ engine/                 eqx 公式引擎（独立 Rust crate，不依赖 WPS）
│   ├─ src/                ast / latex / layout / render / edit / font / lib
│   ├─ examples/           edit_test、probe_*、render 示例
│   └─ assets/fonts/       latinmodern-math.otf（渲染用数学字体）
├─ wps/                    MathCraft 的 WPS 文字外壳
│   ├─ wasm/               eqx-wasm：把 eqx 编成 eqx_wasm.wasm（无 wasm-bindgen，手写内存导出）
│   ├─ addon/              WPS 加载项目录：taskpane.html、editor/、js/ribbon.js、ribbon.xml、
│   │                      manifest.xml、images/formula.svg、wasm/eqx_wasm.wasm（构建产物）
│   ├─ service/            mathcraft-service：8799 本地服务（静态 addon、/upload-png、/tmp）
│   └─ installer/          离线安装器：src/、readme.txt（=使用说明）、payload/（构建中间产物）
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
4. `cargo build --release -p mathcraft-installer` → 拷到 `release\MathCraft-<版本>\MathCraft-Setup-<版本>.exe`

发布 zip：对 `release\MathCraft-<版本>\` 用系统 `Compress-Archive` 打包成
`release\MathCraft-<版本>-offline.zip`（内含安装器 + `使用说明.txt`）。

## 安装 / 卸载

- 安装（先完全退出 WPS）：`MathCraft-Setup-1.2.0.exe`（静默：`--silent`）。
  - 解到 `%LOCALAPPDATA%\MathCraft`；写 `%APPDATA%\kingsoft\wps\jsaddons\publish.xml`（加载项名 `MathCraftWps`，旧条目清掉）；
  - 注册开机自启 `HKCU\...\Run\MathCraftService`；拉起本地服务 8799；开启 WPS 文字「显示功能区分组名」（保证自定义选项卡与内置选项卡等高）。
- 卸载：`%LOCALAPPDATA%\MathCraft\卸载MathCraft.cmd` 或 `MathCraft-Setup-1.2.0.exe --uninstall`。
- 浏览器本地预览（不需要 WPS）：
  ```bash
  cd wps/addon
  python -m http.server 8812 --bind 127.0.0.1
  # 打开 http://127.0.0.1:8812/taskpane.html?mock=1（带模拟文档，可测试插入/替换）
  ```

## 测试

需要 Playwright（脚本里按绝对路径引用 `formula-editor/node_modules/playwright-core` 与 Chromium；换机器时改脚本顶部常量）：

```bash
cd wps/addon && python -m http.server 8812 --bind 127.0.0.1 &   # 先起静态服务
cd ../../tools
node source_editor_test.mjs     # 输入/模板/符号/错误校验/确定写回 mock/全模板全符号渲染
node source_layout_test.mjs     # 400px / 320px 任务窗格布局截图
```

真机验证：`tools/wpsgui.py` 提供窗口定位/点击/截图辅助，配合 `os.startfile` 打开测试文档
（如 `E:\_liuyang\_workspace\wc_formula_test\inline\wps_test.docx`），在 WPS 里点「MathCraft」选项卡 →
「插入/编辑公式」。

## 复用引擎（给 WordCraft 等）

`engine/` 是独立的 `eqx` crate（只依赖 `tiny-skia`、`ttf-parser`）：
- 本机路径依赖：`eqx = { path = "<...>/MathCraft/engine" }`
- 或 git 依赖：`eqx = { git = "<repo>", tag = "v1.2.0", package = "eqx" }`

## 版本约定

- 版本号三处同步：`wps/installer/Cargo.toml`、`wps/service/Cargo.toml`、`wps/addon/package.json`（以及窗格标题/安装器 `VERSION`）。
- 每次发版：改版本 → `tools\build-wps.ps1` → 打 zip → commit + tag（如 `v1.3.0`）。
