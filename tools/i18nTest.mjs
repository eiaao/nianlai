// Node 单测用：把生产的 i18n.svelte.ts 编译成普通模块，并装好一种语言（默认简体中文）。
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath, pathToFileURL } from "node:url";
import { compileModule } from "svelte/compiler";
import ts from "typescript";

const root = new URL("../", import.meta.url);
export const catalog = (language = "zh-CN") => JSON.parse(readFileSync(new URL(`i18n/${language}.json`, root), "utf8"));

export function i18nModule({ language = "zh-CN", pasteKey = "Ctrl+V" } = {}) {
  const stripped = ts.transpileModule(readFileSync(fileURLToPath(new URL("src/lib/i18n.svelte.ts", root)), "utf8"), {
    compilerOptions: { target: ts.ScriptTarget.ESNext, module: ts.ModuleKind.ESNext },
  }).outputText;
  const client = pathToFileURL(createRequire(import.meta.url).resolve("svelte/internal/client")).href;
  const code = compileModule(stripped, { filename: "i18n.svelte.js", generate: "client", dev: false }).js.code
    .replace(/(from\s+)(["'])svelte\/internal\/client\2/g, (_, prefix) => prefix + JSON.stringify(client));
  return `${code}\nsetMessages(${JSON.stringify(language)}, ${JSON.stringify(catalog(language))}, ${JSON.stringify(pasteKey)});\n`;
}
