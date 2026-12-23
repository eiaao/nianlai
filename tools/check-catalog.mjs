// 只看一份翻译：node tools/check-catalog.mjs ja-JP。键、变量、复数、加粗和 cargo test -p nianlai-i18n 查的一样，翻译时用它快。
import { readFileSync } from "node:fs";

const read = (tag) => JSON.parse(readFileSync(new URL(`../i18n/${tag}.json`, import.meta.url), "utf8"));
const tag = process.argv[2];
const source = read("zh-CN"), own = read(tag);
const base = (key) => key.replace(/_(one|few|many|other)$/, "");
const variables = (text) => [...new Set(text.match(/\{\w+\}/g) ?? [])].sort().join();
const rules = new Intl.PluralRules(tag);
const forms = [...new Set(Array.from({ length: 200 }, (_, count) => rules.select(count)))];
const problems = [];
const sources = new Map(Object.entries(source).map(([key, text]) => [base(key), text]));
const plural = new Set(Object.keys(source).filter((key) => base(key) !== key).map(base));
for (const key of sources.keys()) {
  for (const need of plural.has(key) ? forms.map((form) => `${key}_${form}`) : [key]) if (!(need in own)) problems.push(`缺 ${need}`);
}
for (const [key, text] of Object.entries(own)) {
  const original = sources.get(base(key));
  if (original === undefined || (base(key) !== key && !plural.has(base(key)))) { problems.push(`多 ${key}`); continue; }
  if (!text.trim()) problems.push(`空 ${key}`);
  const same = variables(text) === variables(original) || (key.endsWith("_one") && variables(`${text}{count}`) === variables(original));
  if (!same) problems.push(`变量 ${key}：${variables(text) || "无"}，应为 ${variables(original) || "无"}`);
  if ((text.match(/\*\*/g) ?? []).length !== (original.match(/\*\*/g) ?? []).length) problems.push(`加粗 ${key}`);
}
console.log(problems.length ? problems.join("\n") : `${tag} 齐全，${Object.keys(own).length} 条`);
process.exit(problems.length ? 1 : 0);
