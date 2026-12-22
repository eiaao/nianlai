<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="96" alt="拈来图标" />
</p>

<h1 align="center">拈来 Nianlai</h1>

<p align="center"><b>取历史之一缕，付当前之一键。</b></p>

<p align="center">
  <a href="https://github.com/eiaao/nianlai/actions/workflows/ci.yml"><img src="https://github.com/eiaao/nianlai/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/eiaao/nianlai/releases"><img src="https://img.shields.io/github/v/release/eiaao/nianlai?include_prereleases&label=release" alt="Release" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%20x64%20%7C%20macOS%20Beta-0078D4" alt="Windows x64 | macOS Beta" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT" /></a>
</p>

<p align="center">
  <a href="https://nianlai.top/"><b>官网 nianlai.top</b></a> · <a href="#下载">下载</a> · <a href="#使用">使用</a> · <a href="#数据与隐私">数据与隐私</a> · <a href="#反馈与参与">反馈与参与</a> · <a href="#english">English</a>
</p>

拈来是一个开源的剪贴板历史工具（Windows，macOS Beta）：复制过的内容都留在本机，按一下快捷键呼出，挑一条直接粘贴到你正在用的程序里。呼出面板时**不抢焦点**，光标还在原来的位置；打字就能搜，中文也能搜。

官网 [nianlai.top](https://nianlai.top/) 本身就是一个小拈来：不用下载，在网页上复制一行、按一下快捷键就能先试一手。

<p align="center">
  <a href="https://nianlai.top/"><img src="docs/images/promo.gif" width="800" alt="20 秒宣传片：一周复制过的东西攒成一叠牌，按 Ctrl+` 搜到上周的提示词，一键贴回 AI 对话框" /></a>
  <br /><sub>复制过的，按 Ctrl+` 一键拿回 · 高清版在官网 <a href="https://nianlai.top/">nianlai.top</a></sub>
</p>

> **0.1.4**：支持 Windows x64，以及 macOS 13+（Beta）。列表不再限 300 条，滚到底接着加载更早的；图片改存成文件，库更小更快；可选自动清理旧记录、可选用 Win+V 打开拈来；自动更新会核对发布者签名。

## 特点

- **不打断手头的事**：面板不激活窗口，目标程序的光标和选区保持原样；选中后直接粘贴回去。
- **键盘优先**：左边列表、右边预览，↑ ↓ 选，数字键 1–7 直接粘贴，Enter 粘贴，Ctrl+Enter 粘贴为纯文本，Shift+Enter 只复制。
- **打字就搜**：全文搜索，支持中文；1 万条历史里搜索也在十几毫秒内完成。
- **粘贴可靠**：发键前检查目标和剪贴板状态，尽量确认确实粘贴进去了；没把握时明确告诉你“已复制，请手动粘贴”，不会悄悄失败。
- **收藏**：常用的内容设为收藏后单独一栏（← → 切换）、顺序固定，可以加标题和备注，不随历史过期。
- **选中就看得全**：列表按时间分组，标着来源程序的图标；选中哪条，右边就显示它的全文、大图或颜色。深浅主题跟随系统。
- **保留格式**：文字、富文本、图片、文件都按原格式记录，并显示来源程序的图标。
- **本地优先**：数据只存在本机，不上传。

## 看一看

<p align="center">
  <img src="docs/images/demo-hand.gif" width="800" alt="演示：呼出列表，上下选择，→ 切到收藏，← 回到最近" />
  <br /><sub>Ctrl+` 呼出 → ↑ ↓ 选择 → → 收藏 → ← 最近</sub>
</p>

<table>
  <tr>
    <td width="50%" valign="top">
      <b>打字就搜</b><br />
      <sub>打字搜索；打“昨天”“图片”或程序名再按 Tab，只看这一类。右上角可直接打开设置。</sub><br /><br />
      <img src="docs/images/demo-search.gif" alt="演示：输入“会议”搜出 4 条，再输入“设置”出现打开设置" />
    </td>
    <td width="50%" valign="top">
      <b>列表和预览</b><br />
      <sub>左边按时间分组，右边显示选中那条的全文或大图，换选中时列表不跳。</sub><br /><br />
      <img src="docs/images/panel-list.png" alt="左边列表按时间分组，右边是选中那条的预览" />
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>收藏</b><br />
      <sub>按 → 切到收藏：顺序固定，可以起标题、写备注，不随历史过期。</sub><br /><br />
      <img src="docs/images/panel-favorites.png" alt="收藏" />
    </td>
    <td valign="top">
      <b>放大预览</b><br />
      <sub>Tab 把预览放大，看长文或原图，可以选一段只复制这一段。</sub><br /><br />
      <img src="docs/images/panel-preview.png" alt="放大预览：图片按适应窗口显示" />
    </td>
  </tr>
  <tr>
    <td valign="top" colspan="2">
      <b>深色主题</b><br />
      <sub>浅色、深色或跟随系统。</sub><br /><br />
      <img src="docs/images/panel-list-dark.png" width="50%" alt="深色主题下的列表" />
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>设置</b><br />
      <sub>六页设置：通用、收藏、记录与隐私、数据与备份、操作习惯、关于。</sub><br /><br />
      <img src="docs/images/settings-general.png" alt="设置：通用" />
    </td>
    <td valign="top">
      <b>记录与隐私</b><br />
      <sub>暂停记录、下一次复制不记、按程序排除、像密码的内容不记。</sub><br /><br />
      <img src="docs/images/settings-privacy.png" alt="设置：记录与隐私" />
    </td>
  </tr>
</table>

<sub>以上画面由 <code>tools/readme-media.mjs</code> 用真实界面组件和虚构的演示数据生成。</sub>

## 下载

在 [Releases](https://github.com/eiaao/nianlai/releases) 下载 `nianlai-<版本>-windows-x64-portable.zip`，解压到任意可写的文件夹，双击 `nianlai.exe` 即可，不需要安装。

- 需要 Microsoft Edge WebView2 运行时（Windows 11 已自带；Windows 10 若缺失，请安装微软的 WebView2 Evergreen 运行时）。
- 程序暂未签名。首次运行时 Windows SmartScreen 可能拦截，确认文件来自本仓库后，点“更多信息 → 仍要运行”。每个版本都附有 SHA-256 校验值。
- 开机自启：在托盘菜单里勾选。
- 更新：有新版本时会弹一条系统通知，设置的“关于”页可以一键更新（会保留你的设置和历史）。

**macOS（Beta）**：支持 macOS 13 及更新版本，在 Releases 下载 `nianlai-<版本>-macos-universal.dmg`（Apple Silicon 与 Intel 通用）。

- 程序暂未签名。首次打开被拦截时，在“系统设置 › 隐私与安全性”里选择“仍要打开”。
- 直接粘贴需要在“辅助功能”里允许拈来；升级后可能需要重新勾选授权。
- macOS 上默认呼出键是 **⌃`**（Control+`），可在菜单栏图标的“设置…”里改。

## 使用

按 **Ctrl+`**（Esc 下面的反引号键）呼出面板，再按一次收起。快捷键可以在托盘菜单的“设置…”里改。

| 按键 | 作用 |
|---|---|
| ↑ ↓ | 上一条 / 下一条；PageUp / PageDown 翻一屏，Home / End 到头尾 |
| 1–7 | 粘贴看得见的前 7 条之一（键帽上标着数字） |
| Enter | 粘贴当前这条；有已选时按顺序一起粘贴 |
| ← → | 切换“最近”和“收藏” |
| 直接打字 | 搜索最近和收藏。最后一个词是类型、时间或程序名时，按 Tab 只看这一类，搜索框空着时 Backspace 去掉。按 Ctrl+F 或点击搜索框后，首位也能输入数字。Ctrl+1–7 取用对应结果 |
| Ctrl+Enter | 粘贴为纯文本 |
| Shift+Enter | 只复制当前一张，不粘贴（有已选时不执行，会提示） |
| Tab | 放大预览（长文、原图），再按收回；放大时 ↑ ↓ 滚动，← → 换一条，Z 切换原图 |
| 空格 | 多选，再按一次取消，行里标着顺序；Backspace 放回最后选的一条。搜索时空格用来打字 |
| Ctrl+Shift+Enter | 已选的逐张放：之后每按一次 Ctrl+V 粘贴下一张，Esc 结束 |
| Ctrl+E | 编辑当前这条（文字和富文本） |
| Ctrl+J | 去掉换行，接成一行再粘贴 |
| 右键 | 只复制、纯文本粘贴、去换行粘贴、逐字键入、编辑、放大预览、收藏等，菜单里标着快捷键 |
| Ctrl+D | 设为收藏 / 取消收藏；有已选时对全部已选生效 |
| Delete | 把当前这张放进回收站，有已选时一起删（收藏的要按住不放，进度走满才删）；搜索时用 Ctrl+Delete |
| Ctrl+Z | 快速模式可连续撤销删除和编辑。搜索中刚删除时优先撤销删除，继续打字后恢复文字撤销 |
| Esc | 依次关闭浮层、清空搜索与筛选、清空已选、收起面板 |

按住 Ctrl 或 Shift 稍等片刻，按键提示会换成对应的组合键。鼠标指到哪条，右边就显示哪条，单击直接粘贴，滚轮翻列表。

在面板里搜“设置”（或 settings）会置顶一张“打开设置”，按 Enter 就打开设置窗口。

<img src="docs/images/guide.png" align="right" width="300" alt="首次启动引导纸笺" />

**第一次启动**时有一张小纸笺带你走一遍“复制 → 呼出 → 粘贴”，每一步都等你真的做到了才往下走；之后可以在设置的“关于”页再看一次。

<br clear="right" />

退出：托盘图标右键“退出”，或按 Ctrl+Alt+Shift+Q。

搜索后如果无法确认原来的输入位置，拈来会只复制并显示提示。点回想输入的位置，再按 Ctrl+V。

编辑直接改原来那一条，收藏、来源和复制次数不变；富文本保存后只留文字。撤销只在本次运行里有效。

粘贴文字时默认去掉首尾的空格和换行，历史里的原文不变；可在设置的“操作习惯”里关掉。整段都有缩进的代码会保留缩进。

逐字键入适合远程桌面和禁止粘贴的输入框：不发粘贴键，一个字一个字打进去，换行会按回车（聊天框里可能直接发送）。超过 5000 字时只复制。

**目标是管理员权限的程序时**：面板照常呼出、可以打字搜索；但普通权限的拈来无法向它发送按键，会把内容放进剪贴板并提示你手动按 Ctrl+V。

## 数据与隐私

- 历史记录存在 `%LOCALAPPDATA%\Nianlai\data`，设置在 `%APPDATA%\Nianlai\settings.json`，日志在 `%LOCALAPPDATA%\Nianlai\logs`。
- 没有统计、遥测。检查更新只从 GitHub 下载一个很小的版本文件，不上传任何数据，可以在设置的“关于”页关闭；点“立即更新”才会下载新版本，下载后先用程序内置的公钥核对发布者签名，核对不过不会安装。
- 遵守密码管理器等程序设置的“不要记录”标记，这类内容不会进入历史。
- 日志不记录剪贴板正文和窗口标题。
- 程序崩溃后会自动重启，24 小时内最多 3 次；数据库升级前自动备份。
- 复制文件时只记路径，不复制文件本身；原文件被移走或删除后，条目会标成“已失效”。
- 默认不会自动删除任何记录。设置的“数据与备份”页能看到占用，手动清理失效条目、截图和临时文件；也可以打开自动清理，按保留天数、最多条数或最大占用定时清理旧记录（收藏不清）。清理的条目都先进回收站，7 天内可以恢复。

## 反馈与参与

问题和建议欢迎提 [Issue](https://github.com/eiaao/nianlai/issues)。想从源码构建或参与开发，见 [CONTRIBUTING.md](CONTRIBUTING.md)。

## English

Nianlai (拈来) is an open-source clipboard history manager for Windows and macOS. Press <kbd>Ctrl</kbd>+<kbd>`</kbd> to open the panel **without stealing focus**, type to search (including Chinese), and press Enter or 1–7 to paste straight into the app you were using. Everything stays on your machine. The only network request is an optional update check that downloads one small version file from GitHub (can be turned off in Settings > About); nothing is uploaded. Downloads are on [Releases](https://github.com/eiaao/nianlai/releases): a portable zip for Windows x64, and a macOS 13+ Beta as a universal DMG (unsigned; allow it under Accessibility to paste directly). On macOS the default hotkey is <kbd>Control</kbd>+<kbd>`</kbd>. Website: [nianlai.top](https://nianlai.top/) — try it right in the browser.

## 许可证

[MIT](LICENSE)
