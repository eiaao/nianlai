// 多语言文案。文案在 i18n/<语言>.json，Rust 端用同一份；当前语言由后端定（见 locale.ts），这里只负责取。
// t() 读的是响应式状态：写在模板、$derived 和函数里会随语言切换更新；写在模块顶层只会取一次，所以顶层不要调用。
import type source from "../../i18n/zh-CN.json";

type Raw = keyof typeof source;
/** 复数键写基础名（panel.results），文件里是 panel.results_other 等。 */
export type MsgKey = Raw extends infer K ? K extends `${infer Base}_other` ? Base : K : never;
export type Params = Record<string, string | number>;
export type Messages = Record<string, string>;

let messages = $state.raw<Messages>({});
let lang = $state("zh-CN");

/** pasteKey 是这个平台、这种语言里粘贴键的写法，填进文案的 {paste_key}。 */
export function setMessages(tag: string, next: Messages, pasteKey: string) {
  lang = tag;
  messages = Object.fromEntries(Object.entries(next).map(([key, text]) => [key, text.replaceAll("{paste_key}", pasteKey)]));
  // 字体、断行和朗读都按它来。
  if (typeof document !== "undefined") document.documentElement.lang = tag;
}

/** 当前语言的标签，数字、日期格式也按它。 */
export const language = () => lang;

/** 取文案。有 count 时按当前语言的复数规则选；整数会按当地习惯加分隔。`**加粗**` 用 Rich.svelte 显示。 */
export function t(key: MsgKey, params?: Params): string {
  const count = params?.count;
  const text = (typeof count === "number"
    ? messages[`${key}_${new Intl.PluralRules(lang).select(count)}`] ?? messages[`${key}_other`] : undefined) ?? messages[key] ?? key;
  return params ? text.replace(/\{(\w+)\}/g, (whole, name: string) => {
    const value = params[name];
    return value === undefined ? whole : typeof value === "number" ? number(value) : value;
  }) : text;
}

/** 键名是拼出来的时候用（例如按后端给的代号）；没有这条就用 fallback。 */
export const tryText = (key: string, fallback: string) => messages[key] ?? fallback;

export const number = (value: number) => value.toLocaleString(lang);
export const time = (millis: number, options: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(lang, options).format(millis);
