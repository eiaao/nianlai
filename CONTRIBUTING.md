# 参与开发

问题和建议欢迎提 [Issue](https://github.com/eiaao/nianlai/issues)。

## 从源码构建

技术栈：Tauri 2 + Rust，前端 Svelte 5 + TypeScript。

准备 rustup（Rust 版本由 `rust-toolchain.toml` 固定，首次构建时自动安装）、Node.js 20 以上、pnpm，以及 Visual Studio 生成工具和 WebView2。

```bash
pnpm install
pnpm tauri dev                 # 开发运行
pnpm tauri build --no-bundle   # 正式版构建
```

打便携版：`powershell -NoProfile -ExecutionPolicy Bypass -File tools\release.ps1`，输出到 `release\`。开发和验证用的工具见 [tools/README.md](tools/README.md)。

### macOS

Mac 需要 macOS 13 或更新版本和 Xcode 命令行工具（`xcode-select --install`），无需 Windows 的 Visual Studio 生成工具和 WebView2。
在 Mac 上运行 `pnpm install`、`pnpm tauri dev` 即可开发；构建 Apple Silicon 与 Intel 通用安装包：

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
pnpm tauri build --target universal-apple-darwin
```

## 参与开发

从 `main` 新建分支，完成后提 PR。提交前在仓库根目录跑一遍 CI 用到的检查：

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm check
node tools/check-i18n.mjs
node tools/test-panel-key-repeat.mjs
python -X utf8 -I tools/check_release_versions.py
python -X utf8 -I tools/check_ps1_encoding.py
python -X utf8 -I -m unittest discover -s tools -p "test_release*.py" -v
```

CI（`.github/workflows/ci.yml`）在 PR、推送到 `main` 和手动触发时运行：先做上面的检查，再在 Windows 上真实构建便携版，产物保留 30 天。

### 文案与翻译

界面上的字都在 `i18n/<标签>.json`，每种语言一个文件，写法、语气和术语见 [i18n/README.md](i18n/README.md)。加文案时 11 种语言都要补上，少一条测试就不过；只改某种语言的说法，改那一个文件就行。

### 发版

1. 写更新说明 `release-notes/<版本>.md`：中文写在 `## 通用`、`## Windows`、`## macOS`，英文写在 `## Common (en)`、`## Windows (en)`、`## macOS (en)`，缺了不能发布。
2. 改版本号：`powershell -NoProfile -ExecutionPolicy Bypass -File tools\release.ps1 -Version 0.1.0 -AllowDirty`，会同步 `src-tauri/Cargo.toml`、`package.json` 和 `Cargo.lock`。
3. 提交版本号改动，推送到 `main`。
4. 打标签并推送：`git tag v0.1.0 && git push origin v0.1.0`。

推送 `v*` 标签后，`.github/workflows/release.yml` 会核对标签与版本一致 → 完整检查和构建 → 核对校验值和来源提交 → 创建 GitHub Release 并上传便携版。带 alpha、beta、rc 的版本标为预发布。

发布前仓库里要有更新签名的 secrets：`UPDATE_SIGN_KEY`（`pnpm tauri signer generate` 生成的私钥文件内容）和 `UPDATE_SIGN_PASSWORD`。发布流程用它给安装包签名，并先用 `src-tauri/src/update/signature.rs` 里的公钥验一遍，对不上就不发布。换密钥时先把新公钥加进 `PUBLIC_KEYS` 发一版，再换 secrets。
