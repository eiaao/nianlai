# 文案

每种语言一个 `<标签>.json`，扁平的“键 → 文字”，界面和后端共用。`zh-CN` 是源语言，`en-US` 是缺翻译时的后备，也是其他语言翻译时的参考。

## 怎么用

- 前端：`t("panel.paste")`，带变量 `t("time.days", { count: 3 })`（`src/lib/i18n.svelte.ts`）。写在模板、`$derived` 和函数里才会随语言切换更新。
- Rust：`t!(TRAY_OPEN, hotkey = label)`（`crates/nianlai-i18n`）。常量由 `zh-CN.json` 生成，`tray.open` → `TRAY_OPEN`，写错编译不过。
- 加一条文案：先加 `zh-CN.json` 和 `en-US.json`，再加其余语言。

检查：`cargo test -p nianlai-i18n`（键、变量、复数、加粗是否齐全）；`node tools/check-i18n.mjs`（源码里有没有写死的中文）。

## 规则

- `{name}` 是变量，名字不能改、不能漏；位置按语序放。`{paste_key}` 会换成 Ctrl+V（Mac 是 ⌘V）。
- `**加粗**` 成对出现，标的是数字或按键。
- 复数写成 `键_one` / `键_other`，俄语是 `_one` / `_few` / `_many`；中文、日语、韩语只写 `_other`。`_one` 里可以不写 `{count}`。
- 每句单独成条，不用单词拼句子。
- `filter.words.*`、`action.settings_words` 是打字时认的说法，逗号隔开，全小写，每个说法不带空格，写这种语言里最常用的几个。
- 快捷键：字母和 `Ctrl` 之外的键名用 `key.*` 里这种语言键盘上印的写法（德语 Strg、Entf，法语 Suppr、Maj）。`Ctrl+Alt+Del`、`Win+V`、`F12`、`AltGr` 保持原样。
- 文件名、程序名、扩展名、密钥样例（`sk-ant-…`、`KeePass.exe`、`.nianlai-backup`）不翻译。

## 语气

像给朋友解释，短、直接，说清楚发生了什么、接下来怎么办。不用术语，不道歉，不用感叹号。按钮用动词，尽量短：预览底部一排五个按钮只有 410 像素宽。

## 术语

| 中文 | English | 说明 |
|---|---|---|
| 拈来 | Nianlai | 繁体也写“拈來”，其他语言一律写 Nianlai，不翻译、不加引号 |
| 面板 / 呼出 | panel / open the panel | 按快捷键弹出来的窗口 |
| 呼出键 | hotkey | |
| 记录 / 记下 | record / save | 把复制的内容存进历史 |
| 一条 | item | 历史里的一条记录 |
| 收藏 | Favorites / favorite | |
| 回收站 | Trash | 拈来自己的，不是系统的 |
| 存档 | snapshot | 每天自动存的一份，可以整体回去 |
| 备份 | backup | 用户手动导出的文件 |
| 逐条粘贴 | paste one by one | 每按一次 Ctrl+V 贴下一条 |
| 逐字键入 | type it out | 模拟键盘一个字一个字打出来 |
| 去换行 | join lines | 把多行接成一行 |
| 托盘 / 菜单栏 | tray / menu bar | Windows / macOS |
| 资源管理器 / 访达 | File Explorer / Finder | 用系统里这种语言的叫法 |
