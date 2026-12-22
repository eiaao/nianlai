# 开发辅助工具

面向开发和验证，不随产品发布。G0 开头的是技术验证阶段留下的工具，仍可用于回归和压测。

## 发布与检查

- `release.ps1`：一条命令构建 Windows x64 便携版：`powershell -NoProfile -ExecutionPolicy Bypass -File tools\release.ps1`。默认版本来自 `src-tauri/Cargo.toml`，同步 `package.json`，输出 `release/nianlai-<版本>-windows-x64-portable.zip`、`nianlai-<版本>.sha256` 和 `build-info.json`；固定构建目标 `x86_64-pc-windows-msvc`，读取 Cargo 目标目录下 `x86_64-pc-windows-msvc/release/nianlai.exe` 并校验 PE x64 架构和打包哈希。`-Version 0.1.0-alpha.1` 指定版本，`-SkipBuild` 打包该目标目录中的已有程序，`-OutDir <目录>` 指定输出目录，`-AllowDirty` 允许未提交改动。指定新版本后需审查并提交清单和锁文件；跳过构建时需自行确认已有程序的版本，构建信息记录 `skip_build=true`、`source_commit=null`，其中 `git_commit` 仅表示打包时的工作区提交。ZIP 附带运行、WebView2、SmartScreen、数据目录和退出说明，不含安装包及签名。
- `check-i18n.mjs`：扫描源码里写死的中文，CI 会跑；确实不用翻译的行加 `// i18n:allow 原因`。
- `check-catalog.mjs <标签>`：核对一种语言的文案是否齐全、变量和复数对不对。
- `check_release_versions.py`：核对 `Cargo.toml`、`package.json`、`Cargo.lock` 的版本一致，且 Tauri 不单独设版本。
- `check_ps1_encoding.py`：已跟踪的 `*.ps1` 只要含非 ASCII 字符（如中文）就必须带 UTF-8 BOM，否则 Windows PowerShell 5.1 会按系统代码页读成乱码；新增脚本带中文时先加 BOM。
- `test-panel-key-repeat.mjs`：面板状态机回归（键位、收藏、删除撤销、修饰键提示等），`node tools/test-panel-key-repeat.mjs`。

## README 配图

- `readme-media.mjs`：重新生成 `docs/images/` 下的截图和演示 GIF。用真实生产组件（面板、设置、引导）配内存 IPC 替身和虚构演示数据（`readme-media/demoIpc.mjs`），在无头 Edge 里截图；GIF 逐帧截图后交给 ffmpeg 合成，需要 PATH 里有 `ffmpeg`。不碰系统剪贴板、按键和真实窗口。`node tools\readme-media.mjs [hero|favorites|preview|demoList|demoSearch|settings|guide …]`，不带参数全部重做；设 `README_LANG=en-US` 时出英文 README 用的图，放进 `docs/images/en/`。界面改版后跑一遍，再看一眼图是否需要换。

## 图标

- `release-notes.mjs` / `test-release-notes.mjs`：从 `release-notes/<版本>.md`（`## 通用`、`## Windows`、`## macOS` 三节）核对更新说明并生成发布附带的 `latest-windows.json` / `latest-macos.json`；`node tools/release-notes.mjs check --version X`，测试 `node tools/test-release-notes.mjs`。
- `update-feed-sample.json`：预览“新版本”界面用的示例版本文件（9.9.9）。设置环境变量 `NIANLAI_UPDATE_FEED=<这个文件的路径>` 再启动拈来，几秒后即可看到绿点、横幅、更新卡片、托盘项和系统通知；预览模式不写设置文件，也不会替换程序。
- `build_icons.py`：从 `src-tauri/icons/source/` 的 SVG 源重新生成全部程序图标（ico、png、Square*、StoreLogo、icns）和 `src-tauri/icons/tray/` 的托盘三态资源。只用 Python 标准库和本机 Edge（矢量档的光栅化）；16/24 手绘档逐像素转换，不经缩放；托盘 32 由 16 最近邻放大；ICO 固定为 16/24/32/48/256 五档。`python -X utf8 -I tools/build_icons.py [--output <目录>]`，默认输出 `src-tauri/icons`，自定义输出目录时仍只读取生产 `source/`，重复运行输出逐字节一致。
- `test_build_icons.py`：核对产物齐全、PNG/ICO/ICNS 结构、ICO 16/24 与手绘源逐像素一致、托盘 32 为 16 的 2 倍最近邻。`python -X utf8 -I tools/test_build_icons.py [目录]`。

## 焦点与粘贴

- `focus-probe`：焦点诊断小工具，实时显示前台窗口、焦点控件和插入符，并在屏幕上框出焦点控件。运行 `cargo run -p focus-probe`，加 `--once` 只看一次，加 `--json` 输出 JSON。
- `focus-matrix`：焦点验收矩阵的无人值守跑法（探路版）。默认只做只读空跑 `cargo run -p focus-matrix -- --dry-run`；真跑要加 `--real-input`，会接管键盘鼠标，用法和注意事项见 `tools/focus-matrix/README.md`。
- `g0_matrix_report.py`：焦点矩阵手工格子的日志汇总，按“目标程序 × 模式”统计粘贴结论、降级原因和可疑试验。运行 `python tools/g0_matrix_report.py --log <panel-log.jsonl> --out <报告.md>`。

## 内存

- `measure-memory.ps1`：统计应用及其 WebView2 子进程的内存合计。
- `measure-memory-overnight.ps1`：整夜每分钟采样样机进程树的内存，可以带重挂起开关（`-ResuspendMinutes`）启动样机，结束时切出本次日志并生成摘要；用法见脚本开头的说明。
- `measure-show-under-pressure.ps1`：测内存紧张时的呼出耗时。用自动循环反复隐藏、显示样机，显示前修剪工作集（`trim`）或用辅助进程占内存（`pressure`），输出每次显示的耗时；`-DryRun` 只打印计划。
- `g0-night-batch.ps1`：夜间无人值守批处理，按顺序重建样机、跑焦点矩阵（空跑 → 冒烟 → 全量）和内存基线（默认 8 小时），逐步记录 `batch.log`，收尾写 `summary.txt`；`-DryRun` 只打印计划，`-SkipBuild` 跳过重建样机，`-SkipMatrix` 跳过矩阵只跑内存。

## 存储与日志

- `g0_log_report.py`：把样机的诊断日志汇总成 Markdown 报告（采集、监听、粘贴、呼出、错误）。运行 `python tools/g0_log_report.py --log <panel-log.jsonl>`。
- `g0-store`：历史库的压测和维护工具，命令有 `fill`、`search-bench`、`writer`、`check`、`snapshot`、`restore` 等。运行 `cargo run --release -p g0-store -- <命令> --dir <数据目录>`。
- `g0-crash-test.ps1`、`g0-store-validation.ps1`、`g0-smoke-test.ps1`：基于 `g0-store` 的故障注入（反复强杀写入进程再检查库）、存储压测汇总，以及正式版的冒烟测试。
- `m2v-gates.ps1`（配 `m2v-cdp.mjs`）：M2-V 验收的六道自动化门槛（1 万次可控复制零丢失、强杀 30 次数据一致、旧库升级、备份导出导回一致、回收站全链路、被挡内容不留痕迹）。每道分两层：确定性层是 `cargo test` 里的 `gates_tests`（nianlai-store）和 `history::gate_tests`（nianlai），CI 里就跑；真实应用层（门槛 1、2、6）启动 release 样机（隔离数据目录、CDP 端口 9223）、驱动真实剪贴板再查库和文件。`-Gate all|1,2,…`、`-Quick`（小规模冒烟）、`-Headless`（只跑确定性层）、`-DataRoot`、`-ReportDir`；报告写到 `target\m2v\<时间>\m2v-report.json` 和 `m2v-summary.txt`。有任何 `nianlai.exe` 在运行时拒绝启动真实层（单实例插件会把启动转发给它）；只结束自己启动、路径含 `x86_64-pc-windows-msvc` 的样机；完整规模会长时间占用剪贴板。`g0-store texts` 供它核对库里的文字。
