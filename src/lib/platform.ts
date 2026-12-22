import { t, type MsgKey } from "./i18n.svelte";

export const isMac = navigator.userAgent.includes("Mac");

// 动作键随平台换位；呼出快捷键仍记录物理按键。
export const primary = (event: KeyboardEvent | MouseEvent) => isMac ? event.metaKey : event.ctrlKey;
export const secondary = (event: KeyboardEvent | MouseEvent) => isMac ? event.ctrlKey : event.metaKey;

export function normalizePanelKey(mac: boolean, mode: string, hasSelected: boolean,
  event: Pick<KeyboardEvent, "key" | "isComposing" | "keyCode">): string {
  return mac && mode === "quick" && !hasSelected && !event.isComposing && event.keyCode !== 229
    && event.key === "Backspace" ? "Delete" : event.key;
}

// 键帽上的名字随语言变（德语 Ctrl 是 Strg，法语 Delete 是 Suppr）；没列的原样显示。
const KEY_NAMES: Record<string, MsgKey> = {
  ctrl: "key.ctrl", control: "key.ctrl", shift: "key.shift", alt: "key.alt", win: "key.win", super: "key.win", meta: "key.win",
  enter: "key.enter", space: "key.space", backspace: "key.backspace", delete: "key.delete", del: "key.del", esc: "key.esc", escape: "key.esc", tab: "key.tab",
};

export function keyLabel(keys: string, physical = false): string {
  if (!isMac) return keys.split("+").map((part) => {
    const name = KEY_NAMES[part.trim().toLowerCase()];
    return name ? part.replace(part.trim(), t(name)) : part;
  }).join("+");
  const labels: Record<string, string> = {
    ctrl: physical ? "⌃" : "⌘", control: physical ? "⌃" : "⌘",
    alt: "⌥", shift: "⇧", super: "⌘", win: "⌘", meta: "⌘",
    enter: "↩", return: "↩", "↵": "↩", backspace: "⌫", delete: "⌦", del: "⌫",
    tab: "⇥", escape: "⎋", esc: "⎋", space: t("key.space"),
    pageup: "⇞", pgup: "⇞", pagedown: "⇟", pgdn: "⇟", home: "↖", end: "↘",
  };
  return keys.split("+").map((part) => {
    const key = part.trim();
    const named = physical ? key.replace(/^Key([A-Z])$/, "$1").replace(/^Digit([0-9])$/, "$1").replace(/^Backquote$/, "`") : key;
    return labels[named.toLowerCase()] ?? (named === key ? part : named);
  }).join("+").replace(/([⌘⌃⌥⇧])\s*\+\s*/g, "$1");
}

// 快捷键显示的唯一格式化：修饰键统一 Ctrl → Alt → Shift → Win，再接主键；Mac 转符号交给 keyLabel。
const MODIFIER_ORDER = ["control", "ctrl", "alt", "shift", "super", "win"];
const modifierRank = (part: string) => { const at = MODIFIER_ORDER.indexOf(part.toLowerCase()); return at < 0 ? 99 : at; };
export function displayHotkey(value: string): string {
  return keyLabel(value.split("+").filter(Boolean).sort((a, b) => modifierRank(a) - modifierRank(b)).map((part) => part
    .replace(/^control$/i, "Ctrl").replace(/^super$/i, "Win").replace(/^shift$/i, "Shift").replace(/^alt$/i, "Alt")
    .replace(/^Key([A-Z])$/, "$1").replace(/^Digit([0-9])$/, "$1").replace(/^Backquote$/, "`")
    .replace(/^Numpad(.+)$/, (_, key: string) => t("key.numpad", { key })).replace(/^Arrow(Up|Down|Left|Right)$/, (_, side: string) => ({ Up: "↑", Down: "↓", Left: "←", Right: "→" })[side] ?? side))
    .join(" + "), true);
}
