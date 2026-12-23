// 检查源码里有没有写死的中文：给用户看的文字都应放进 i18n/*.json，用 t() / t!() 取。
// 用法：node tools/check-i18n.mjs。键、变量和复数形式是否齐全由 cargo test -p nianlai-i18n 检查。
//
// 不算的：注释、测试、日志和内部错误；存在库里的类型代号（文本、富文本、图片、文件）；
// 行尾写了 i18n:allow 的（确实不用翻译，写明理由）。
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const HAN = /[\u3400-\u9fff]/;
const CODES = /(["'`])(?:文本|富文本|图片|文件|富文本（无纯文本预览）)\1|>拈</g; // “拈”是标志字

const files = (directory, extensions) => readdirSync(join(root, directory), { recursive: true, withFileTypes: true })
  .filter((entry) => entry.isFile() && extensions.some((extension) => entry.name.endsWith(extension)))
  .map((entry) => relative(root, join(entry.parentPath, entry.name)).replaceAll("\\", "/")).sort();
const blank = (text) => text.replace(/[^\n]/g, " ");

function frontend(text) {
  return text.replace(/<style>[\s\S]*?<\/style>|<!--[\s\S]*?-->|\/\*[\s\S]*?\*\//g, blank).replace(/(^|[\s;{}(),])\/\/(?!.*i18n:allow).*$/gm, "$1");
}

// 只在日志、开发工具和内部状态里出现、不会显示给用户的文件。
const INTERNAL = /(?:^|\/)(?:samples|autocycle|log|resuspend)\.rs$|_tests?\.rs$|\/tests\.rs$|\/platform\/(?!windows\/dialog\.rs|macos\/misc\.rs)/;
// 日志、断言和只进日志的内部错误。
const LOGGED = /record\(|\.event\(|eprintln!|expect\(|unreachable!|panic!|Issue::new\(|"reason":|compile_error!|io::Error::other/;

function rust(text) {
  const lines = text.split("\n");
  for (let index = 0; index < lines.length; index += 1) {
    // #[cfg(test)] 后面的整块不看。
    if (/^\s*#\[cfg\((?:all\()?test/.test(lines[index])) {
      let start = index + 1;
      while (lines[start]?.trim().startsWith("#[")) start += 1;
      const indent = /^\s*/.exec(lines[start] ?? "")[0];
      let end = start;
      if (/[{(]\s*$/.test(lines[start] ?? "")) while (end < lines.length - 1 && !new RegExp(`^${indent}[})]`).test(lines[end + (end === start ? 1 : 0)] ?? "")) end += 1;
      for (let at = index; at <= end; at += 1) lines[at] = "";
      index = end;
    } else if (LOGGED.test(lines[index])) lines[index] = "";
    else if (!lines[index].includes("i18n:allow")) lines[index] = lines[index].replace(/(^|\s)\/\/.*$/, "");
  }
  return lines.join("\n");
}

const problems = [];
const scan = (path, clean) => {
  clean(readFileSync(join(root, path), "utf8")).split("\n").forEach((line, index) => {
    if (!line.includes("i18n:allow") && HAN.test(line.replace(CODES, ""))) problems.push(`${path}:${index + 1}: ${line.trim().slice(0, 120)}`);
  });
};
for (const path of files("src", [".ts", ".svelte"])) scan(path, frontend);
for (const path of [...files("src-tauri/src", [".rs"]), ...files("crates/nianlai-store/src", [".rs"])]) if (!INTERNAL.test(path)) scan(path, rust);

if (problems.length) {
  console.error(`源码里有写死的中文，放进 i18n/zh-CN.json 再用 t() 取：\n${problems.join("\n")}`);
  process.exit(1);
}
console.log("没有写死的中文");
