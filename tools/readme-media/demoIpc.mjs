// README 配图专用的内存 Tauri 边界：只喂演示数据给真实面板组件，不触碰剪贴板、按键或真实窗口。
import { clone, merge } from "../ipcTestUtils.mjs";

const query = new URLSearchParams(location.search);
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
const now = Date.now();

let nextId = 1;
const item = (ago, preview, extra = {}) => ({
  id: nextId++, kind: "文本", preview, file_names: [], source: "", copied_ms: now - ago,
  copy_count: 1, partial: false, favorite: false, favorite_position: null, source_name: null, source_icon: null, ...extra,
});
// 演示用的来源图标：简单的字母块，不用真实程序的图标。
const ICONS = { "WeChat.exe": ["微", "#2BA245"], "Code.exe": ["‹›", "#2C7FC0"], "msedge.exe": ["e", "#1B7F8C"], "SnippingTool.exe": ["截", "#8A5BC7"], "Figma.exe": ["F", "#D9583B"], "WINWORD.EXE": ["W", "#2B579A"], "OUTLOOK.EXE": ["O", "#0F6CBD"], "WindowsTerminal.exe": ["›_", "#3A3A3A"], "explorer.exe": ["夹", "#C98A12"] };
const icon = (source) => {
  const [text, color] = ICONS[source] ?? ["?", "#777777"];
  return `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><rect width="40" height="40" rx="9" fill="${color}"/><text x="20" y="27" text-anchor="middle" font-family="Segoe UI, Microsoft YaHei UI" font-size="19" font-weight="600" fill="#fff">${text.replace("‹", "&lt;").replace("›", "&gt;")}</text></svg>`)}`;
};
const from = (source, source_name) => ({ source, source_name, source_icon: icon(source) });

const recent = [
  item(40_000, "周五下午三点，三楼小会议室，记得带投影转接头", from("WeChat.exe", "微信")),
  item(3 * MINUTE, "const items = await history.search(query, { limit: 50 });\nfor (const item of items) {\n  render(item);\n}", from("Code.exe", "Visual Studio Code")),
  item(9 * MINUTE, "https://github.com/eiaao/nianlai/releases", from("msedge.exe", "Microsoft Edge")),
  item(18 * MINUTE, "图片 1920×1080", { kind: "图片", ...from("SnippingTool.exe", "截图工具") }),
  item(26 * MINUTE, "#C8553D", from("Figma.exe", "Figma")),
  item(47 * MINUTE, "季度报告.docx", { kind: "文件", file_names: ["季度报告.docx", "数据附表.xlsx"], ...from("explorer.exe", "文件资源管理器") }),
  item(2 * HOUR, "本周进展：\n1. 搜索支持中文分词，1 万条历史内 15 毫秒返回\n2. 收藏可以加标题和备注\n3. 修复管理员窗口前台时无法打字的问题", from("WINWORD.EXE", "Word")),
  item(3 * HOUR, "hello@example.com", from("OUTLOOK.EXE", "Outlook")),
  item(4 * HOUR, "2026111500342", from("msedge.exe", "Microsoft Edge")),
  item(5 * HOUR, "会议纪要已经发到群里了，大家有空看一下", from("WeChat.exe", "微信")),
  item(DAY + 2 * HOUR, "git switch -c feature/readme-media", from("WindowsTerminal.exe", "终端")),
  item(DAY + 4 * HOUR, "下周一的周会改到线上，会议链接稍后发", from("WeChat.exe", "微信")),
  item(DAY + 6 * HOUR, "https://tauri.app/start/", from("msedge.exe", "Microsoft Edge")),
  item(2 * DAY, "上海市浦东新区世纪大道 100 号 21 层", from("WeChat.exe", "微信")),
  item(2 * DAY + HOUR, "SELECT kind, COUNT(*) FROM items GROUP BY kind;", from("Code.exe", "Visual Studio Code")),
  item(3 * DAY, "#2F6F8F", from("Figma.exe", "Figma")),
  item(3 * DAY + HOUR, "会议室已经订好：周三 10:00–11:00，A305", from("OUTLOOK.EXE", "Outlook")),
  item(4 * DAY, "感谢反馈！这个问题在 0.1.0 里已经修好了，升级后再试试看。", from("msedge.exe", "Microsoft Edge")),
  item(5 * DAY, "cargo test --workspace", from("WindowsTerminal.exe", "终端")),
  item(6 * DAY, "图片 1280×720", { kind: "图片", ...from("SnippingTool.exe", "截图工具") }),
];
const favorites = [
  item(30 * DAY, "上海市浦东新区世纪大道 100 号 21 层 前台转 2103", { favorite: true, favorite_position: 1, title: "公司地址", note: "寄快递用", ...from("WeChat.exe", "微信") }),
  item(40 * DAY, "祝好，\n张明\n产品设计 · 拈来团队", { favorite: true, favorite_position: 2, title: "邮件签名", ...from("OUTLOOK.EXE", "Outlook") }),
  item(50 * DAY, "收到，我看一下，稍后回复你。", { favorite: true, favorite_position: 3, title: "常用回复", ...from("WeChat.exe", "微信") }),
  item(60 * DAY, "9 1310 0000 7178 8888 X", { favorite: true, favorite_position: 4, title: "税号", ...from("msedge.exe", "Microsoft Edge") }),
];
// 英文 README 的配图：同样的条目换成英文内容。
if (query.get("lang") === "en-US") {
  const texts = ["Friday 3 pm, small meeting room on the third floor. Bring the projector adapter", null, null, "Image 1920×1080", null, "Quarterly report.docx",
    "Progress this week:\n1. Search returns in 15 ms across 10,000 items\n2. Favorites can have a title and a note\n3. Fixed typing when an administrator window is in front", null, null,
    "The meeting notes are in the group chat, have a look when you can", null, "Monday's meeting moves online, link to follow", null, "100 Century Avenue, Floor 21, Pudong, Shanghai", null, null,
    "Room booked: Wednesday 10:00–11:00, A305", "Thanks for the report! This is fixed in 0.1.0, please update and try again.", null, "Image 1280×720"];
  texts.forEach((text, index) => { if (text) recent[index].preview = text; });
  recent[5].file_names = ["Quarterly report.docx", "Data tables.xlsx"];
  [["100 Century Avenue, Floor 21, Pudong, Shanghai. Ask for 2103 at the front desk", "Office address", "For deliveries"], ["Best regards,\nMing Zhang\nProduct design, Nianlai team", "Email signature"], ["Got it. I'll take a look and get back to you.", "Quick reply"], ["9 1310 0000 7178 8888 X", "Tax ID"]]
    .forEach(([preview, title, note = null], index) => Object.assign(favorites[index], { preview, title, note }));
  const names = { "微信": ["WeChat", "W"], "截图工具": ["Snipping Tool", "S"], "文件资源管理器": ["File Explorer", "E"], "终端": ["Terminal", "›_"] };
  for (const entry of [...recent, ...favorites]) {
    const name = names[entry.source_name];
    if (!name) continue;
    ICONS[entry.source] = [name[1], ICONS[entry.source][1]];
    Object.assign(entry, { source_name: name[0], source_icon: icon(entry.source) });
  }
}
const scenario = query.get("scenario");
if (scenario === "empty-favorites") favorites.length = 0;
if (scenario === "code") recent[1].preview = "setTimeout(() => loadConfig(), 200)";
if (scenario === "long-hits") {
  recent[0].preview = "needle 在开头";
  recent[1].preview = `cmd.exe /c "pnpm tauri build --no-bundle" && cp target/release/needle.exe release/`;
  recent[2].preview = "https://github.com/eiaao/nianlai/pull/81/files?short_path=abcdef0123456789&name=needle#diff-3fa1d0a7";
  recent[3] = { ...recent[3], kind: "文本", preview: `${"这一段写得很长。\n".repeat(60)}farword 在这里\n${"后面还有。\n".repeat(30)}` };
}
const all = [...recent, ...favorites];
const calls = [];
const deleted = [];

let settings = {
  hotkey: "Ctrl+`", theme: query.get("theme") ?? "light",
  feedback: { motion: query.get("motion") ?? "soft", follow_system: false },
  interaction: { placement: "caret", click: "paste", middle_click: "text" },
  capture: { excluded_apps: [], sensitive_off: [], sensitive_on: [], text: true, rich_text: true, images: true, files: true, max_text_kb: 2048, transient: false, transient_ms: 1000 },
  snapshots: { max_mb: 1024 }, history: { reuse_to_top: true },
  guide: { version: 1, phase: "completed", baseline_ms: null, baseline_total: 0, sample_id: null, cards_dealt: true, dismissed: ["t1", "t2", "t3", "t4"] },
};
if (scenario === "tips") settings.guide.dismissed = [];
const history = () => ({ items: clone(scenario === "old" ? recent : all), total: 2318, recording: true, last_recorded_ms: now - 40_000, store_status: null });
let session = 10;
const listeners = new Map();

function picture(id) {
  // 演示用的“截图”：一张简单的风景插画，避免把任何真实截图放进 README。
  const warm = id % 2 === 0;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="640" height="360" viewBox="0 0 640 360">
    <defs><linearGradient id="s" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${warm ? "#F6C28B" : "#9CC9E8"}"/><stop offset="1" stop-color="${warm ? "#F3E2C7" : "#E4F1F7"}"/></linearGradient></defs>
    <rect width="640" height="360" fill="url(#s)"/>
    <circle cx="470" cy="110" r="46" fill="${warm ? "#E9734E" : "#FFF6D8"}"/>
    <path d="M0 260 L120 170 L230 245 L340 150 L470 250 L640 180 L640 360 L0 360 Z" fill="${warm ? "#B9714F" : "#5C8DA8"}"/>
    <path d="M0 300 L160 230 L300 290 L450 220 L640 290 L640 360 L0 360 Z" fill="${warm ? "#7C4A36" : "#2F5D75"}"/>
  </svg>`;
  return `data:image/svg+xml;base64,${btoa(svg)}`;
}

function emit(name, payload = {}) {
  for (const handler of [...(listeners.get(name) ?? [])]) handler({ event: name, payload: clone(payload) });
}

export async function invoke(command, args = {}) {
  if (scenario && ["paste_item", "start_queue", "set_favorite", "delete_item", "delete_items", "set_favorites", "edit_item", "undo_delete", "open_settings"].includes(command)) {
    calls.push({ command, ...clone(args) });
  }
  switch (command) {
    case "start_search": emit("panel:mode", { session, mode: "search" }); return;
    case "set_favorite": {
      const entry = all.find((item) => item.id === args.id);
      if (!entry) return null;
      entry.favorite = args.favorite;
      entry.favorite_position = args.favorite ? favorites.length + 1 : null;
      if (args.favorite) favorites.push(entry);
      else favorites.splice(favorites.indexOf(entry), 1);
      return clone(entry);
    }
    case "delete_item": {
      const index = all.findIndex((item) => item.id === args.id);
      if (index < 0) return false;
      deleted.push([index, all.splice(index, 1)[0]]);
      return true;
    }
    case "undo_delete": {
      if (!deleted.length) return null;
      const [index, entry] = deleted.pop();
      all.splice(index, 0, entry);
      return { item: clone(entry), count: 1, edited: false };
    }
    case "delete_items": {
      const removed = args.ids.filter((id) => all.some((item) => item.id === id && !item.favorite));
      for (const id of removed) { const index = all.findIndex((item) => item.id === id); deleted.push([index, all.splice(index, 1)[0]]); }
      return removed;
    }
    case "edit_item": {
      const entry = all.find((item) => item.id === args.id);
      if (!entry) return null;
      entry.preview = args.text; entry.kind = "文本";
      return { item: clone(entry), removed: [], changed: true };
    }
    case "transform_text": return args.transform === "upper" ? args.text.toUpperCase() : args.text.split(/\n+/).map((line) => line.trim()).join("");
    case "get_language": return { current: new URLSearchParams(location.search).get("lang") ?? "zh-CN", choices: [{ tag: "zh-CN", name: "简体中文" }, { tag: "en-US", name: "English" }] };
    case "get_settings": return clone(settings);
    case "set_settings": settings = merge(settings, clone(args.settings)); emit("settings:changed", clone(settings)); return clone(settings);
    case "get_history": return history();
    case "get_favorites": return clone(favorites);
    case "search_history": {
      const words = String(args.query).trim().toLowerCase().split(/\s+/).filter(Boolean);
      const hits = all.filter((entry) => words.every((word) => `${entry.title ?? ""} ${entry.preview} ${entry.file_names.join(" ")}`.toLowerCase().includes(word)));
      const filter = args.filter ?? {};
      if (args.query === "慢") await new Promise((done) => setTimeout(done, 400));
      return { request_id: args.requestId, has_more: false, items: clone(hits.filter((item) =>
        (!filter.source || filter.source === item.source) && (!filter.kind || filter.kind === item.kind)
        && item.copied_ms >= (filter.since_ms ?? 0) && item.copied_ms < (filter.before_ms ?? Infinity))) };
    }
    case "get_image": {
      const found = all.find((entry) => entry.id === args.id);
      if (!found || found.kind !== "图片") return null;
      const [width, height] = (/(\d+)\s*×\s*(\d+)/.exec(found.preview) ?? [0, 1920, 1080]).slice(1).map(Number);
      // 地址后面带上要的尺寸，测试据此认出显示的是小图还是清楚的那张。
      return { url: `${picture(found.id)}#${args.max ?? "original"}`, width, height, bytes: 412_000 };
    }
    case "get_thumbnail": return null;
    case "get_full_text": {
      const found = all.find((entry) => entry.id === args.id);
      return found ? { text: found.preview, total: [...found.preview].length, shown: [...found.preview].length } : null;
    }
    case "get_file_paths": {
      const found = all.find((entry) => entry.id === args.id);
      return found ? found.file_names.map((name) => ({ path: `D:\\工作\\${name}`, state: "present" })) : null;
    }
    case "get_hotkey_status": return { requested: settings.hotkey, active: settings.hotkey, error: null, detail: null, warning: null, overridden: false, disabled: false };
    case "hide_panel": emit("panel:hidden", { session: args.session }); return;
    default: return null;
  }
}
/** 演示图标直接是 data 地址，不经过 asset 协议。 */
export const convertFileSrc = (path) => path;
export function listen(name, handler) {
  const handlers = listeners.get(name) ?? new Set();
  handlers.add(handler);
  listeners.set(name, handlers);
  return Promise.resolve(() => { handlers.delete(handler); if (!handlers.size) listeners.delete(name); });
}
export function emitTo(_target, name, payload) { emit(name, payload); return Promise.resolve(); }
export function getVersion() { return Promise.resolve("0.1.0"); }
export function getCurrentWindow() { return { close: () => Promise.resolve() }; }

export const demoApi = {
  calls: () => clone(calls),
  emit,
  show: () => {
    const payload = { session: ++session, interaction: "quick", manualPaste: scenario === "manual", foregroundRevision: 1, hotkeyToShowMs: 1, history: history(), guide: clone(settings.guide) };
    emit("panel:shown", payload);
    return payload.session;
  },
  session: () => session,
  ready: () => listeners.has("panel:shown") && listeners.has("panel:key"),
};
