MathCraft 公式编辑器 · WPS 文字加载项
版本 1.8.6 · Windows 64 位 · 离线安装包

1.8.6 更新要点（写公式默认使用 SVG 矢量：CLI 默认写 SVG + PNG 兜底）
  · mathcraft-cli 的 insert / replace / redraw / retex / tex2formula 默认即写矢量：同时在
    word/media/ 写入 SVG（a:blip 内 asvg:svgBlip 扩展，Word 2016+ 等支持 SVG 的阅读器按矢量
    显示，导出 PDF 不再被降采样发虚）与同名 PNG 兜底（不认 SVG 的旧版/阅读器自动回退 PNG）。
  · 新增 --no-vector：显式退回只写 PNG（旧流程）；原 --vector 参数保留兼容（1.8.6 起默认已开，
    可省略）。render 命令行为不变：仍默认输出 PNG，只有加 --svg 才输出 SVG。
  · 既有能力不变：alt 元数据 formula:v1（wp:docPr 与 pic:cNvPr 的 descr/title 四处同写）、
    公式 run 的基线 w:position、公式编号与引用、warnings/unknownCommands、out/in-place/dry-run 照旧。
  · WPS 任务窗格仍写入 PNG：WPS 的 InlineShapes.AddPicture 不支持 SVG，加载项 JS 接口也不能
    直接改写当前文档的 OOXML 部件（asvg:svgBlip），因此任务窗格内的默认矢量写入尚未实现；
    需要矢量公式请用 mathcraft-cli 处理磁盘上的 .docx（建议先关闭 WPS 里的该文档或另存副本）。
  · 其余功能与 1.8.5 相同。

1.8.5 更新要点（安装器支持 --dir 指定安装目录；自动更新/卸载全链路按真实安装目录）
  · 安装器新增 --dir <目录> 与 --dir=<目录>：可把 MathCraft 装到任意目录（如 E:\_apps\MathCraft）；
    相对路径按当前工作目录解析成绝对路径；路径非法或不可写会中文报错并以非 0 退出码结束。
  · 不带 --dir 时保持旧行为：全新安装仍默认装到 %LOCALAPPDATA%\MathCraft（兼容 1.8.4 及更早用法）。
    已有安装时优先装回原目录：① 安装器自身位置（安装目录内，或 <安装目录>\updates\ 里的安装包）；
    ② 注册表已登记且有效的 InstallLocation；③ 都没有才用默认目录。
  · 自动更新：服务拉起 updates\MathCraft-Setup-<新版本>.exe 时带 --dir <当前安装目录>（直接启动与
    受限环境改走任务计划的兜底路径都带），自定义目录安装后更新仍装回同一目录。
  · 卸载同样定位真实安装目录（--dir → 安装器自身位置 → 已登记 InstallLocation → 默认），
    自定义目录不会再按 %LOCALAPPDATA% 找错删错；只删除确认含 MathCraft 程序文件的目录。
  · 跨目录安装允许但不删旧目录（只提示旧目录位置）；托盘 Edge 配置目录、服务回退与 CLI doctor
    都改为按 exe 同目录派生，不再假设 %LOCALAPPDATA%\MathCraft。
  · 其余功能与 1.8.4 相同。

1.8.4 更新要点（转义花括号/张量符号、未知命令诊断、docx 矢量 SVG 写入）
  · 修复 \{ \} 被当成字面文本输出的问题：现与标准 LaTeX 一致，输出花括号本身（\{ \} 以及
    \lbrace \rbrace \lbrack \rbrack \vert \Vert 等具名定界符普通位置都支持）。
  · 新增 30+ 常见符号：\otimes \bigotimes \oplus \bigoplus \ominus \odot \bigodot \oslash
    \boxtimes \boxplus \boxminus \boxdot \ltimes \rtimes \bowtie \wedge \vee \neg \top \star
    \vdash \models \therefore \because \cong \simeq \asymp \ll \gg \prec \succ \preceq \succeq
    \supset \supseteq \subsetneq \supsetneq \ni 等。
  · 未知命令不再静默：mathcraft-cli render / insert / replace 的 JSON 增加 warnings 与
    unknownCommands（redraw / retex / tex2formula 增加逐条 warnings）；\text{中文} 给出
    「字体不支持」告警（中文仍不显示）。画面仍按字面文本出图（兼容旧图），脚本可据此拦截。
  · mathcraft-cli 新增 --vector（insert / replace / redraw / retex / tex2formula）：公式同时写入
    SVG 矢量图（asvg:svgBlip）与 PNG 兜底图；Word 2016+ 等支持 SVG 的软件按矢量显示，导出 PDF
    不再被降采样发虚，旧版/不认 SVG 的软件回退 PNG；redraw --vector 可把已有公式整篇换成矢量图。
  · 修复 [Content_Types].xml 缺 Default 时插到 XML 声明后导致 docx 包非法的问题。
  · 其余功能与 1.8.3 相同。

1.8.3 更新要点（行内公式默认墨色改为纯黑，\color{black} 生效）
  · 公式默认笔画色由 #11141C 改为纯黑 #000000，行内公式与 Word/WPS 正文纯黑并排不再显浅
    （PNG 与 SVG 输出一致；已插入的旧公式图片不变，新插入或重绘的公式用新墨色）。
  · 修复 \color{black} / \textcolor{black}{...} 被当成默认墨色的问题，按 xcolor 语义输出纯黑 (0,0,0)；
    \color{#000000}{...} 等十六进制颜色原本可用，保持不变。
  · 其余功能与 1.8.2 相同。

1.8.2 更新要点（aligned 多行公式的字号一致性）
  · 修复行间公式里 aligned/align/split 等对齐环境把分式、求和号排成行内小尺寸的问题：
    现在行间公式中的多行对齐式与普通行间公式一样按行间尺寸排（分式更大、求和号不缩），
    折行后的长公式与未折行的公式大小一致；矩阵（pmatrix 等）与 cases 不受影响。
  · 其余功能与 1.8.1 相同。

1.8.1 更新要点（修复 \mathrm 内含命令/上下标时的渲染）
  · 修复 \mathrm{...} 里含命令或上下标时被当普通文本原样显示的问题：
    如 \mathrm{MN\cdot m} 以前显示成 "MN\cdotm"，现在正确排出"MN·m"（字母保持正体、\cdot 正常成点乘号）；
    \mathrm{m^2} 这类上下标写法也能正常渲染。
  · 同时修正原始花括号组回放时命令名与后续字母粘连的问题（\cdot + m 曾被拼成 \cdotm 当未知命令）。
  · 原有 \mathrm{abc}（纯字母）行为不变；其余功能与 1.8.0 相同。

1.8.0 更新要点（mathcraft-cli 增加 MCP 子命令，标准接入 AI 客户端）
  · `mathcraft-cli.exe mcp` 是标准 MCP（Model Context Protocol）stdio server，无需另装 exe；
    客户端（WorkBuddy 等）的 mcp.json 配置 command 指向 mathcraft-cli.exe、args 填 ["mcp"] 即可。
  · 工具（6 个）：只读 mathcraft_list / mathcraft_check / mathcraft_render；写入 mathcraft_number /
    mathcraft_refs / mathcraft_tex2formula。写入类默认必须指定 out（写新副本）或 dryRun=true，
    只有显式 inPlace=true 才覆盖原文档；不暴露依赖 WPS 窗口的能力。原有 CLI 命令与参数不变。

1.7.6 更新要点（更新「编号和引用」合并为一键）
  · 更新行只留一个按钮「更新编号和引用」：先扫描文档并在确认条预览，确认条里可分别勾选「编号」「引用」
    （默认都勾；自动更新引用关闭且编号有变化时引用默认不勾），点「应用」才写入。
  · 勾了编号先改外置编号，再按新编号刷新带书签引用；取消勾选编号只刷引用时按当前编号刷新。
  · 只勾编号会导致引用暂时对不上时（或关闭自动更新引用），提示「引用未勾选…可再点更新编号和引用」；
    未勾选任何项提示后保留确认条；都最新时不出确认条直接提示。按钮行为不变：只改外置编号与带书签引用文本。

1.7.5 更新要点（「重排编号」「刷新引用」并排到「更新」行）
  · 编号行标签改为「更新」，行内并排放「重排编号」和「刷新引用」两个按钮（按钮名与行为不变：
    都是先扫描预览、确认后应用；重排编号是否联动刷新引用仍由「自动更新引用」开关决定）。
  · 引用行精简为「引用 [下拉选名字] [插入]」，不再放刷新按钮；右侧格式摘要保留在「更新」行，
    窗格较窄时自动隐藏。

1.7.4 更新要点（设置按钮移到顶栏 + 自动更新编号/引用开关）
  · 「⚙ 设置」从编号行移到顶栏右侧（更新按钮旁），编号行只留「重排编号」与格式摘要。
  · 设置弹窗新增「自动更新」：自动更新编号（默认开；关闭后插入/替换只给当前公式取号，
    其它编号不动，若会重号/缺号会提示，可手动「重排编号」）；自动更新引用（默认开；
    关闭后编号变化不自动刷新引用，手动点「刷新引用」仍可用且先预览确认）。
  · 两个开关保存到本地，恢复默认=都开；旧版本无此设置时默认均为开（行为与 1.7.3 一致）。

1.7.3 更新要点（引用类型进设置 + 引用行只留「插入」按钮）
  · 引用行精简为：引用 [下拉选公式名字] [插入] [刷新引用]；原 (1)/1 两个按钮去掉，改由设置里的
    「引用类型」决定插入带括号的编号（1）还是纯数字 1（也可分别配英文/中文括号）。
  · 设置弹窗新增「引用类型」：带括号 (1) / 纯数字 1，与编号格式、引用格式一起预览/保存/恢复默认。
  · 点「插入」即按当前引用类型与括号在正文光标处插入带书签引用，后续随编号自动刷新。

1.7.2 更新要点（编号格式 / 引用格式分开配置 + 单独设置界面）
  · 编号行原来的 ( ) / （ ） 行内切换改为「⚙ 设置」按钮：弹窗里分别设置「编号格式」与「引用格式」
    （各选英文 (1) 或中文 （1），带预览、恢复默认、取消/保存）；保存后记住，下次打开保持。
  · 两者独立：例如编号中文 （1）、正文引用英文 (1) 可同时使用；编号行右侧显示当前格式摘要。
  · 修改只对后续插入/预览立即生效；文档里已有编号与引用在点「重排编号」/「刷新引用」时按新格式统一。
  · 兼容旧设置：旧版只存了编号括号中文的用户，升级后引用默认跟随为中文；新用户默认均英文。

1.7.1 更新要点（正文引用：面板插入 + 自动刷新，稳妥版）
  · 新增「引用」行：下拉选公式名字（\tag{名字} 或 \label{名字}）→ 在正文光标处点「(1)」插入
    形如 (1)/(1 中文括号) 的引用，或点「1」插入纯数字引用；插入真实文本 + 隐藏书签，随编号自动更新。
  · 插入/替换公式或点「重排编号」后，正文里带书签的引用自动跟着刷新（只改书签范围文本）；
    「刷新引用」按钮先扫描预览（如 (9) → (1)），确认后才应用；找不到名字会提示且不改动。
  · 兼容边界：只动 MathCraft 书签范围；找不到书签/文本被改过的引用跳过并提示；不支持书签的环境
    仍插入文本但会明确告知不会自动更新；CLI 的 {eqref:名字}/{ref:名字} 占位符仍由 CLI refs 处理。

1.7.0 更新要点（命名 \tag{名字} 自动编号 + 重排编号按钮，稳妥版）
  · \tag{energy}（非纯数字）= 命名编号：源码/alt 始终保留名字，文档里按顺序自动显示 (1)(2)(3)…；
    插入/替换后自动顺延后续编号；\tag{3}（纯数字）保持固定但占位；\tag*{A} 字面标记不参与。
  · 工具栏新增「重排编号」：先扫描列出将改几处（如 (9) → (1)），确认后才应用；只改外置编号文本，
    不改源码、alt 与正文；旧值不一致/无法识别会跳过并提示。中文/英文括号切换照常生效。
  · CLI number / refs 支持命名 tag 与按名字引用；旧文档与旧行为兼容。
  · 注意：用 1.7.0 之前的版本插入的公式仍按原编号显示；需要顺延时点一次「重排编号」或重新编辑确定。

1.6.10 更新要点（行间外置编号垂直对齐修正）
  · 修正 1.6.9 面板行间编号仍偏低的问题：WPS 的 Font.Position 只存整磅（10.5→10、11.5→12），
    之前编号上移写成 10.5 等半磅值，读回不等就被回滚；现按整磅上移并容差读回，逐字符重试保底。
  · 外置编号公式图不再做基线位移（贴基线 pos=0，与 CLI 输出一致），编号上移 = 图高/2 − 0.30×字号；
    替换公式后重写编号也会重新设字号与上移（换图高度变化仍居中）。
  · 已用 1.6.9 插入的旧编号公式：升级后逐个点进去再按一次「确定」即可重新居中。

1.6.9 更新要点（编号括号可选 + 垂直对齐加固）
  · 编号括号：面板新增 ( ) / （ ） 切换（默认英文括号）；行间 + \tag{编号} 的外置编号按所选样式显示；
    预览改为公式本体居中 + 右侧编号本体叠显；CLI number / refs 新增 --paren en|zh。
  · 垂直对齐：外置编号段公式图不做基线位移、编号上移到公式垂直中心（半磅 w:position）；
    面板插图后校验基线与图片实际位移并按实际值算编号上移量；不同宿主下编号都与公式垂直居中。
  · list/doctor/fix-baseline/redraw/retex 识别外置编号段（不再误报或清掉编号的 w:position）。

1.6.8 更新要点（面板行间编号写入修正）
  · 修复 1.6.7 面板行间 + \tag{编号} 插入后只有公式图、图后编号没写出来的问题：
    改用图后 Range.InsertAfter 直接写入「tab + 编号文本」（Selection 方式保留兜底），
    编号字号与垂直居中同步改用该 Range；空段落判定同时核对文本与段落跨度；
    写入失败会在面板上明确提示原因（不再静默）。

1.6.7 更新要点（行间公式编号右对齐：公式居中、编号贴右边距）
  · 行间公式 + \tag{编号}：编号不再紧贴公式，而是独占一段的行间公式自动「外置编号」——
    段落设居中/右对齐两个制表位（读页面宽度与左右边距），公式居中、编号右对齐到右边距（同论文样式）。
  · 外置编号时图片只画公式本体，alt 仍保留 \tag 便于再编辑；编号是真实文本可搜索复制，
    正文 {ref:name}/{eqref:name} 引用照常刷新；行内公式、段落里有正文时仍用图内编号。
  · CLI：mathcraft-cli number 默认外置编号（可重复编号幂等，--inline-tag 可保留图内编号）；
    redraw / retex 对外置编号公式不会再重复画编号。

1.6.6 更新要点（公式编号 + 交叉引用）
  · 引擎：\tag{编号} / \tag*{编号}（顶层）渲染为右侧编号（默认带圆括号），\label{name} 为零尺寸标签；
    正体文本（\text/\mathrm）保留原连字符 -（不再变成数学减号 −）。
  · CLI number：给行间公式编号（\tag{编号} 写进公式并重绘；--start N / --force 重排已有编号 /
    --style continuous|chapter|section 按 1/2 级标题数字自动分章分节 / --sep .|- / --update-refs 同时刷新引用）。
  · CLI refs：按公式的 \tag 与 \label 刷新正文占位 {ref:name} → 编号、{eqref:name} → (编号)；未解析的保留并列出。

1.6.5 更新要点（长公式自动断行 + aligned 多列对齐增强）
  · 引擎 wrap_display(node, font, max_width_em)：行间公式超过最大宽度时自动折行，优先断在关系符/二元运算符后，
    折成 Multline（首行左、中间居中、末行右）；CLI render 新增 --max-width EM（PNG 与 --svg 均支持）。
  · aligned/align 多列（多组 & 对齐点）按「对」排布：对内紧贴 0.10em，组间 1.1em；multline 各行保留 display 风格。
  · 引擎新增 tests/wrap_test.rs（4 项）。

1.6.4 更新要点（文档级批量操作：redraw / retex / tex2formula）
  · redraw：批量重绘全文公式（--size N 统一字号 / --delta D 增减，默认保持字号用当前引擎重排）；
    逐条预检渲染，失败保留原图并列入 skipped（回退）；--dry-run 只预检不写盘。
  · retex：对全部公式 LaTeX 做字面替换（--find A --replace B）并重绘受影响公式，失败保留原公式。
  · tex2formula：扫描正文文本里的 $…$ / $$…$$ / \(…\) / \[…\] 批量转成公式图片（同一 run 内；
    默认字号 12，--size 可调；渲染失败的片段保留原文并列入 skipped）。
  · 输出需 --out OUT.docx 或 --in-place（--dry-run 可不写）。

1.6.3 更新要点（LaTeX 源码编辑器增强）
  · 语法高亮：命令（蓝）、花括号（棕）、^ _（紫）、数字（绿）、% 注释（灰）——高亮层叠在输入框下，输入仍原生。
  · 括号配对：光标紧邻 { 或 } 时高亮配对的另一侧（含嵌套与 \{ \} 转义处理）。
  · 命令/环境补全：输入 \fra 弹候选（含中文说明），↑↓ 选择，Enter/Tab 接受，Esc 关闭；\begin{pm 补 pmatrix 等。
  · 错误定位：校验失败的提示附「（第 L 行第 C 列）」，光标自动选中出错字符并在输入区标红。

1.6.2 更新要点（SVG 矢量输出）
  · 引擎新增 SVG 输出（render_node_svg / render_latex_svg）：字形轮廓转 path、规则线转 rect，颜色跟随 \textcolor/\color，
    不依赖查看端字体，放大/打印不糊。
  · CLI：mathcraft-cli render --latex … --out f.svg --svg（透明底 SVG；JSON 输出 widthPx/heightPx/widthPt/…/svgBytes）。
  · 任务窗格工具栏新增「SVG」按钮：把当前公式导出为 SVG 文件（透明底）。

1.6.1 更新要点（补齐高频 LaTeX 命令）
  · 字体变体：\mathbf \mathit \mathbb \mathcal \mathfrak \mathsf \mathtt \boldsymbol \bm（Unicode 数学字母，
    内置字体缺字形时回退：\mathcal 小写回退斜体）。\mathrm 改为正体输出。
  · 堆叠标注：\overset \underset \stackrel；边框 \boxed；占位 \phantom（含 hphantom/vphantom）；
    手动定界符 \big \Big \bigg \Bigg 及 l/r/m 变体；颜色 \textcolor{red}{…} / \color{red} …（常用颜色名或 #RRGGBB）。
  · 多行：\substack{a\\b}；环境 gather/gather*（居中）、multline/multline*（首左末右中间居中）、split、eqnarray/eqnarray*；
    \tag/\notag/\nonumber 先做吞掉处理（编号留给后续版本）。
  · 前端命令白名单同步；引擎新增 tests/features_test.rs（9 项）。

1.6.0 更新要点（公共内核 + 宿主适配层 + 公式元数据规范）
  · 公式元数据规范 formula:v1:<base64(JSON{latex,fontSize,display})> 抽为宿主无关的公共实现
    wps/addon/core/formula-meta.js（WPS 加载项、CLI 与未来 Word/WordCraft 外壳共用同一格式）。
  · 新增宿主适配层 wps/addon/core/host-api.js：编辑器只通过适配器契约操作文档（插入/替换/读选区/字体字号/基线），
    宿主探测：WPS（已实现）、Word（Office.js，预留）、WordCraft（预留）、mock（本地模拟）；
    接入新宿主的步骤见 docs/host-adapter.md。
  · 本版功能与 1.5.19 一致，无用户可见变化（架构重构）。

1.5.19 更新要点（已是最新版本时按钮禁用与状态显示修正）
  · 已是最新版本（当前 = 最新）时：面板/管理页「立即更新」按钮禁用（灰色），不再因旧更新包残留显示「已校验」；
    残留的「安装失败」错误不再作为主状态显示（改为「已是最新版本」），底部也不提示手动运行安装包。
  · 服务端：已是最新版本时 /update/status 的 downloaded 恒为 false；此时点「立即更新」不再进入安装失败状态，
    而是回到空闲并提示「当前已是最新版本，无需更新」。

1.5.18 更新要点（受限环境在线更新自动改走 Windows 任务计划）
  · 若服务运行在受限/沙箱环境（服务由受限 shell 启动并驻留），服务直接派生的安装器会被系统以退出码 5 终止；
    本版改为自动经 Windows 任务计划服务（COM，不派生子进程）在正常用户会话里运行同一个安装器（--silent），
    由任务计划拉起的安装器能正常停旧服务、覆盖文件并启动正常环境的新服务，面板显示
    「检测到受限环境，已改由系统任务计划在正常环境启动安装器，正在安装…」。
  · 提示逻辑同 1.5.14：失败时只显示本次日志；只有任务计划方式也失败才提示手动运行 updates\MathCraft-Setup-1.5.18.exe --silent。

1.5.17 更新要点（空版本：仅版本号 +1，用于验证在线更新）
  · 本版无功能改动（与 1.5.16 相同，仅版本号 1.5.16→1.5.17），用于从 1.5.16 再走一遍在线更新：
    面板「立即检查」→「下载更新」（进度条）→「立即更新」（安装进度 / 安装器）→ 服务重启 → 面板显示 v1.5.17。
  · 若安装失败仍按面板提示手动运行 updates\MathCraft-Setup-1.5.17.exe --silent 即可，
    日志见 updates\install.log / install-raw.log（1.5.14 起失败提示只取本次日志）。

1.5.16 更新要点（空版本：仅版本号 +1，用于验证在线更新）
  · 本版无功能改动（与 1.5.15 相同，仅版本号 1.5.15→1.5.16），用于从 1.5.15 再走一遍在线更新：
    面板「立即检查」→「下载更新」（进度条）→「立即更新」（安装进度 / 安装器）→ 服务重启 → 面板显示 v1.5.16。
  · 若安装失败仍按面板提示手动运行 updates\MathCraft-Setup-1.5.16.exe --silent 即可，
    日志见 updates\install.log / install-raw.log（1.5.14 起失败提示只取本次日志）。

1.5.15 更新要点（空版本：仅版本号 +1，用于验证在线更新）
  · 本版无功能改动（与 1.5.14 相同，仅版本号 1.5.14→1.5.15），用于从 1.5.14 再走一遍在线更新：
    面板「立即检查」→「下载更新」（进度条）→「立即更新」（安装进度 / 安装器）→ 服务重启 → 面板显示 v1.5.15。
  · 若安装失败仍按面板提示手动运行 updates\MathCraft-Setup-1.5.15.exe --silent 即可，
    日志见 updates\install.log / install-raw.log（本版起失败提示只取本次日志）。

1.5.14 更新要点（安装失败提示只取本次日志，不再误引上次 install.log 旧内容）
  · 服务启动安装器前记录 install.log / install-raw.log 的字节偏移；安装器提前退出时只取本次新增部分。
  · 本次安装器启动阶段即退出、没写 install.log 时，提示不再显示上一次安装的旧日志，而是明确写：
    「本次安装器未写入 install.log（启动阶段即退出，未进入安装流程），install-raw.log 本次仅有 HH:MM:SS 的
    启动分隔行（无 stdout/stderr 输出）；上次 install.log 写入于 HH:MM:SS」。
  · install-raw.log 分隔行附本地时间：===== [时间戳 | HH:MM:SS] 服务启动安装器：…；本次有日志时显示
    「本次安装器日志：…」。

1.5.13 更新要点（空版本：仅版本号 +1，用于验证在线更新）
  · 本版无功能改动（与 1.5.12 相同，仅版本号 1.5.12→1.5.13），用于从 1.5.10 / 1.5.11 / 1.5.12 走一遍在线更新：
    面板「立即检查」→「下载更新」（进度条）→「立即更新」（安装进度 / 安装器）→ 服务重启 → 面板显示 v1.5.13。
  · 1.5.12 起检查更新遇 GitHub API 403 限流会自动走网页/Atom 兜底；若安装失败仍按面板提示手动运行
    updates\MathCraft-Setup-1.5.13.exe --silent 即可，日志见 updates\install.log / install-raw.log。

1.5.12 更新要点（检查更新遇 GitHub API 403 限流的兜底与显示修正）
  · 非 API 兜底：API 限流/失败时自动改走 ① 网页 releases/latest 302 跳转（读 /releases/tag/vX 得版本）
    ② releases.atom 首页 entry；成功后照常显示「发现新版本」，资产按固定 Release URL 拼接，校验仍走 SHA256SUMS.txt。
  · 403 消息读取 X-RateLimit-Reset：显示「约 N 秒后恢复」；/update/status 新增 errorKind（check/download/install/config）
    与 rateLimitReset。
  · 管理页/任务窗格：检查失败不再显示「已是最新版本」——标题「检查失败 · 上次成功 HH:MM:SS，最新 vX（缓存）」、
    最新版本标（缓存）、状态「检查失败」、消息附「预计 HH:MM:SS 恢复」；只有 errorKind=install 才提示
    「上次更新未完成…手动运行 updates 安装包」，check/download 分别提示稍后重试/重试下载；检查失败或无新版本时
    明确禁用下载/更新/跳过，禁用主按钮改为灰色。
  · doctor【更新状态】按 errorKind 区分提示（检查失败不再提示手动装），并显示限流预计恢复时间。

1.5.11 更新要点（空版本：仅版本号 +1，用于验证在线更新链路）
  · 本版无功能改动（与 1.5.10 相同，仅版本号 1.5.10→1.5.11），用于另一台电脑从 1.5.10 走一遍在线更新：
    面板「检查更新」→「下载更新」（进度条）→「立即更新」（安装进度 / 安装器）→ 服务重启 → 面板显示 v1.5.11。
  · 若所在环境限制服务派生子进程（安装器秒退、退出码 5），1.5.10 起面板会直接报「安装失败…退出码 5…」
    并给出手动运行 updates\MathCraft-Setup-1.5.11.exe --silent 的命令；照做即可完成升级，
    过程记录见 updates\install.log / install-raw.log 与 service.log。

1.5.10 更新要点（更新安装失败兜底：不再卡在「正在安装 0%」；安装日志 install.log）
  · 安装日志：安装器把启动参数/pid、停止旧服务、进度端口、释放文件、publish.xml、启动服务、退出等阶段
    写入 %LOCALAPPDATA%\MathCraft\updates\install.log（带时间戳）；服务把安装器 stdout/stderr 追加到
    updates\install-raw.log（含启动分隔行），早期退出/崩溃不再完全无记录。
  · 失败兜底：服务监视安装器子进程——若安装器提前退出而旧服务仍在运行（正常成功时安装器会先结束旧服务），
    约 0.2 秒内把状态置为 error，消息含退出码、运行时长、日志尾部与手动安装命令
    （"…\updates\MathCraft-Setup-<版本>.exe" --silent，或双击该安装包）；45 秒仍未接管也会置 error。
    面板显示「出错」、进度条隐藏、按钮恢复可点；可再点「立即更新」重试，或按提示手动安装。
  · /update/status 新增 statusAt（最近状态变化时间）与 installerPid；doctor 新增【更新状态】段：
    status=error 显示错误信息；installing 超过 25 秒提示「安装器可能已退出」并给出手动运行路径。
  · 若更新仍停在或报「安装失败：…退出码 5…」：这是服务所在环境限制了它派生子进程（安装器在启动阶段即被终止，
    连 main 都没进）；请按提示手动运行 updates 文件夹里的 MathCraft-Setup-<版本>.exe --silent（或双击），
    2~4 秒即可装好，装完更新面板自动恢复。正常开机自启的服务不受影响。

1.5.9 更新要点（文档公式基线自检 + fix-baseline 补齐统计 + 第三方生成器约定）
  · mathcraft-cli doctor --docx 文件.docx：除服务/WPS 加载诊断外，新增【公式基线】检查——列出
    「行间公式缺 w:position / position 为正」的旧公式或第三方生成的公式（最多 5 条样例），并提示运行
    mathcraft-cli fix-baseline 修复（行内缺 position 只提示，不算错）。
  · mathcraft-cli list --docx 文件.docx：每个公式新增 positionOk（行间须有负值 position；行内无 position 视为可接受，
    正值算错），末尾新增 baseline 汇总 {ok, needsFix, displayTotal/displayMissing/displayPositive, inlineTotal/inlineMissing/inlinePositive}。
  · mathcraft-cli fix-baseline 输出新增 displayPositionAdded / inlinePositionAdded（原先没有 position 或为 0、本次补齐的
    行间/行内公式数）与 message 一行中文摘要，便于升级后核对「补齐位置的行间公式 N 条」。
  · 给第三方生成器 / 校验脚本的约定（见第五节末尾）：行间与行内都按 render 返回的 positionHalfPt 写 run 级
    w:position（负值）；校验规则为「行内应有 w:position（--no-baseline 例外），行间应有负值 position（旧版文档可无）」。

1.5.8 更新要点（下载/安装进度显示：不用猜是不是卡住了）
  · 下载更新：服务端流式下载并回报已下字节/总字节（Content-Length）；更新面板显示进度条和
    「下载进度 42% · 2.3 MB / 5.4 MB」。下载是阻塞式请求，面板期间并行轮询状态（约 0.8 秒/次）。
  · 安装更新：旧服务退出后，安装器临时接管 127.0.0.1:8799 的 /update/status 回报 5 个步骤与百分比
    （释放文件 i/N、写入配置、注册自启、启动服务）；面板显示「安装进度 68% · 正在释放程序文件（18/33）…（步骤 2/5）」。
    启动新服务前释放端口；新服务起来后自动显示新版本并提示「已更新到 vX」，进度条自动隐藏。
  · 下载/安装期间服务短暂重启/被接管属正常：前端静默重试（约 0.7 秒），不弹「服务不可用」、不显示离线条。
  · /update/status 新增字段：downloadBytes、downloadTotal、downloadPercent、installPercent、installPhase、installStep、installTotalSteps。

1.5.8 更新要点（行间公式基线补偿：同段手写编号/文字与公式基线对齐）
  · 行间公式与行内一样按 belowBaselinePt 给公式图片所在 run 写负值 w:position（图片视觉位置不变，
    段落基线升到公式数学基线）：同段右侧手写的 (1) 与公式基线对齐，不再掉到公式下沿。
  · CLI insert/replace --display、fix-baseline、--no-baseline 与任务窗格行间插入/确定/基线开关全部同步；
    旧文档可用 mathcraft-cli fix-baseline --docx in.docx --out out.docx（或重新单击公式→确定）刷新。
  · 注意：1.5.8 起行间公式 run 也带 w:position（负值），自定义校验若要求「行间不得有 position」需按
    公式基线深度核对；行内数值与排版不变。

1.5.8 更新要点（清理历史遗留 pendingInstall：直接覆盖装新版后不再残留「等待退出 WPS 后安装」）
  · 旧版「等待退出 WPS 后安装」若因残留进程卡住，用户直接下载新版 Setup 覆盖安装后，update.json 里的
    pendingInstall 可能仍为 true；现在服务启动/轮询发现当前已无更新可装时自动清除该标记，状态接口也只在
    确有新版本可装时才返回 pendingInstall=true，避免以后新版本发布时被误当已确认而自动安装。

1.5.8 更新要点（更新面板：待安装状态下可再次点「立即更新」；自动清理阻塞安装的无窗口残留）
  · 修复：之前点「立即更新」时 WPS 还开着会进入「等待退出 WPS 后安装」，但「立即更新」按钮被永久禁用；
    若 WPS 退出后仍有残留 wps.exe（或用户重开了 WPS），自动安装不会触发，也无法再点，只能手工清理。
    现在待安装状态下「立即更新」保持可点：WPS 已退出会立即安装；仍在运行则重新计划并刷新提示。
  · 服务端：后台更新线程在 pendingInstall 且仍有 WPS 进程时，按「清理残留」同一规则自动结束无窗口旧 wps.exe
    （有窗口的 WPS 永不自动动），清完即自动安装；提示文案会说明有窗口/无窗口残留数量与下一步操作。
  · 不变：有可见窗口的 WPS 绝不自动关闭；安装前仍需用户保存并退出 WPS。

1.5.8 更新要点（加载与诊断：一键清理无窗口 WPS 残留进程）
  · 管理界面「加载与诊断」卡片新增「清理残留」按钮（有疑似残留时可点，弹窗确认后执行）；只结束没有可见窗口、
    启动较久的 wps.exe 残留（无可见 WPS 时要求启动 ≥30 秒；有可见 WPS 时只清比最新可见实例早 >60 秒的旧实例），
    绝不关闭有窗口的 WPS，也不删除文档；清理后自动刷新进程状态。
  · 服务端新增 POST /diag/kill-residual（要求 X-MathCraft-Action: confirm 头，防跨站误触），用 Win32 TerminateProcess
    直接结束，不派生子进程；service.log 记 `[diag] 清理残留 WPS 进程：结束 [...]…`。
  · 加载提示文案补充「可在管理界面「加载与诊断」点「清理残留」」；新增服务单测 2 项（共 12 项）。

1.5.8 更新要点（修正 \binom/矩阵伸缩括号的横向定位：括号不再偏右贴边、左右对称）
  · 引擎 engine/src/layout.rs 的 stretchy_delim 之前用「墨迹宽度 + 0.04em」当括号 advance，未计字形左右侧留白，
    导致 \binom 与矩阵（pmatrix 等）的左括号离内容远、右括号贴边（甚至挤到图边），模板面板的二项式图标也偏右不对称。
  · 现改用字形实际 advance（与 \left...\right 的 layout_delim 同口径，并保留墨迹宽度兜底）；\binom{n}{k}、
    pmatrix 等左右边距对称（CLI 12pt 实测：\binom{n}{k} 左右 50/50px、pmatrix 64/64px；二项式图标 34px 像素 L9/R10）。
  · 公式的上下标、分式、基线数值不变；新增引擎单测 stretchy_delim_advance_uses_glyph_advance。

1.5.8 更新要点（CLI 写入的公式图片补齐 pic:cNvPr 的 descr/title）
  · mathcraft-cli insert / replace 生成的 drawing 中，pic:cNvPr 现同时写 descr/title（与 wp:docPr 一致，四处同一份
    formula:v1 alt）；此前 1.3.0–1.5.1 的 CLI 只写 wp:docPr 的 descr/title，cNvPr 只有 name="formula.png"。
  · 影响：WPS 编辑器插入的公式（WPS 自己写四处）经 CLI replace 重建 run 后会丢 cNvPr 的 descr/title；
    对要求「四处 alt 一致」的校验（如 tex-mathcraft verify）现可直接通过，无需放宽。WPS InlineShape 读取仍只依赖 wp:docPr。
  · 渲染/基线/上下标数值与 1.5.1 完全相同；已被 1.5.1 replace 过的稿件再跑一次 replace（或补 cNvPr）即可恢复四处一致。

1.5.8 更新要点（修复普通上下标垂直位置：下标不再沉到基线下、上标不再悬空）
  · 修正引擎 engine/src/layout.rs 普通侧上下标的垂直定位：旧实现把上下标强制夹在 base 包围盒之外
    （另加 0.08em 间隙），导致下标整枚掉到基线以下、上标整枚悬在字母顶之上，行内公式还会把正文行高顶高；
    现按 OpenType MATH / TeX 规则允许上下标与 base 垂直重叠，使用字体的 SuperscriptShiftUp(Cramped)、
    SuperscriptBaselineDropMax、SuperscriptBottomMin、SubscriptShiftDown、SubscriptBaselineDropMin、
    SubscriptTopMax 常量。
  · 实测 12pt：C_1 下标底由基线下方 6.54pt 回到 2.96pt（belowBaselinePt 7.33→3.50，height 16.29→12.46），
    行内图片 w:position 由 -14 回到 -6；C^1 高度 16.29→12.33；A_{ij} / p_i / \sum_{i=1}^n / \lim_{x\to0}
    同步修正；8/12/18/24pt 等比一致。
  · 已有文档里的公式：保存后重新单击公式并点「确定」即可按新排版刷新（行内图片的 w:position 也会重算）；
    批量处理可用 mathcraft-cli replace / fix-baseline。
  · 新增回归测试 tools/script_metrics_test.mjs。

1.5.8 更新要点（桌面管理端：托盘 + 管理界面 + 桌面快捷方式）
  · 新增托盘程序 mathcraft-tray.exe（随登录自启，纯 Win32、无额外运行库）：
    - 双击托盘图标或桌面/开始菜单「MathCraft」快捷方式 → 打开管理界面；
    - 右键菜单：打开管理界面 / 打开公式编辑器（独立预览）/ 检查更新… / 诊断与日志 /
      打开安装目录 / 退出托盘（服务继续运行）。
  · 新增管理界面 manage.html（风格参考现代设置页：顶部应用信息 + 分组卡片）：
    - 更新：当前/最新版本、更新状态、自动检查/自动下载/自动安装开关、立即检查/下载/更新、
      跳过/恢复跳过、查看 Release 说明；
    - 常规：行内公式基线对齐开关；新建公式跟随段落字号说明；
    - 欢迎页：重新打开 WPS 插入/编辑公式的操作速览；
    - 反馈与诊断：查看/复制诊断摘要、一键导出诊断包（/diag/zip 生成 zip 下载）；
    - 加载与诊断：加载项状态（loaded/timeout 等）、WPS 进程/残留/ribbon 请求时间、本地服务状态；
    - 文件位置：设置文件、日志、安装目录路径可一键复制；
    - 卸载：页内确认后调用卸载程序（清理程序、加载项、快捷方式、托盘与服务）。
  · 托盘/管理窗口承载方式：优先用系统 Edge 的 --app 应用窗口（无地址栏独立窗口，
    Chromium/WebView2 同款渲染）；找不到 Edge 时回退默认浏览器打开。
  · 安装器：创建桌面「MathCraft.lnk」与开始菜单「MathCraft」快捷方式（指向
    mathcraft-tray.exe --manage，图标为 addon\images\mathcraft.ico），注册托盘自启
    HKCU Run\MathCraftTray；卸载时删除快捷方式、托盘自启与托盘进程；更新/卸载前先结束托盘。
  · 服务端：新增 GET /diag/zip（调用 mathcraft-cli doctor --zip 返回诊断包附件）；
    POST /sys/uninstall（管理页卸载按钮，要求请求头 X-MathCraft-Action: confirm 防跨站误触）。
  · 局限：管理页里的「打开公式编辑器」是独立预览窗口（可编辑/预览/复制 LaTeX），不能直接写回
    WPS 文档；写回文档仍走 WPS 任务窗格。管理窗口基于 Edge --app 窗口，非内嵌 WebView2 控件。

1.4.5 更新要点（修复「WPS 里 MathCraft 选项卡偶发不显示」的可观测与自救，P0）
  · 背景：WPS 的 Web 加载项是异步挂载的；若机器上残留旧的 wps.exe（尤其无窗口进程）时
    再启动新实例，WPS 可能没有拉取/挂上 MathCraft 选项卡，且全程静默。
  · 服务新增 addon 请求日志：对 /ribbon.xml、/taskpane.html、/editor/* 等静态资源的 GET
    逐条写入 service.log（时间、方法、路径、状态码、UA），并后台枚举 wps.exe 进程
    （PID、启动时间、是否有窗口），识别距最新实例 60 秒以上的无窗口残留进程。
  · 加载状态判定：WPS 已运行超过 15 秒仍没收到 ribbon.xml 请求（或检测到无窗口残留）时，
    给出可操作提示「完全退出所有 WPS 进程（任务管理器确认无 wps.exe）后重新打开文档」；
    服务后台巡检会把进程变化/未加载判定写入 service.log，并在判定未加载时尝试弹 Windows
    系统气泡通知（通知图标脚本，失败只记日志，不影响使用）。
  · /update/status 增加 wpsProcessCount、wpsVisibleCount、wpsResidualCount、lastRibbonRequestAt、
    lastAddonRequestAt、addonRequestCount、addonState、addonLoadedHint、serviceStartedAt；
    新增 GET /diag 返回完整诊断 JSON（含最近 30 条 addon 请求、进程列表、publish.xml 与
    authaddin.json 检查结果）。更新面板在 hint 非空时显示黄色提示条。
  · 新增 mathcraft-cli doctor [--zip [FILE]]：一次给出人话结论（服务/端口、WPS 进程与残留、
    最近 ribbon 请求、publish.xml、authaddin.json、日志尾），--zip 可同时导出诊断包
    （summary.txt、diag.json、service.log、update.json、publish.xml、authaddin.json、
    wps_tasklist.txt、meta.json），反馈问题时一键带上。
  · 更新面板新增「诊断」按钮：显示诊断摘要（版本、加载状态、进程、请求、注册/信任）
    并支持「复制诊断信息」。
  · 新增 mathcraft-cli pane [--dry-run]：不依赖功能区，用默认浏览器打开独立公式编辑器页
    （预览/复制 LaTeX；不连接 WPS 文档，写回文档仍需任务窗格）。服务未启动时会自动拉起。
  · 安装完成提示与「计划更新」提示会显示检测到的 wps.exe 进程数量，提醒完全退出 WPS
    后新加载项/更新才生效。
  · 局限：未做常驻托盘图标；独立浏览器页不能写回 WPS 文档；本地 jsaddon / 极简启动器
    方向留待后续验证评估。

1.4.4 更新要点
  · 新建公式默认「跟随段落字号」：任务窗格字号旁新增「跟随」按钮（默认开启，显示为高亮）。
    光标放在正文里（如 14pt 的文字后）或选中文字后，窗格字号自动变成该处字号，此时点「确定」
    插入的公式就按这个字号渲染——图片宽高、PNG DPI、alt 里的 fontSize 与行内基线偏移
    w:position 全部按该字号计算，与正文基线对齐。支持 10.5pt 五号等带小数的字号。
    光标移到 12pt 文字后，窗格字号会自动跟回 12pt；空段落按文档默认字号（如五号 10.5pt）。
  · 手动指定：点 A−/A+ 会退出跟随（「跟随」按钮不再高亮），以手动字号插入；点「跟随」
    或「清空」/「取消」恢复跟随。单击已有公式载入时保持它自己的字号不变（不会自动改），
    需要按所在段落字号重设时点一下「跟随」再「确定」即可。
  · 说明：只影响之后新插入/替换写入的公式；在 WPS 里事后选中段落改字号，已插入的公式
    图片不会自动缩放（图片对象不随 WPS 字号变化），需要重新单击公式、点「跟随」或手动
    A−/A+ 调好后再点「确定」替换。公式类型仍分「行内 / 行间」，行间公式不做基线偏移。

1.4.3 更新要点
  · 修正 CLI fix-baseline 的统计口径（输出文件内容与修复效果不变）：公式图片 run 的 w:position 本来就
    正确时不再重写该 run，也不计入 formulaRunsFixed / removedPositions；formulaRunsFixed 只计实际补写
    或改正了 w:position 的公式 run，removedPositions 只计真正被删除的旧 w:position 标签。
    （由用户复验 mc_accept.docx 时发现的统计疑点修正：旧版对本来就 -10 的公式 run 先删后写同值，
    导致 formulaRunsFixed=0 而 removedPositions 多算 1。）
  · 其余功能同 1.4.2：行内公式只对插图单字符范围设 Font.Position（带扩散检测与自动回滚）、
    更新面板「行内公式基线对齐」开关（baselineAlign）、fix-baseline / --no-baseline。

1.4.2 更新要点
  · 修复 1.4.1 及更早版本在 WPS 里插入行内公式时把「字符位置」误设到整篇正文与段落标记的问题：
    旧写法（对图片 Range/Selection 设 Font.Position）在部分 WPS 环境会把所有正文文字一起下沉
    （保存后每个文字 run 与段落标记都带 w:position，如 -10），且不随删除公式消失。现在编辑器只对
    「公式图片所在的那一个字符」设置基线偏移，并在设置前后校验相邻正文文字的字符位置；一旦发现
    被 WPS 扩散到正文，立即把字符位置回滚为 0 并放弃本次下移（公式略高、正文不受损）。
    · 仍用 run 级 w:position 实现下移：分式/根号等有基线以下内容，单靠 PNG 透明底边无法让它们在
      正文基线以下正确显示；直接写 OOXML 的 w:position（mathcraft-cli 一直如此）经实测 WPS 识别正确。
  · 新增「行内公式基线对齐」开关：任务窗格右上角「更新」面板底部，默认开；异常环境可关闭，
    关闭后新公式不再写 w:position（底部可能略高），不影响正文；设置存 update.json 的 baselineAlign。
  · 新增修复命令（救回被旧版污染的文档）：
      mathcraft-cli fix-baseline --docx IN.docx --out OUT.docx（或 --in-place）
    自动删除正文文字 run 与段落标记（w:pPr/w:rPr）上被误写的 w:position，并按公式实际深度重写
    每个 MathCraft 公式 run 的 w:position（行间公式清掉）。也可在 WPS 里手动清：Ctrl+A →
    右键「字体」→「字符间距」→ 位置选「标准」→ 确定（已有公式保存后需再单击公式点一次确定）。
  · mathcraft-cli insert/replace 新增 --no-baseline（不写 w:position）；修复空关系文件
    （自闭合 <Relationships/>）时追加关系产生非法 XML 的问题。
  · 1.4.1 的内置 HTTPS 更新联网（直连 → 环境代理 → 系统代理）、窄窗格版本徽标等全部保留。

1.4.1 更新要点
  · 修复升级到 1.4.0 后点「更新 / 立即检查」报「网络请求失败（curl 退出码 Some(5)）」、状态一直是
    「最新 —」的问题：更新检查与下载不再调用外部 curl.exe，改为程序内置的 HTTPS 客户端，
    并按顺序尝试 直连 → 环境代理（HTTPS_PROXY / ALL_PROXY 等环境变量）→ 系统代理
    （Windows「Internet 选项」里的代理设置），任一方式能连通即成功；不再受 PATH、curl 配置、
    宿主终端代理环境的影响
  · 报错更清楚：全部方式都失败时，面板会列出每种方式各自的原因（例如直连超时、某代理连不上、
    环境代理变量无法解析）；完整细节同时写入 service.log 便于排查
  · 修复任务窗格较窄时标题被截成「公式编辑器 · MathCraft …」看不到版本号：版本徽标不再被省略
    （窄窗格下仍显示 v1.4.1）；鼠标悬停在标题上可看到完整标题
  · 1.4.0 的自动更新（检查/下载/安装开关）、CLI update、多标签写回修复、系统卸载入口等全部保留
  · 提醒：1.3.3 及更早版本没有自动更新功能，需先手动安装一次 1.4.1；之后即可自动/一键更新

1.4.0 更新要点
  · 新增自动更新（任务窗格右上角「更新」按钮）：
    - 自动检查更新：启动后与每 24 小时查询 GitHub 最新 Release（默认开，可关）
    - 自动下载更新包：后台下载并校验 SHA-256（默认关，可单独开启；关闭时只提示有新版）
    - 自动安装更新：仅在已下载且 WPS 完全退出时执行（默认关，不会强关 WPS）
    - 也可手动「立即检查 / 下载更新 / 立即更新 / 跳过此版本 / 恢复跳过」
  · 点「立即更新」时若 WPS 正在运行：会记下待安装，保存文档并完全退出 WPS 后自动安装；
    重开 WPS 即新版本。WPS 未运行时立即静默覆盖安装并重启服务
  · 新增 CLI：mathcraft-cli update [--check|--download|--install|--auto-check/--auto-download/--auto-install on|off|--skip VER|--clear-skip]
  · 更新包从 GitHub Release 下载，核对 SHA256SUMS.txt（缺校验信息则拒绝安装）；设置保存在
    %LOCALAPPDATA%\MathCraft\update.json，下载的安装包在 updates\ 目录
  · 提醒：1.3.3 及更早版本没有自动更新功能，需先手动安装一次 1.4.0；之后即可自动/一键更新
    （1.4.1 起更新联网改为内置 HTTPS 客户端，不再依赖系统 curl）

1.3.3 更新要点
  · 新增系统卸载入口：Windows「设置 → 应用 → 已安装的应用」中出现「MathCraft 公式编辑器」，
    可直接点卸载（当前用户级，无需管理员）；卸载会停服务、删开机自启、清 publish.xml 条目、删安装目录
  · 安装目录里的 卸载MathCraft.cmd 与 MathCraft-Setup-1.5.8.exe --uninstall 仍可用
  · 升级安装时自动清理安装目录里旧版本安装器副本（MathCraft-Setup-1.x.exe），不再越攒越多

1.3.2 更新要点
  · 修复同一 WPS 窗口开多个文档标签时「任务窗格跟着当前文档、点确定却写进另一个文档」：
    读写时实时取当前活动文档（ActiveDocument），不再缓存旧文档；AddPicture 必须带当前选区 Range，
    失败时直接报错，不再退回「无 Range」插入（避免插到错文档或文档开头）
  · 正在编辑的公式与当前活动文档不一致时拒绝写入并提示（可切回原文档，或点清空后在新文档插入）；
    活动文档被关闭/为空时提示「当前没有活动的 WPS 文档」，不再是空对象报错
  · 安装完成提示与使用说明补充：首次信任后若功能区还没出现 MathCraft 选项卡，
    完全退出 WPS 再重开一次即可

1.3.1 更新要点
  · mathcraft-cli 支持表格：新增 --cell 行,列（从 1 起，顶层表格）定位到单元格，
    行内公式插到单元格末尾，行间公式在单元格内另起居中段
  · --after "文字" 也能命中表格单元格里的文字（行间在单元格内另起段，不再产生非法嵌套段落）
  · list 输出增加 inTable / row / col 字段；replace 本来就支持表格内公式，可用 index 或 match

1.3.0 更新要点
  · 新增无窗口命令行 mathcraft-cli（装在 %LOCALAPPDATA%\MathCraft\mathcraft-cli.exe）：
    不启动 WPS/任务窗格，直接改 .docx 插入或替换公式，给 agent/脚本调用
  · 写入的公式带 alt(formula:v1:…) 与行内基线 w:position，之后在 WPS MathCraft 窗格里
    单击公式仍可继续编辑
  · 支持无序/有序：list / insert（行内、行间居中另起段、按文字锚点、按段落序号）/ replace
    （按公式序号或旧 LaTeX 匹配）/ render（仅导出 PNG）

1.2.1 更新要点
  · 行内公式与正文基线对齐：写回时按公式基线以下高度（belowBaselinePt）给图片所在字符设置
    Font.Position（负值下移、取整磅），行内公式不再整体偏高；行间公式不变
  · 旧文档里已插入的公式请单击它后点一次「确定」即可刷新为对齐版本（新插入/替换自动生效）

1.2.0 更新要点
  · 软件更名为 MathCraft：安装目录 %LOCALAPPDATA%\MathCraft、本地服务 mathcraft-service.exe、
    开机自启项 MathCraftService、WPS 加载项 MathCraftWps、安装包 MathCraft-Setup-1.5.8.exe
  · WPS 功能区选项卡更名为【MathCraft】，任务窗格标题显示「公式编辑器 · MathCraft v1.2.0」
  · 安装时自动迁移旧版：停用并清理旧版残留（旧开机自启项、旧安装目录、旧 publish.xml 条目），
    无需先手动卸载
  · 其余界面与公式能力同 1.1.1

1.1.1 更新要点
  · 功能区「插入/编辑公式」补齐 WPS 标准大图标（图标 + 文字 + 分组名「公式编辑器」）
  · 修复「MathCraft」选项卡比其它选项卡高约 8px：WPS 对第三方加载项选项卡固定预留分组名行，
    安装时自动开启 WPS 文字「显示功能区分组名」，各选项卡高度即一致
    （此开关可在功能区空白处右键勾选/取消；取消后自定义选项卡会再次偏高，属 WPS 自身行为）
  · 安装器输出提示该设置；说明与安装包版本号同步 1.1.1

1.1.0 更新要点
  · 全新界面：卡片式布局、模板/符号分页面板、带点阵底纹的实时预览区
  · 空源码时给出 6 个示例（分式/根式/求根公式/求和/积分/矩阵），点一下即可填入
  · 源码有误时在预览区底部显示红色错误条（不再挤压编辑区），「确定」自动禁用
  · 写回 WPS 后保留源码与预览，不再立刻清空；新插入的公式自动选中
  · 交互细节：工具栏分组、按钮悬停/聚焦态、窄窗格自适应、写入中忙碌态

━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
一、安装
━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
1. 关闭正在运行的 WPS（托盘里也退出）。
2. 双击 MathCraft-Setup-<版本>.exe（无需联网、无需管理员权限）。
3. 看到「安装完成」后按回车退出。

安装到指定目录（1.8.5 起）：
  · 命令行：MathCraft-Setup-1.8.6.exe --silent --dir E:\_apps\MathCraft
    也支持 --dir=E:\_apps\MathCraft；相对路径按当前工作目录解析成绝对路径。
  · 路径非法（空、含 < > " | ? * 等字符、盘符根目录如 E:\）或不可写时，中文报错并以非 0 退出码结束。
  · 不带 --dir 时保持旧默认：全新安装装到 %LOCALAPPDATA%\MathCraft；
    已有安装则优先装回原目录（安装器自身位置 → 已登记 InstallLocation → 默认目录）。
  · 覆盖升级：直接运行新版安装包即可（同目录覆盖）；若用 --dir 装到与旧目录不同的位置，
    旧目录不会自动删除（会提示旧目录位置），确认新版本正常后可手动删除旧目录。
  · 自动更新：服务拉起 updates\MathCraft-Setup-<新版本>.exe 时带 --dir <当前安装目录>，新版本装回同一目录；
    按面板提示手动运行或双击 updates 里的安装包，也会按自身位置推断装回同一目录。

安装程序会做这些事：
  · 把加载项与本地服务装到安装目录（默认 %LOCALAPPDATA%\MathCraft；可用 --dir 指定）
  · 写入发布配置：%APPDATA%\kingsoft\wps\jsaddons\publish.xml（追加 MathCraftWps，不动其它加载项，原文件备份为 publish.xml.bak-mathcraft）
  · 注册当前用户开机自启（HKCU\...\Run 的 MathCraftService 与 MathCraftTray）
  · 立刻启动本地服务 http://127.0.0.1:8799（只监听本机，不上传网络）
  · 另外装好无窗口命令行 mathcraft-cli.exe（agent/脚本用，见第五节）

━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
二、首次载入 WPS
━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
1. 打开 WPS 文字（打开任意 .docx 即可）。
2. 第一次载入时 WPS 可能弹出：
   「加载项 MathCraftWps（位于 http://127.0.0.1:8799）曾多次加载，是否信任」
   → 点「确定 / 信任」（默认按钮就是「确定」，按 Enter 亦可）。
   若点完信任后功能区还没出现「MathCraft」选项卡，请完全退出 WPS 再重新打开一次
   （信任记录已写入 authaddin.json，之后打开文档无需再点）。
3. 功能区出现「MathCraft」选项卡 → 点「插入/编辑公式」→
   右侧出现「公式编辑器 · MathCraft」任务窗格。
4. 同一窗口开着多个文档标签时：任务窗格跟随当前活动文档；写回只会作用于当前活动文档。
   如果正在编辑的公式来自另一个文档，点「确定」会被拒绝并提示——切回原文档再点确定，
   或点「清空」后在新文档新建插入。

━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
三、使用方式（单击载入 · LaTeX 源码 + 实时预览）
━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
· 编辑已有公式：在文档里【单击】公式图片 → 任务窗格自动载入它的 LaTeX 源码 →
  改完点「确定」（或按 Ctrl+Enter）→ 原地替换；再按 Ctrl+S 保存文档。
  注意：WPS 桌面版双击内嵌图片会进入 WPS 自己的图片工具，无法触发本编辑器；
  请用【单击】，不要双击。
· 新建公式：在文档里把光标放到要插入的位置（或点窗格「清空」）→
  在「LaTeX 源码」框里输入或粘贴 LaTeX（如 \frac{a}{b} + \sqrt{x}）→
  「预览」实时显示渲染效果 → 确认无误点「确定」即插入到光标处
  （行内/行间由工具栏切换，字号 A−/A+ 调整，缩放 −/+ 调整预览大小）。
· 不熟 LaTeX 也能用：下方模板 9 类 / 符号 8 类面板，点图标即把对应代码片段
  插到源码光标处（如点分式→插入 \frac{}{}，光标自动落在分子里）。
  源码框是普通文本框：直接打字、方向键、退格、Ctrl+Z 撤销都是文本框原生行为。
· 源码有误时预览区显示红色提示（缺右花括号、命令拼错、\left 没有配对的
  \right 等），此时「确定」不可点，避免把半成品插进文档。
· 若选中的是整段文字（含多张公式），编辑器不会乱猜、不会覆盖当前内容；
  单击具体某一张公式即可切换。
· 确定写回后文档里的公式是图片（任务窗格写入的是 PNG；WPS 的 JS 接口不支持插入 SVG，
  也没有改写当前文档 OOXML 的接口），替代文字（descr/title）保存 `formula:v1:...`
  源码，与 WordCraft 版通用。需要 SVG 矢量请用第五节的 mathcraft-cli（默认即矢量）。

━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
四、卸载
━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
方式一（推荐）：Windows「设置 → 应用 → 已安装的应用」里找到「MathCraft 公式编辑器」→ 卸载。
  也可以在「控制面板 → 程序和功能」里找到它（当前用户安装，无需管理员）。
方式二：运行安装目录里的 卸载MathCraft.cmd（默认目录即 %LOCALAPPDATA%\MathCraft\卸载MathCraft.cmd；
  用 --dir 装到别处时在对应目录里，如 E:\_apps\MathCraft\卸载MathCraft.cmd）。
方式三：安装目录里的 MathCraft-Setup-<版本>.exe --uninstall（加 --silent 可静默卸载）。
  （想明确指定卸载哪个目录，也可加 --dir <安装目录>）
· 卸载按「--dir（如给出）→ 安装器自身位置 → 已登记 InstallLocation → 默认目录」定位真实安装目录，
  自定义目录不会再按 %LOCALAPPDATA% 找错；只删除确认含 MathCraft 程序文件的目录，盘符根/用户目录等一律拒绝。
· 卸载会：停止本地服务（8799）、删除开机自启项（MathCraftService / MathCraftTray）、删除快捷方式、
  从 publish.xml 移除 MathCraftWps、注销系统卸载入口、删除安装目录
  （原 publish.xml 备份仍在同目录 publish.xml.bak-mathcraft）。
  卸载后 WPS 下次打开不再加载 MathCraft，文档里已插入的公式图片保持不变。

━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
五、无窗口命令行 mathcraft-cli（给 agent / 自动化用）
━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
位置：<安装目录>\mathcraft-cli.exe（默认 %LOCALAPPDATA%\MathCraft\mathcraft-cli.exe，用 --dir 时在指定目录里；不用启动 WPS，也不开任务窗格）
它直接读写 .docx 文件：渲染公式 → 写 word/media/ → 改 document.xml 与关系文件；
写入 alt=`formula:v1:…` 和行内基线 w:position，之后在 WPS 里单击公式仍可用 MathCraft 窗格编辑。

· 默认写矢量（1.8.6 起）：insert / replace / redraw / retex / tex2formula 默认同时写入
  word/media/imageN.svg（a:blip 内 asvg:svgBlip 矢量）与同名 PNG 兜底；Word 2016+ 等支持 SVG 的
  阅读器按矢量显示，导出 PDF 不再被降采样，不认 SVG 的旧版/阅读器自动回退 PNG。
  --no-vector 只写 PNG（旧流程）；--vector 仍可用（兼容旧脚本，默认已开可省略）；
  render 行为不变：默认 PNG，加 --svg 才输出 SVG。redraw 不带 --no-vector 即可把已有 PNG 公式整篇换成矢量图。

· 查看文档里的公式：
    mathcraft-cli list --docx 文件.docx
    → JSON：{count, baseline, formulas:[{index, latex, fontSize, display, positionHalfPt, positionOk, paragraphIndex, inTable, row, col}]}
    baseline = {ok, needsFix, displayTotal, displayMissing, displayPositive, inlineTotal, inlineMissing, inlinePositive}
· 检查文档公式基线（旧稿/第三方生成器是否按 1.5.7 约定写了行间 position）：
    mathcraft-cli doctor --docx 文件.docx
    → 诊断末尾多一段【公式基线】：列出「行间缺 w:position / position 为正」的公式并提示跑 fix-baseline
· 插入行内公式（默认放到最后一段末尾）：
    mathcraft-cli insert --docx 输入.docx --out 输出.docx --latex "\frac{a}{b}"
· 在指定文字后面插入行内公式：
    mathcraft-cli insert --docx in.docx --out out.docx --latex "E=mc^2" --after "设函数"
· 在表格单元格里写公式（表格行列从 1 起；--cell 用于顶层表格）：
    mathcraft-cli insert --docx in.docx --out out.docx --cell 1,2 --latex "\pi r^2"            # 行内，单元格末尾
    mathcraft-cli insert --docx in.docx --out out.docx --cell 2,2 --latex "\frac{4}{3}\pi r^3" --display  # 行间，单元格内新起居中段
    mathcraft-cli insert --docx in.docx --out out.docx --after "S=" --latex "\pi r^2"        # 表格内文字后也支持
    · 表格内的公式同样能用 list 查看（inTable/row/col）和 replace 替换（--index 或 --match）。
· 插入行间公式（自动新建居中段落，放在指定段落之后 / 文末）：
    mathcraft-cli insert --docx in.docx --out out.docx --latex "\int_0^1 x^2\,dx=\frac{1}{3}" --display
    mathcraft-cli insert --docx in.docx --out out.docx --latex "..." --display --para 2
· 替换已有公式（按 list 里序号，或按旧 LaTeX 精确匹配）：
    mathcraft-cli replace --docx in.docx --out out.docx --index 1 --latex "\sqrt{ab}-2-1"
    mathcraft-cli replace --docx in.docx --out out.docx --match "\sqrt{ab}-2-1" --latex "\sqrt{ab}-2+1"
    可加 --size 12 / --display / --inline 覆盖字号或行内/行间
· 原地修改把 --out 输出.docx 换成 --in-place；单独出图 render 默认输出 PNG（加 --svg 才输出 SVG）：
    mathcraft-cli render --latex "x^2+y^2" --out f.png [--size 12] [--display]
    mathcraft-cli render --latex "x^2+y^2" --out f.svg --svg
· 成功输出一行 JSON；失败 stderr 报错并非 0 退出；--help 有完整说明。
· 修复基线残留（旧版/第三方稿）：mathcraft-cli fix-baseline --docx 输入.docx --out 输出.docx（或 --in-place）
    → 输出含 formulaRunsFixed / displayPositionAdded（补齐位置的行间公式数）/ inlinePositionAdded /
      formulaRunsCleared / textRunsCleaned / paragraphMarksCleaned / removedPositions / message。
· 给第三方生成器 / 校验脚本的约定（1.5.7 起）：
    - 写公式图片时，无论行内(--inline)还是行间(--display)，都按 render 返回的 positionHalfPt 给公式图片所在
      run 写 <w:rPr><w:position w:val="…"/></w:rPr>（负值；为 0 或缺省则不写）。行间写 position 是为了让同段
      右侧手写编号/文字与公式数学基线对齐（图片视觉位置不变，段落基线升到公式基线）；旧版（≤1.5.6）行间
      返回 0 不写，属于旧约定。
    - 校验建议：行内 = 必须有负值 position（用 --no-baseline 写入的除外，可提示不报错）；行间 = 允许无 position
      （旧版文档）或负值 position；行间 position 为正、或要求「行间不得有 position」的旧规则请改为按深度核对。
    - 核对工具：mathcraft-cli list 的 baseline 汇总 / positionOk，或 doctor --docx 的【公式基线】。
· 注意：只能改磁盘上的 .docx；若 WPS 正打开该文件，请先关闭或另存副本，改完再打开。
  表格内定位按单元格格子计数（合并单元格按实际格子算，不是 gridSpan 列号）。

━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
六、自动更新（任务窗格右上角「更新」）
━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
点任务窗格右上角「更新」打开更新面板（有新版时按钮上有小红点）：

· 三个开关（默认：自动检查=开；自动下载=关；自动安装=关）
  1) 自动检查更新：服务启动约 12 秒后查询一次，之后每 24 小时一次；
  2) 自动下载更新包：发现新版后在后台下载到 updates\ 并校验 SHA-256（有进度状态）；
  3) 自动安装更新：仅在「已下载且 WPS 完全退出」时静默安装；不会强关 WPS。
· 按钮：立即检查 / 下载更新 / 立即更新 / 跳过此版本 / 恢复跳过。
· 点「立即更新」时：
  - 若 WPS 正在运行：不会强关，改为「计划更新」——请保存文档并完全退出 WPS，
    退出后（服务每 4 秒检查一次）自动完成安装；重开 WPS 就是新版本；
  - 若 WPS 未运行：立即静默覆盖安装并重启服务。
· 更新来源：GitHub Release（yliu117056954101-sketch/MathCraft），下载后会核对该版本的
  SHA256SUMS.txt；缺少校验信息或校验失败会拒绝安装并报错。
· 行内公式基线对齐（更新面板底部开关，默认开）：开启时新插入的行内公式只在公式图片 run 上写
  w:position 做基线下移；若遇到异常排版可关闭，之后新公式不再下移（底部略高，正文不受影响）。
  设置存 update.json 的 baselineAlign，可随时再打开。
· 需要能访问 GitHub；若下载失败可稍后重试（设置与已下载文件保留在 update.json / updates\）。
· 联网方式（1.4.1 起）：不再调用外部 curl.exe，改用内置 HTTPS 客户端，按顺序尝试
  ① 直连（忽略一切代理设置）→ ② 环境代理（HTTPS_PROXY / ALL_PROXY 等环境变量）→
  ③ 系统代理（Windows「Internet 选项」里的代理设置）。任一方式通即可；
  单词「立即检查」失败时面板会列出每种方式的具体原因，完整记录在 service.log。
· 命令行：mathcraft-cli update 查看状态；update --check / --download / --install；
  update --auto-check on|off --auto-download on|off --auto-install on|off；
  update --skip 1.8.6 / --clear-skip。
· 从 1.3.3 及更早版本升级：旧版没有自动更新，需先手动装一次 1.8.6。

━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
七、常见问题
━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
· 任务窗格空白 / 按钮没反应：先彻底退出所有 WPS 进程（wps、wpscloudsvr、
  promecefpluginhost 等）再重开；确认浏览器访问
  http://127.0.0.1:8799/health 返回 {"ok":true,...}。
· 服务没起来：查看安装目录里的 service.log（默认 %LOCALAPPDATA%\MathCraft\service.log）；
  可直接运行安装目录里的 mathcraft-service.exe 后重试。
· 想把 MathCraft 装到别的盘/目录：用 1.8.5 起的安装器加 --dir，例如
  MathCraft-Setup-1.8.6.exe --silent --dir E:\_apps\MathCraft；之后的自动更新与卸载都会定位到这个目录。
· 为什么任务窗格插入的公式还是 PNG，不是 SVG？WPS 的 InlineShapes.AddPicture 不支持 SVG，
  加载项 JS 接口也改不了当前文档的 OOXML（无法写 asvg:svgBlip）；任务窗格保持 PNG 写入。
  mathcraft-cli 自 1.8.6 起默认写 SVG 矢量 + PNG 兜底（--no-vector 只写 PNG）。
· 「MathCraft」标签比别的标签略高：在功能区空白处右键 → 勾选「显示功能区分组名」即可对齐
  （安装器已自动开启；取消勾选后会出现高度差，这是 WPS 对加载项自定义选项卡的行为）。
· 同一 WPS 窗口开了多个文档：编辑器跟随当前活动文档；若提示「当前活动文档已切换」，
  说明正在编辑的公式在另一个标签页，切回该文档再点确定即可（或点清空后在新文档插入）。
· 首次信任后看不到 MathCraft 选项卡：完全退出 WPS（含后台进程）再打开一次即可。
· 「检查更新」失败：看面板里的失败原因（例如三条：直连 / 环境代理 / 系统代理各自为何失败），
  或查看安装目录（默认 %LOCALAPPDATA%\MathCraft）里 service.log 带 [update] 的最近几行；
  常见原因是这台机器只能经代理访问 GitHub——把代理配到 Windows「Internet 选项」或
  HTTPS_PROXY 环境变量后重启服务（或重开 WPS）再试即可。
· 任务窗格较窄时标题只显示「公式编辑器 v1.5.8」：鼠标悬停标题可看完整标题；版本徽标始终可见。
· 行内公式偏高/偏低，或旧版（≤1.4.1）把正文文字整体下沉了：
  - 被旧版污染的文档用 mathcraft-cli fix-baseline 一键清理（见 1.4.2 更新要点），或在 WPS 里
    Ctrl+A →「字体」→「字符间距」→ 位置「标准」清除；已有公式保存后重新单击→确定一次会按新规则写位置；
  - 新插入的公式若仍异常，可在「更新」面板底部关闭「行内公式基线对齐」开关（新公式不再写字符位置），
    并把 update/status 与 service.log 发给作者排查。
· 插进 14pt 段落的公式却还是 12pt：先看窗格字号旁「跟随」是否高亮；若此前点过 A−/A+，
  「跟随」会熄灭并显示手动字号——点「跟随」即按光标所在段落字号重设，再点「确定」。
  注意若在 WPS 里改完段落字号才想更新已有公式，需要重新单击公式并确认字号后再点「确定」。
· WPS 里偶发没有 MathCraft 选项卡（其它选项卡都在）：
  - 先完全退出所有 WPS 进程（任务管理器确认无 wps.exe；注意可能残留无窗口的旧进程），重开一次
    通常即恢复；
  - 运行 mathcraft-cli doctor 查看结论：若显示「WPS 已运行 N 秒但未收到 ribbon.xml 请求」或
    「无窗口残留进程」，按提示完全退出 WPS 后重开；附 --zip 可导出诊断包发作者；
  - 运行 mathcraft-cli pane 可绕过功能区打开独立编辑器（仅预览/排版，不能写回文档）；
  - 若服务本身未运行，见上一节「服务没起来」。
· 桌面「MathCraft」快捷方式或托盘图标：双击打开管理界面（更新/诊断/设置/卸载）；托盘右键可
  打开独立公式编辑器、检查更新、查看诊断与日志、打开安装目录；退出托盘不影响 WPS 加载项。
· 想让 agent/脚本不弹窗往 docx 写公式：用上面的 mathcraft-cli（不需要打开 WPS）。
· 升级/重装：退出 WPS 后重新运行新版安装包即可覆盖安装。
· 兼容性：实测于 WPS 文字个人版 12.1.0.30321（Win10 x64）；使用系统自带
  字体/图形库，全部离线运行。
