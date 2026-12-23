// 牌面与摆放的纯函数：类型判定、内容拆分、时间分组、列表几何。
// 不依赖 DOM 和 Svelte，state.svelte.ts 与组件共用，tools/test-panel-key-repeat.mjs 直接测试。
import type { HistoryItem, SearchFilter } from "./ipc";
import { t, time } from "./i18n.svelte";

/** 九种牌面。判定只用后端已有字段（kind、preview、file_names），文本类按内容推断。 */
export type CardKind = "short" | "long" | "link" | "code" | "image" | "color" | "file" | "mail" | "number";

export function kindName(kind: CardKind): string {
  switch (kind) {
    case "short": return t("kind.short");
    case "long": return t("kind.long");
    case "link": return t("kind.link");
    case "code": return t("kind.code");
    case "image": return t("kind.image");
    case "color": return t("kind.color");
    case "file": return t("kind.file");
    case "mail": return t("kind.mail");
    case "number": return t("kind.number");
  }
}

/** 后端存的四种类型（“文本”“富文本”“图片”“文件”是内部代号，存在库里）对应的名字。 */
export function typeName(kind: string): string {
  switch (kind) {
    case "文本": return t("type.text");
    case "富文本": return t("type.rich");
    case "图片": return t("type.image");
    case "文件": return t("type.files");
    default: return kind;
  }
}

/** 列表摘要。没有纯文本的富文本，后端存的是固定的占位说明。 */
export const briefOf = (item: Pick<HistoryItem, "preview">) =>
  item.preview === "富文本（无纯文本预览）" ? t("panel.rich_only") : item.preview ?? "";

const SHORT_LIMIT = 24;

export type LinkParts = { href: string; host: string; prefix: string; tail: string };

/** 网址拆三段：域名 / 前面的路径（淡色）/ 最后两段（墨色）。相似网址的差别几乎都在最后两段。 */
export function linkParts(text: string): LinkParts | null {
  const value = text.trim();
  if (!value || /\s/.test(value)) return null;
  const match = /^(?:https?:\/\/)(?:www\.)?([^/?#]+)([^]*)$/i.exec(value) ?? /^www\.([^/?#]+\.[a-z]{2,})([^]*)$/i.exec(value);
  if (!match || !/\./.test(match[1]) && !/^localhost(?::\d+)?$/i.test(match[1])) return null;
  const host = match[1];
  const path = match[2] ?? "";
  if (!path || path === "/") return { href: value, host, prefix: "", tail: "" };
  if (!path.startsWith("/")) return { href: value, host, prefix: "", tail: path };
  const segments = path.split("/");
  const cut = Math.max(1, segments.length - 2);
  return { href: value, host, prefix: `${segments.slice(0, cut).join("/")}/`, tail: segments.slice(cut).join("/") };
}

export type ColorValue = { value: string; hex: string; rgb: [number, number, number]; hsl: [number, number, number]; format: "HEX" | "RGB" | "HSL" };

const toHex = (rgb: readonly number[]) => `#${rgb.map((channel) => channel.toString(16).padStart(2, "0")).join("").toUpperCase()}`;

function rgbToHsl([r, g, b]: [number, number, number]): [number, number, number] {
  const [red, green, blue] = [r / 255, g / 255, b / 255];
  const max = Math.max(red, green, blue), min = Math.min(red, green, blue), light = (max + min) / 2;
  let hue = 0, saturation = 0;
  if (max !== min) {
    const delta = max - min;
    saturation = light > 0.5 ? delta / (2 - max - min) : delta / (max + min);
    hue = max === red ? (green - blue) / delta + (green < blue ? 6 : 0) : max === green ? (blue - red) / delta + 2 : (red - green) / delta + 4;
    hue *= 60;
  }
  return [Math.round(hue), Math.round(saturation * 100), Math.round(light * 100)];
}

function hslToRgb(h: number, s: number, l: number): [number, number, number] {
  const sat = s / 100, light = l / 100;
  const k = (n: number) => (n + h / 30) % 12;
  const a = sat * Math.min(light, 1 - light);
  const f = (n: number) => light - a * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)));
  return [f(0), f(8), f(4)].map((value) => Math.round(value * 255)) as [number, number, number];
}

/** `#RGB`、`#RRGGBB`（含透明度位）、`rgb()`/`rgba()`、`hsl()`。其他都不算颜色。 */
export function colorValue(text: string): ColorValue | null {
  const value = text.trim();
  const hex = /^#([\da-f]{3}|[\da-f]{4}|[\da-f]{6}|[\da-f]{8})$/i.exec(value);
  if (hex) {
    const raw = hex[1];
    const full = raw.length <= 4 ? [...raw].map((part) => part + part).join("") : raw;
    const rgb = [0, 2, 4].map((offset) => Number.parseInt(full.slice(offset, offset + 2), 16)) as [number, number, number];
    return { value, hex: toHex(rgb), rgb, hsl: rgbToHsl(rgb), format: "HEX" };
  }
  const rgbMatch = /^rgba?\(\s*([\d.]+%?)\s*[, ]\s*([\d.]+%?)\s*[, ]\s*([\d.]+%?)(?:\s*[,/]\s*[\d.]+%?)?\s*\)$/i.exec(value);
  if (rgbMatch) {
    const rgb = rgbMatch.slice(1, 4).map((channel) => channel.endsWith("%")
      ? Math.round(Math.min(100, Number.parseFloat(channel)) * 2.55)
      : Math.max(0, Math.min(255, Math.round(Number.parseFloat(channel))))) as [number, number, number];
    return { value, hex: toHex(rgb), rgb, hsl: rgbToHsl(rgb), format: "RGB" };
  }
  const hslMatch = /^hsla?\(\s*([\d.]+)(?:deg)?\s*[, ]\s*([\d.]+)%\s*[, ]\s*([\d.]+)%(?:\s*[,/]\s*[\d.]+%?)?\s*\)$/i.exec(value);
  if (hslMatch) {
    const [h, s, l] = hslMatch.slice(1, 4).map(Number.parseFloat);
    const rgb = hslToRgb(h % 360, Math.min(100, s), Math.min(100, l));
    return { value, hex: toHex(rgb), rgb, hsl: [Math.round(h % 360), Math.round(s), Math.round(l)], format: "HSL" };
  }
  return null;
}

export function mailParts(text: string): { user: string; domain: string } | null {
  const match = /^([^\s@]+)@([^\s@]+\.[^\s@]+)$/.exec(text.trim());
  return match ? { user: match[1], domain: match[2] } : null;
}

/** 电话、银行卡、税号、单号：单行，只有数字、大写字母、空格、连字符；至少 6 位数字且数字占多数。 */
export function isNumber(text: string) {
  const value = text.trim();
  if (value.length < 6 || value.length > 40 || !/^\+?[\dA-Z][\dA-Z \-]*[\dA-Z]$/.test(value)) return false;
  const digits = value.replace(/\D/g, "").length;
  const letters = value.replace(/[^A-Z]/g, "").length;
  return digits >= 6 && digits >= letters * 3;
}

export function looksLikeCode(value: string) {
  const first = value.trimStart().split("\n", 1)[0];
  if (/^(?:const|let|var|function|class|import|export|return|async|await|interface|type|enum|fn|pub\s|use\s|#include|package\s|def\s|SELECT\s|INSERT\s|UPDATE\s|DELETE\s|git\s|pnpm\s|npm\s|cargo\s|winget\s)/i.test(first)) return true;
  const lines = value.split("\n");
  return lines.length > 1 && /[;{}[\]]$/.test(value.trim()) && /(?:=>|\bfunction\b|\bconst\b|\blet\b|[{}];)/.test(value);
}

const textOf = (item: Pick<HistoryItem, "preview">) => item.preview ?? "";

/** 九种牌面的判定（纯函数）。顺序：文件 → 图片 → 颜色 → 网址 → 邮箱 → 号码 → 代码 → 短 / 长文字。 */
export function cardKind(item: Pick<HistoryItem, "kind" | "preview" | "file_names">): CardKind {
  if (item.kind === "文件") return "file";
  if (item.kind === "图片") return "image";
  const text = textOf(item);
  const value = text.trim();
  if (!value) return "short";
  if (colorValue(value)) return "color";
  if (linkParts(value)) return "link";
  if (mailParts(value)) return "mail";
  if (isNumber(value)) return "number";
  if (looksLikeCode(text)) return "code";
  return [...value].length <= SHORT_LIMIT && !value.includes("\n") ? "short" : "long";
}

export const fileExt = (name: string) => (/\.([a-z0-9]{1,5})$/i.exec(name)?.[1] ?? t("panel.file_mark")).toUpperCase();
export const firstLine = (text: string) => text.split("\n").find((line) => line.trim()) ?? "";
export const sourceName = (item: HistoryItem) => item.source_name?.trim() || item.source || t("panel.unknown_source");
/** 图片条目的“1280 × 720”；后端的预览文字形如“图片 1280×720”。 */
export const imageSize = (item: HistoryItem) => (/(\d+)\s*[×x]\s*(\d+)/.exec(item.preview ?? "") ?? []).slice(1, 3).join(" × ");
export const cardLabel = (item: HistoryItem) => item.title || firstLine(item.preview ?? "") || item.file_names[0] || t("kind.image");

/** 一行大约放得下这么宽（半角 1、全角 2），再往后的命中在行里看不见。 */
export const ROW_UNITS = 36;
/**
 * 搜到的词在后半句时，一行该从第几个字符开始显示，才看得见命中；0 表示从头显示就行。
 * 命中前面留几个字，看得出上下文。room 是这一行放得下的宽度。
 */
export function hitStart(text: string, words: readonly string[], room = ROW_UNITS) {
  const lower = text.toLowerCase();
  const found = words.map((word) => [lower.indexOf(word.toLowerCase()), word.length]).filter(([at]) => at >= 0).sort((a, b) => a[0] - b[0])[0];
  if (!found) return 0;
  let units = 0;
  for (const character of text.slice(0, found[0] + found[1])) units += character > "\u2e80" ? 2 : 1;
  if (units <= room) return 0;
  // 从整个字符开始，不切开代理对。
  return [...text.slice(0, found[0])].slice(0, -6).join("").length;
}

/** 网址和单行路径从中间省略：末尾这几个字符总是显示，相似的几条差别几乎都在这里。其他内容返回 null。 */
const TAIL_CHARS = 18;
export function middleCut(text: string): { head: string; tail: string } | null {
  const value = text.trim();
  if (value.includes("\n")) return null;
  const link = linkParts(value);
  if (!link && !/^(?:[a-z]:[\\/]|\\\\|~?\/[^/\s]+\/)/i.test(value)) return null;
  const shown = link ? link.host + link.prefix + link.tail : value;
  const cut = Math.max(0, shown.length - TAIL_CHARS);
  return { head: shown.slice(0, cut), tail: shown.slice(cut) };
}

/** 预览用等宽字体的内容：代码、网址、路径，以及靠空格缩进对齐的多行文字（终端输出、报错、表格）。 */
export function isMono(text: string, kind: CardKind) {
  return kind === "code" || middleCut(text) !== null || text.split("\n").filter((line) => /^(?:\t| {2,})\S/.test(line)).length >= 2;
}

const clock = (millis: number) => time(millis, { hour: "numeric", minute: "2-digit" });
const dayStart = (millis: number) => { const date = new Date(millis); return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime(); };

/** 牌脚 / 行尾的相对时间：刚刚、3 分钟前、2 小时前、昨天 14:51、4 天前、11月2日。 */
export function relativeTime(millis: number, now = Date.now()) {
  const elapsed = Math.max(0, now - millis);
  if (elapsed < 60_000) return t("time.now");
  if (elapsed < 3_600_000) return t("time.minutes", { count: Math.floor(elapsed / 60_000) });
  const today = dayStart(now);
  if (millis >= today) return t("time.hours", { count: Math.floor(elapsed / 3_600_000) });
  if (millis >= today - 86_400_000) return t("time.yesterday", { time: clock(millis) });
  const days = Math.round((today - dayStart(millis)) / 86_400_000);
  if (days < 7) return t("time.days", { count: days });
  return time(millis, { month: "short", day: "numeric" });
}

/** 时间分组：一小时内“刚才”，今天按上午 / 下午，昨天，本周（周一起）更早的几天，其余“更早”。 */
export function timeGroup(millis: number, now = Date.now()): string {
  if (now - millis < 3_600_000 && millis <= now) return t("group.recent");
  const today = dayStart(now);
  if (millis >= today) return new Date(millis).getHours() < 12 ? t("group.morning") : t("group.afternoon");
  if (millis >= today - 86_400_000) return t("group.yesterday");
  const weekday = (new Date(now).getDay() + 6) % 7;
  if (millis >= today - weekday * 86_400_000) return t("group.week");
  return t("group.older");
}

// ---------------- 用打字筛选 ----------------
export type FilterOption = { label: string; words: string[]; patch: SearchFilter };

// 打字时认的说法，文案里用逗号隔开；每个说法不能带空格。
const wordList = (text: string) => text.toLowerCase().split(",").map((word) => word.trim()).filter(Boolean);

/** 后端认的四种类型。 */
export const kindOptions = (): FilterOption[] => [
  { label: typeName("文本"), words: wordList(t("filter.words.text")), patch: { kind: "文本" } },
  { label: typeName("富文本"), words: wordList(t("filter.words.rich")), patch: { kind: "富文本" } },
  { label: typeName("图片"), words: wordList(t("filter.words.image")), patch: { kind: "图片" } },
  { label: typeName("文件"), words: wordList(t("filter.words.files")), patch: { kind: "文件" } },
];

/** 按本地日历日计算，跨夏令时也保持当地午夜的边界。 */
export function dateOptions(now: number): FilterOption[] {
  const day = (offset: number) => {
    const date = new Date(now);
    date.setHours(0, 0, 0, 0);
    return date.setDate(date.getDate() + offset);
  };
  return [
    { label: t("filter.today"), words: wordList(t("filter.words.today")), patch: { since_ms: day(0), before_ms: undefined } },
    { label: t("filter.yesterday"), words: wordList(t("filter.words.yesterday")), patch: { since_ms: day(-1), before_ms: day(0) } },
    { label: t("filter.week"), words: wordList(t("filter.words.week")), patch: { since_ms: day(-6), before_ms: undefined } },
    { label: t("filter.month"), words: wordList(t("filter.words.month")), patch: { since_ms: day(-29), before_ms: undefined } },
  ];
}

/** 来源程序：按进程名去重。 */
export function sourceOptions(items: readonly HistoryItem[]): FilterOption[] {
  const names = new Map<string, string>();
  for (const item of items) if (item.source && !names.has(item.source)) names.set(item.source, sourceName(item));
  return [...names].map(([source, name]) => ({ label: name, words: [name.toLowerCase(), source.toLowerCase()], patch: { source } }));
}

/**
 * 搜索词的最后一个词正好是某个类型、时间或来源程序的说法（至少两个字）时，给出对应的筛选。
 * 已经设过的那一类不再提示。来源名从任意一个单词开头算起，“chrome”认得出 Google Chrome。
 */
export function suggestFilter(query: string, filter: SearchFilter, now: number, sources: readonly FilterOption[]): FilterOption | null {
  const word = query.trim().toLowerCase().split(/\s+/).at(-1) ?? "";
  if ([...word].length < 2) return null;
  const starts = (option: FilterOption) => option.words.some((name) => name.startsWith(word));
  return (!filter.kind && kindOptions().find(starts))
    || (filter.since_ms === undefined && dateOptions(now).find(starts))
    || (!filter.source && sources.find((option) => option.words.some((name) => name.startsWith(word) || name.includes(` ${word}`))))
    || null;
}

// ---------------- 面板几何（窗口 960 × 540，CSS 像素） ----------------
/** 数字键 1–7 对应列表里看得见的前 7 条。 */
export const FAN = 7;
/** 面板底板：左边列表，右边预览，在窗口里左右居中。 */
export const PANEL_W = 820, PANEL_H = 476;
export const ORIGIN_X = 70, ORIGIN_Y = 13;

export type Box = { x: number; y: number; w: number; h: number };

/** 列表：行高固定，换选中时没有一行会移动。x 从底板左边算。 */
export const ROW_X = 12, ROW_W = 376, ROW_H = 40, HEAD_H = 24;
/** 顶栏和底栏之间的内容区，列表和预览同高。 */
export const SPREAD_TOP = 48, SPREAD_BOTTOM = 40;
export const SPREAD_VIEW = PANEL_H - SPREAD_TOP - SPREAD_BOTTOM;
/** 预览：平时在右边，放大时占满内容区。 */
export const VIEW_X = 398, VIEW_W = PANEL_W - VIEW_X - ROW_X, WIDE_W = PANEL_W - ROW_X * 2;
/** 只为可视区上下这么远的行建元素。 */
export const SPREAD_MARGIN = 160;

export type SpreadRow = { y: number; h: number };
export type SpreadHead = { name: string; y: number; index: number; count: number };
export type SpreadLayout = {
  rows: SpreadRow[]; heads: SpreadHead[]; total: number; scroll: number;
  /** 完整落在可视区内的行（数字 1–7 依次对应前 7 条）。 */
  visible: number[];
  /** 需要建元素的行（可视区上下 SPREAD_MARGIN 以内）。 */
  rendered: number[];
};

/**
 * 列表：算出每一行和每个分组标题在内容坐标里的位置，再按选中项调整滚动。
 * 选中项始终在可视区内；可视区顶边不切半截行（推到行边界），底边保留半截提示下面还有。
 */
export function spreadLayout(items: readonly HistoryItem[], selected: number, previousScroll: number,
  groupOf: ((item: HistoryItem) => string) | null): SpreadLayout {
  const rows: SpreadRow[] = [];
  const heads: SpreadHead[] = [];
  let y = 0;
  let last: string | null = null;
  items.forEach((item, index) => {
    if (groupOf) {
      const name = groupOf(item);
      if (name !== last) { heads.push({ name, y, index, count: 0 }); y += HEAD_H; last = name; }
      heads[heads.length - 1].count += 1;
    }
    rows.push({ y, h: ROW_H });
    y += ROW_H;
  });
  const total = y;
  let scroll = Math.max(0, previousScroll);
  const current = rows[selected];
  if (current) {
    const head = heads.find((entry) => entry.index === selected);
    const top = head ? head.y : current.y;
    if (top < scroll) scroll = top;
    if (current.y + current.h > scroll + SPREAD_VIEW) scroll = current.y + current.h - SPREAD_VIEW;
  }
  scroll = Math.max(0, Math.min(scroll, Math.max(0, total - SPREAD_VIEW)));
  const blocks = [...heads.map((head) => ({ y: head.y, h: HEAD_H })), ...rows];
  const cut = blocks.find((block) => block.y < scroll - 0.5 && block.y + block.h > scroll + 0.5);
  if (cut && current) {
    // 推到被切那一块的下沿；列表末尾因此可能在底部留一点空白，换来顶边总在行边界上。
    const next = cut.y + cut.h;
    if (current.y >= next) scroll = next;
  }
  const visible: number[] = [];
  const rendered: number[] = [];
  rows.forEach((row, index) => {
    const top = row.y - scroll;
    if (top >= -1 && top + row.h <= SPREAD_VIEW + 1) visible.push(index);
    if (top + row.h >= -SPREAD_MARGIN && top <= SPREAD_VIEW + SPREAD_MARGIN) rendered.push(index);
  });
  return { rows, heads, total, scroll, visible, rendered };
}

/**
 * 滚轮：从现在的滚动位置翻 rows 行，停在行边界上（那一行带着分组标题就连标题一起露出来）。
 * 返回新的滚动位置；已经到头时不变。
 */
export function scrollRows(layout: SpreadLayout, rows: number) {
  const first = layout.visible[0] ?? 0;
  const target = Math.max(0, Math.min(layout.rows.length - 1, first + rows));
  const head = layout.heads.find((entry) => entry.index === target);
  const wanted = head?.y ?? layout.rows[target]?.y ?? 0;
  // 末尾停在最后一行完整露出的第一个行边界。
  const last = Math.max(0, layout.total - SPREAD_VIEW);
  if (wanted <= last) return wanted;
  const edges = [...layout.heads.map((entry) => entry.y), ...layout.rows.map((row) => row.y)].filter((y) => y >= last - 0.5);
  return Math.min(...edges, wanted);
}

/** 离内容坐标 y 最近的可见行（指针落在分组标题或列表末尾的空白上时用）。 */
export const nearestRow = (layout: SpreadLayout, y: number) => layout.visible.reduce((best, index) => {
  const away = (at: number) => Math.abs(layout.rows[at].y + layout.rows[at].h / 2 - y);
  return best < 0 || away(index) < away(best) ? index : best;
}, -1);

/** 内容坐标 y 处是哪一行；落在分组标题或空白处返回 -1。 */
export const rowAt = (layout: SpreadLayout, y: number) => layout.visible.find((index) => y >= layout.rows[index].y && y < layout.rows[index].y + layout.rows[index].h) ?? -1;

/** 一屏的步长（可见条数 − 1）。 */
export const pageStep = (layout: SpreadLayout | null) => Math.max(1, (layout?.visible.length ?? 1) - 1);

// ---------------- 避让外形（set_hit_regions 的 avoid） ----------------
// 后端只按这个外形挪窗口避开光标行；它固定不变。新手提示、横幅这些临时件不算在内（它们照常进点击区域）。
export const WINDOW_W = 960, WINDOW_H = 540;
/** 阴影外扩，与 Panel.svelte 上报点击区域时的外扩一致。 */
export const SHADOW_PAD = 16;

export type Outline = { left: number; top: number; width: number; height: number };

const outline = (left: number, top: number, right: number, bottom: number): Outline => {
  const l = Math.max(0, left), t = Math.max(0, top), r = Math.min(WINDOW_W, right), b = Math.min(WINDOW_H, bottom);
  return { left: l, top: t, width: r - l, height: b - t };
};

/** 面板的固定外形：底板 820 × 476 加阴影外扩（裁到窗口内）。 */
export function listOutline(): Outline {
  return outline(ORIGIN_X - SHADOW_PAD, ORIGIN_Y - SHADOW_PAD, ORIGIN_X + PANEL_W + SHADOW_PAD, ORIGIN_Y + PANEL_H + SHADOW_PAD);
}
