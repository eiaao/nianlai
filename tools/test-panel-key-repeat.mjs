// 仓库根目录运行：node tools/test-panel-key-repeat.mjs
// 编译真实 PanelState；仅 IPC 与键盘事件对象为内存替身，不调用 Tauri、剪贴板或系统输入。
import assert from "node:assert/strict";
import test from "node:test";
import { existsSync, mkdtempSync, readFileSync, rmdirSync, unlinkSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const require = createRequire(import.meta.url);
const { compileModule } = require("svelte/compiler");
const ts = require("typescript");

const transpile = (path) => ts.transpileModule(readFileSync(join(root, path), "utf8"), {
  compilerOptions: { target: ts.ScriptTarget.ESNext, module: ts.ModuleKind.ESNext },
}).outputText;

async function compilePanel(userAgent = "Windows NT 10.0") {
  const temporaryBase = resolve(tmpdir());
  const temporary = mkdtempSync(join(temporaryBase, "nianlai-panel-key-repeat-"));
  const ipcPath = join(temporary, "ipc.mjs");
  const compiledPath = join(temporary, "state.svelte.mjs");
  const preferencesPath = join(temporary, "preferences.mjs");
  const cardsPath = join(temporary, "cards.mjs");
  const guideCardsPath = join(temporary, "guideCards.mjs");
  const panelActionsPath = join(temporary, "panelActions.mjs");
  const platformPath = join(temporary, "platform.mjs");
  const cleanup = () => {
    assert.equal(dirname(temporary), temporaryBase);
    assert.ok(basename(temporary).startsWith("nianlai-panel-key-repeat-"));
    // 只删除本次创建的几个文件和空目录，不递归清理任何路径。
    for (const path of [compiledPath, preferencesPath, cardsPath, guideCardsPath, panelActionsPath, platformPath, ipcPath]) if (existsSync(path)) unlinkSync(path);
    rmdirSync(temporary);
    assert.equal(existsSync(temporary), false);
  };
  try {
    writeFileSync(ipcPath, `
export const calls = [];
let rejectNext = false;
let rejectSearch = false;
let pendingPaste = null;
let rejectQueue = false;
let rejectMutation = false;
let rejectHistorySearch = false;
let rejectHistoryRead = false;
let rejectSubscription = false;
const handlers = new Map();
export const previewKeys = [];
export async function setPreviewKeys(open) { previewKeys.push(open); }
export async function copySelection(id, text) { calls.push({ command: "copySelection", id, text }); if (rejectMutation) { rejectMutation = false; throw new Error("模拟复制失败"); } }
export function reset() { calls.length = 0; previewKeys.length = 0; rejectNext = false; rejectSearch = false; rejectQueue = false; rejectMutation = false; rejectHistorySearch = false; rejectHistoryRead = false; rejectSubscription = false; pendingPaste = null; handlers.clear();
  store.history = null; store.favorites = []; store.deletable = true; store.undoable = null; store.favoriteMissing = false; store.pages = []; store.kept = []; store.fullText = null; store.edited = null; }
export function rejectNextPaste() { rejectNext = true; }
export function rejectNextQueue(reason = true) { rejectQueue = reason; }
export function rejectNextSearch() { rejectSearch = true; }
export function rejectNextMutation() { rejectMutation = true; }
export function rejectNextHistorySearch() { rejectHistorySearch = true; }
export function rejectNextHistoryRead() { rejectHistoryRead = true; }
export function rejectNextSubscription() { rejectSubscription = true; }
export function deferNextPaste() {
  let resolve, reject;
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  pendingPaste = promise;
  return { resolve, reject };
}
export async function pasteItem(session, id, mode, selection) {
  calls.push({ command: "pasteItem", session, id, mode, ...(selection ? { selection } : {}) });
  if (rejectNext) { rejectNext = false; throw new Error("模拟 IPC 失败"); }
  const pending = pendingPaste;
  pendingPaste = null;
  if (pending) await pending;
}
export async function hidePanel(session) { calls.push({ command: "hidePanel", session }); }
export async function startQueue(session, ids, automatic, mode, selection) {
  calls.push({ command: "startQueue", session, ids, automatic, mode, ...(selection ? { selection } : {}) });
  if (rejectQueue) { const reason = rejectQueue; rejectQueue = false; throw typeof reason === "string" ? reason : new Error("模拟队列 IPC 失败"); }
}
export async function cancelQueue(session) { calls.push({ command: "cancelQueue", session }); }
export async function setHitRegions() {}
export async function retryActivation(session) { calls.push({ command: "retryActivation", session }); }
export async function startSearch(session) {
  calls.push({ command: "startSearch", session });
  if (rejectSearch) { rejectSearch = false; throw new Error("模拟搜索切换失败"); }
}
// 交互优化（收藏、删除、撤销）用的可控替身；默认 getHistory 返回 null，启动预热直接跳过，不影响旧用例。
export const store = { history: null, favorites: [], deletable: true, undoable: null, favoriteMissing: false, pages: [], kept: [], fullText: null, edited: null };
export async function getHistory() { if (rejectHistoryRead) { rejectHistoryRead = false; throw new Error("模拟读取失败"); } return store.history; }
export async function getFavorites() { return store.favorites; }
export async function setFavorite(id, favorite) {
  calls.push({ command: "setFavorite", id, favorite });
  if (rejectMutation) { rejectMutation = false; throw new Error("模拟收藏保存失败"); }
  if (store.favoriteMissing) return null;
  return { id, kind: "文本", preview: "合成条目", file_names: [], source: "合成来源", copied_ms: 0, copy_count: 1, partial: false,
    favorite, favorite_position: favorite ? 9 : null };
}
export async function deleteItem(id) { calls.push({ command: "deleteItem", id }); if (rejectMutation) { rejectMutation = false; throw new Error("模拟删除失败"); } return store.deletable; }
export async function undoDelete() {
  calls.push({ command: "undoDelete" });
  if (rejectMutation) { rejectMutation = false; throw new Error("模拟撤销失败"); }
  return store.undoable ? { item: { ...(store.history?.items.find((item) => item.id === store.undoable) ?? {}), id: store.undoable, favorite: false }, count: 1, edited: false } : null;
}
export async function deleteItems(ids) { calls.push({ command: "deleteItems", ids }); return ids.filter((id) => !store.kept.includes(id)); }
export async function setFavorites(ids, favorite) { calls.push({ command: "setFavorites", ids, favorite }); return Promise.all(ids.map(async (id) => ({ ...(await setFavorite(id, favorite)) }))); }
export async function editItem(id, text) {
  calls.push({ command: "editItem", id, text });
  if (rejectMutation) { rejectMutation = false; throw "磁盘满了，腾点地方再试"; }
  return store.edited;
}
export async function searchHistory(query, requestId, filter) {
  calls.push({ command: "searchHistory", query, requestId, ...(filter?.after ? { after: filter.after } : {}) });
  if (rejectHistorySearch) { rejectHistorySearch = false; throw new Error("模拟搜索失败"); }
  // 翻页请求按顺序取预先放好的下一页。
  if (filter?.after && store.pages.length) return { request_id: requestId, ...store.pages.shift() };
  return { request_id: requestId, items: [] };
}
// 面板里的其余 IPC 调用不再用 ?. 兜底，替身补全为无副作用的空实现。
export async function getSettings() { return null; }
export async function openSettings(page) { calls.push({ command: "openSettings", ...(page ? { page } : {}) }); }
export async function getFilePaths() { return null; }
export async function getImage() { return null; }
export async function getFullText() { return store.fullText === null ? null : { text: store.fullText, total: store.fullText.length, shown: store.fullText.length }; }
export async function frontendReady() {}
export async function reportPainted() {}
export async function searchReady() {}
export async function appVersion() { return "0.0.0-test"; }
const subscribe = (name) => async (handler) => { if (rejectSubscription) { rejectSubscription = false; throw new Error("模拟订阅失败"); } handlers.set(name, handler); return () => handlers.delete(name); };
export const onPanelShown = subscribe("shown");
export const onPanelInteraction = subscribe("interaction");
export const onForegroundRevision = subscribe("foreground-revision");
export const onPanelKey = subscribe("key");
export const onHistoryChanged = subscribe("history-changed");
export const onPanelMode = subscribe("mode");
export const onPanelHidden = subscribe("hidden");
export const onQueueChanged = subscribe("queue");
export const onPanelTiming = subscribe("timing");
export const onPanelError = subscribe("error");
export const onPasteResult = subscribe("paste-result");
export function emit(name, payload) { return handlers.get(name)?.(payload); }
`);
    const source = readFileSync(join(root, "src/lib/state.svelte.ts"), "utf8");
    const stripped = ts.transpileModule(source, {
      compilerOptions: { target: ts.ScriptTarget.ESNext, module: ts.ModuleKind.ESNext, useDefineForClassFields: true },
    }).outputText;
    // Node 的 svelte 入口默认走服务端；这里的 tick/untrack 使用浏览器入口同一份客户端实现。
    const clientUrl = pathToFileURL(require.resolve("svelte/internal/client")).href;
    const imports = new Map([
      ["svelte/internal/client", clientUrl],
      ["svelte", clientUrl],
      ["./ipc", pathToFileURL(ipcPath).href],
      ["./preferences", pathToFileURL(preferencesPath).href],
      ["./cards", pathToFileURL(cardsPath).href],
      ["./guideCards", pathToFileURL(guideCardsPath).href],
      ["./panelActions", pathToFileURL(panelActionsPath).href],
      ["./platform", pathToFileURL(platformPath).href],
    ]);
    writeFileSync(cardsPath, transpile("src/lib/cards.ts"));
    writeFileSync(guideCardsPath, transpile("src/lib/guideCards.ts").replace('"./platform"', JSON.stringify(pathToFileURL(platformPath).href)));
    writeFileSync(panelActionsPath, transpile("src/lib/panelActions.ts"));
    writeFileSync(platformPath, `const navigator = { userAgent: ${JSON.stringify(userAgent)} };\n` + transpile("src/lib/platform.ts"));
    // 真实的 preferences.ts 一并转译，面板与设置页用同一份偏好映射。
    writeFileSync(preferencesPath, ts.transpileModule(readFileSync(join(root, "src/lib/preferences.ts"), "utf8"), {
      compilerOptions: { target: ts.ScriptTarget.ESNext, module: ts.ModuleKind.ESNext },
    }).outputText);
    const compiled = compileModule(stripped, { filename: "state.svelte.js", generate: "client", dev: false }).js.code
      .replace(/(from\s+)(["'])(svelte\/internal\/client|svelte|\.\/ipc|\.\/preferences|\.\/cards|\.\/guideCards|\.\/panelActions|\.\/platform)\2/g,
        (_, prefix, _quote, specifier) => prefix + JSON.stringify(imports.get(specifier)));
    writeFileSync(compiledPath, compiled);
    const { PanelState } = await import(pathToFileURL(compiledPath).href);
    const ipc = await import(pathToFileURL(ipcPath).href);
    const cards = await import(pathToFileURL(cardsPath).href);
    return { PanelState, ipc, cards, cleanup };
  } catch (error) {
    cleanup();
    throw error;
  }
}

const submissions = [
  { name: "Enter", key: "Enter", mode: "paste", index: 1 },
  { name: "Shift+Enter", key: "Enter", shiftKey: true, mode: "copy", index: 1 },
  { name: "Ctrl+Enter", key: "Enter", ctrlKey: true, mode: "text", index: 1 },
  ...Array.from({ length: 9 }, (_, index) => ({ name: `Ctrl+${index + 1}`, key: String(index + 1), ctrlKey: true, mode: "paste", index })),
];

function keyboard(panel, options, type) {
  const event = {
    type, isTrusted: true, timeStamp: performance.now(),
    key: options.key, keyCode: options.key === "Enter" ? 13 : 0,
    code: /^[1-9]$/.test(options.key) ? `Digit${options.key}` : options.key, location: 0,
    ctrlKey: false, altKey: false, metaKey: false, shiftKey: false,
    repeat: false, isComposing: false, target: panel.input, defaultPrevented: false,
    ...options,
    preventDefault() { this.defaultPrevented = true; },
  };
  panel[type](event);
  return event;
}
const keydown = (panel, options) => keyboard(panel, options, "keydown");
const keyup = (panel, options) => keyboard(panel, options, "keyup");

function click(options = {}) {
  return { type: "click", isTrusted: true, timeStamp: performance.now(), button: 0, detail: 1, ...options };
}

const items = () => Array.from({ length: 9 }, (_, index) => ({
  id: 101 + index, kind: "文本", preview: "合成条目", file_names: [], source: "合成来源",
  copied_ms: 0, copy_count: 1, partial: false,
}));
const shown = (options = {}) => ({
  session: 37, interaction: "quick", foregroundRevision: 3, hotkeyToShowMs: 1,
  history: { items: items(), total: 9, recording: true, last_recorded_ms: null, store_status: null }, ...options,
});

test("macOS 面板使用真实平台分支", async (suite) => {
  const { PanelState, ipc, cleanup } = await compilePanel("Macintosh");
  suite.after(cleanup);

  await suite.test("搜索删空后重复 Backspace 不会删除牌，快速模式仍可删除", async (context) => {
    const { panel } = await activatedSearch(context, PanelState, ipc);
    panel.query = "字";
    keydown(panel, { key: "Backspace" });
    panel.query = "";
    keyup(panel, { key: "Backspace" });
    for (const repeat of [false, true]) keydown(panel, { key: "Backspace", repeat });
    keyup(panel, { key: "Backspace" });
    keydown(panel, { key: "Backspace", metaKey: true });
    keyup(panel, { key: "Backspace", metaKey: true });
    keyup(panel, { key: "Meta" });
    await flush();
    assert.equal(panel.mode, "search");
    assert.equal(ipc.calls.some((call) => call.command === "deleteItem"), false);
    panel.mode = "quick";
    for (const event of [{ isComposing: true }, { keyCode: 229 }]) {
      keydown(panel, { key: "Backspace", ...event });
      keyup(panel, { key: "Backspace" });
    }
    panel.composing = true;
    keydown(panel, { key: "Backspace" });
    keyup(panel, { key: "Backspace" });
    panel.composing = false;
    panel.compositionEnded = performance.now();
    keydown(panel, { key: "Backspace" });
    keyup(panel, { key: "Backspace" });
    assert.equal(ipc.calls.some((call) => call.command === "deleteItem"), false);
    panel.compositionEnded = -Infinity;
    keydown(panel, { key: "Backspace" });
    keyup(panel, { key: "Backspace" });
    await flush();
    assert.equal(ipc.calls.filter((call) => call.command === "deleteItem").length, 1);
  });

  for (const held of ["ArrowRight", "Shift"]) {
    await suite.test(`释放 Command 不清除仍按住的 ${held}`, async (context) => {
      const { panel } = await activatedPanel(context, PanelState, ipc);
      if (held === "ArrowRight") keydown(panel, { key: held });
      keydown(panel, { key: "Meta", metaKey: true });
      keydown(panel, { key: "Enter", metaKey: true });
      if (held === "Shift") keydown(panel, { key: held, shiftKey: true, metaKey: true });
      keyup(panel, { key: "Meta", shiftKey: held === "Shift" });
      assert.deepEqual(ipc.calls, []);
      keyup(panel, { key: held });
      assert.equal(ipc.calls.filter((call) => call.command === "pasteItem").length, 1);
      assert.equal(ipc.calls[0].mode, "text");
    });
  }

  await suite.test("Command 数字在省略主键 keyup 时仍能在 Command 释放后取用", async (context) => {
    const { panel } = await activatedSearch(context, PanelState, ipc);
    keydown(panel, { key: "1", metaKey: true });
    assert.deepEqual(ipc.calls, []);
    keyup(panel, { key: "Meta" });
    assert.equal(ipc.calls[0].command, "pasteItem");
    assert.equal(ipc.calls[0].id, 101);
  });

  await suite.test("一起粘贴直接交给后端决定权限降级", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    keydown(panel, { key: " ", code: "Space" });
    keyup(panel, { key: " ", code: "Space" });
    keydown(panel, { key: "Enter" });
    keyup(panel, { key: "Enter" });
    await flush();
    assert.deepEqual(ipc.calls, [{ command: "startQueue", session: 37, ids: [102], automatic: true, mode: "paste" }]);
  });

  await suite.test("终态权限降级显示已复制且不恢复输入", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    ipc.emit("error", { session: 37, message: "已停止", close_only: true });
    ipc.emit("paste-result", pasteResult({ paste_result: "copied_only", reason: "mac_accessibility_required", hint_dwell_ms: 3000 }));
    assert.equal(panel.interaction, "close_only");
    assert.equal(panel.feedback.title, "已复制");
    assert.equal(panel.feedback.accessibility, true);
    keydown(panel, { key: "Enter" });
    keyup(panel, { key: "Enter" });
    assert.deepEqual(ipc.calls, []);
  });

  await suite.test("自身目标队列只显示复制提示，终态仍拒绝其他迟到结果", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    ipc.emit("error", { session: 37, message: "已停止", close_only: true });
    ipc.emit("paste-result", pasteResult({ paste_result: "copied_only", reason: "target_changed", hint_dwell_ms: 3000 }));
    assert.equal(panel.feedback, null);
    ipc.emit("paste-result", pasteResult({ paste_result: "copied_only", reason: "target_is_self", hint_dwell_ms: 3000, hint_message: "已复制。点一下要贴的地方，再按 Ctrl+V" }));
    assert.equal(panel.interaction, "close_only");
    assert.equal(panel.message, "已复制。点一下要贴的地方，再按 ⌘V");
    assert.equal(panel.feedback.detail, panel.message);
    assert.equal(!!panel.feedback.accessibility, false);
    ipc.emit("paste-result", pasteResult({ paste_result: "native_submission_unknown" }));
    keydown(panel, { key: "Enter" });
    keyup(panel, { key: "Enter" });
    assert.equal(panel.interaction, "close_only");
    assert.equal(panel.message, "已复制。点一下要贴的地方，再按 ⌘V");
    assert.deepEqual(ipc.calls, []);
  });

  await suite.test("面板阻止 Command W 与 H 的 WebView 默认动作", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    for (const key of ["w", "h"]) assert.equal(keydown(panel, { key, metaKey: true }).defaultPrevented, true);
    assert.deepEqual(ipc.calls, []);
  });

  for (const message of ["Error: Return", "invalid field 'Home'"]) {
    await suite.test(`后端错误和未知提示保留原文：${message}`, async (context) => {
      const { panel } = await activatedPanel(context, PanelState, ipc);
      ipc.emit("error", { session: 37, message });
      assert.equal(panel.message, message);
      ipc.emit("paste-result", pasteResult({ paste_result: "copied_only", reason: "target_changed", hint_dwell_ms: 3000, hint_message: message }));
      assert.equal(panel.feedback.detail, message);
      assert.equal(panel.message, message);
    });
  }
});

test("通用终止反馈只恢复当前隐藏会话的关闭提示", async (suite) => {
  const { PanelState, ipc, cleanup } = await compilePanel();
  suite.after(cleanup);

  for (const message of ["剪贴板刚被改过，这次没贴。再呼出一次", "不确定贴上没有，先看一眼，别贴两遍"]) {
    await suite.test(message, async (context) => {
      const { panel, focusCalls } = await createPanel(context, PanelState, ipc);
      const beforeFocus = focusCalls();
      ipc.emit("hidden", { session: 37 });
      ipc.emit("shown", shown({ interaction: "close_only", terminal_feedback: true }));
      ipc.emit("error", { session: 37, close_only: true, message });
      assert.equal(panel.visible, true);
      assert.equal(panel.session, 37);
      assert.equal(panel.interaction, "close_only");
      assert.equal(panel.message, message);
      assert.equal(panel.filtered.length, 0);
      assert.equal(panel.locked, true);
      assert.equal(focusCalls(), beforeFocus);
      keydown(panel, { key: "Enter" });
      keyup(panel, { key: "Enter" });
      await panel.choose(1, "paste", click());
      panel.searchPointer({ preventDefault() {} });
      ipc.emit("interaction", { session: 37, interaction: "activated" });
      ipc.emit("shown", shown({ interaction: "close_only", terminal_feedback: true }));
      assert.equal(panel.interaction, "close_only");
      assert.equal(panel.message, message);
      assert.deepEqual(ipc.calls, []);
      panel.close();
      assert.deepEqual(ipc.calls, [{ command: "hidePanel", session: 37 }]);
      ipc.emit("hidden", { session: 37 });
      ipc.emit("shown", shown({ interaction: "close_only", terminal_feedback: true }));
      assert.equal(panel.visible, false, "已关闭的终止提示不能被同会话重复事件重新打开");
      ipc.emit("shown", shown({ session: 38 }));
      assert.equal(panel.visible, true);
      assert.equal(panel.interaction, "quick");
      assert.equal(panel.session, 38);
    });
  }

  await suite.test("可见会话、未标记显示和非终止交互不能使用受限恢复", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.message = "当前选择";
    ipc.emit("shown", shown({ interaction: "close_only", terminal_feedback: true }));
    assert.equal(panel.interaction, "quick");
    assert.equal(panel.message, "当前选择");
    assert.equal(panel.selected, 1);
    ipc.emit("hidden", { session: 37 });
    for (const options of [
      { interaction: "close_only" },
      { terminal_feedback: true, interaction: "quick" },
      { terminal_feedback: true, interaction: "close_only", session: 36 },
      { terminal_feedback: true, interaction: "close_only", session: 38 },
    ]) ipc.emit("shown", shown(options));
    assert.equal(panel.visible, false);
    assert.equal(panel.session, 37);
  });

  await suite.test("新会话和取消后的隐藏状态不接受迟到旧反馈", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    ipc.emit("hidden", { session: 37 });
    ipc.emit("error", { session: 37, close_only: true, message: "取消后的错误" });
    assert.equal(panel.visible, false);
    ipc.emit("shown", shown({ session: 38 }));
    panel.message = "新会话";
    ipc.emit("shown", shown({ interaction: "close_only", terminal_feedback: true }));
    ipc.emit("error", { session: 37, close_only: true, message: "旧反馈" });
    assert.equal(panel.visible, true);
    assert.equal(panel.session, 38);
    assert.equal(panel.interaction, "quick");
    assert.equal(panel.message, "新会话");
    ipc.emit("hidden", { session: 38 });
    ipc.emit("shown", shown({ interaction: "close_only", terminal_feedback: true }));
    assert.equal(panel.visible, false);
  });
});

test("Activated DOM 快速取用、焦点准备与自然搜索输入", async (suite) => {
  const { PanelState, ipc, cleanup } = await compilePanel();
  suite.after(cleanup);
  const actions = submissions.filter((action) => action.key === "Enter" || Number(action.key) <= 7).map((action) => action.name.startsWith("Ctrl+") && action.key !== "Enter"
    ? { ...action, name: action.key, ctrlKey: false } : action);
  const expected = (action) => ({ command: "pasteItem", session: 37, id: 101 + action.index, mode: action.mode });

  await suite.test("Activated DOM 单牌 releaseDomChoice 对实际负数 id 零 IPC", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    const negative = { ...items()[0], id: -1, preview: "伪造负数项" };
    panel.history = { ...panel.history, items: [negative, ...items()] };
    panel.recentIds = [-1, ...items().map((item) => item.id)];
    panel.selected = 0;
    keydown(panel, { key: "Enter", code: "Enter" });
    assert.equal(panel.pendingDom?.id, -1, "确实构造了 Activated DOM 单牌提交");
    keyup(panel, { key: "Enter", code: "Enter" });
    assert.deepEqual(ipc.calls, []);
    assert.equal(panel.notice, "新手牌是说明，贴不出去");
  });

  await suite.test("Activated DOM 实际含负数 id 的 queue 在 releaseDomChoice 前零 IPC", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    const negative = { ...items()[0], id: -1, preview: "伪造负数队列项" };
    panel.history = { ...panel.history, items: [negative, ...items()] };
    panel.recentIds = [-1, ...items().map((item) => item.id)];
    panel.stack = [negative, items()[0]];
    keydown(panel, { key: "Enter", code: "Enter", ctrlKey: true, shiftKey: true });
    assert.deepEqual(panel.pendingDom?.queueIds, [-1, 101], "确实构造了含负数 ID 的 queue 提交");
    keyup(panel, { key: "Enter", code: "Enter", ctrlKey: true, shiftKey: true });
    keyup(panel, { key: "Shift", code: "ShiftLeft", ctrlKey: true });
    keyup(panel, { key: "Control", code: "ControlLeft" });
    assert.deepEqual(ipc.calls, []);
    assert.equal(panel.notice, "新手牌是说明，贴不出去");
  });

  for (const action of actions) {
    await suite.test(`${action.name} 固定首次按下的条目和模式，等确认键及修饰键真实松开`, async (context) => {
      const { panel } = await activatedPanel(context, PanelState, ipc);
      const event = keydown(panel, action);
      assert.equal(event.defaultPrevented, true);
      assert.deepEqual(ipc.calls, []);
      keyup(panel, action);
      if (action.ctrlKey || action.shiftKey) {
        assert.deepEqual(ipc.calls, [], "Enter 已松开但修饰键仍下按时不能归还前台");
        keyup(panel, { key: action.ctrlKey ? "Control" : "Shift", code: action.ctrlKey ? "ControlLeft" : "ShiftLeft" });
      }
      assert.deepEqual(ipc.calls, [expected(action)]);
    });
  }

  await suite.test("重复按下不替换选择，只有重复事件的键不能单独提交", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    keydown(panel, { key: "Enter", repeat: true });
    keyup(panel, { key: "Enter" });
    assert.deepEqual(ipc.calls, []);
    keydown(panel, { key: "Enter" });
    panel.selected = 6;
    keydown(panel, { key: "Enter", repeat: true });
    keyup(panel, { key: "Enter" });
    assert.deepEqual(ipc.calls, [{ command: "pasteItem", session: 37, id: 102, mode: "paste" }]);
  });

  await suite.test("不可信事件、无按下的抬起及不同 code 不能提交", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    keyup(panel, { key: "Enter" });
    keydown(panel, { key: "Enter", isTrusted: false });
    keyup(panel, { key: "Enter" });
    assert.deepEqual(ipc.calls, []);
    keydown(panel, { key: "Enter" });
    keyup(panel, { key: "Enter", code: "NumpadEnter" });
    keyup(panel, { key: "Enter", isTrusted: false });
    assert.deepEqual(ipc.calls, []);
    keyup(panel, { key: "Enter" });
    assert.deepEqual(ipc.calls, [{ command: "pasteItem", session: 37, id: 102, mode: "paste" }]);
  });

  await suite.test("按下后列表变化仍绑定原条目，条目移除时取消", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    keydown(panel, { key: "Enter" });
    panel.history = { ...panel.history, items: items().reverse() };
    keyup(panel, { key: "Enter" });
    assert.deepEqual(ipc.calls, [{ command: "pasteItem", session: 37, id: 102, mode: "paste" }]);
    panel.busy = false;
    keydown(panel, { key: "1" });
    panel.history = { ...panel.history, items: [] };
    keyup(panel, { key: "1" });
    assert.equal(ipc.calls.length, 1);
  });

  await suite.test("方向和翻页键允许重复导航，确认还要等待其它已观察键抬起", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    keydown(panel, { key: "ArrowDown" });
    keydown(panel, { key: "ArrowDown", repeat: true });
    assert.equal(panel.selected, 3, "按下和重复各走一条");
    keydown(panel, { key: "End" });
    keyup(panel, { key: "End" });
    assert.equal(panel.selected, 8, "End 到最后一条");
    keydown(panel, { key: "Home" });
    keyup(panel, { key: "Home" });
    keydown(panel, { key: "ArrowDown" });
    assert.equal(panel.selected, 1);
    keydown(panel, { key: "Enter" });
    keyup(panel, { key: "Enter" });
    assert.deepEqual(ipc.calls, []);
    keyup(panel, { key: "ArrowDown" });
    assert.deepEqual(ipc.calls, [{ command: "pasteItem", session: 37, id: 102, mode: "paste" }]);
  });

  await suite.test("Esc 只在匹配可信松键后收起", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    keydown(panel, { key: "Escape" });
    assert.deepEqual(ipc.calls, []);
    keyup(panel, { key: "Escape" });
    assert.deepEqual(ipc.calls, [{ command: "hidePanel", session: 37 }]);
  });

  for (const boundary of ["inputBlur", "windowBlur", "hidden", "session", "mode"]) {
    await suite.test(`${boundary} 清除待松键选择，迟到 keyup 不能提交`, async (context) => {
      const { panel, runFrame } = await activatedPanel(context, PanelState, ipc);
      keydown(panel, { key: "Enter" });
      if (boundary === "inputBlur" || boundary === "windowBlur") {
        document.activeElement = null;
        panel[boundary]();
      } else if (boundary === "hidden") ipc.emit("hidden", { session: 37 });
      else if (boundary === "session") {
        ipc.emit("shown", shown({ session: 38, interaction: "activated" }));
        await flush(); await runFrame(); await runFrame();
      } else {
        const switching = ipc.emit("mode", { session: 37, mode: "search" });
        await flush(); await runFrame(); await runFrame(); await switching;
      }
      keyup(panel, { key: "Enter" });
      assert.deepEqual(ipc.calls, []);
    });
  }

  await suite.test("焦点准备失败可见、可本地鼠标重试，不误调后端 retry_activation", async (context) => {
    const { panel, runFrame, allowFocus } = await activatedPanel(context, PanelState, ipc, { focusRefused: true });
    assert.equal(panel.domFocus, "failed");
    assert.equal(panel.interactive, false);
    assert.equal(panel.inputSurface, true, "准备期间必须能先挂载真实输入框");
    assert.equal(panel.filtered.length, 0);
    allowFocus();
    panel.retryDomFocus(click({ isTrusted: false }));
    assert.equal(panel.domFocus, "failed");
    panel.retryDomFocus(click());
    await flush(); await runFrame(); await runFrame();
    assert.equal(panel.domFocus, "ready");
    assert.equal(document.activeElement, panel.input);
    assert.equal(panel.locked, false);
    assert.equal(panel.filtered.length, 9);
    assert.deepEqual(ipc.calls, []);
  });

  await suite.test("管理员前台：网页晚一步拿到系统焦点时自动重新聚焦，不用再点“点这里继续”", async (context) => {
    const harness = await createPanel(context, PanelState, ipc, { interaction: "activation_pending" });
    let documentFocused = false;
    document.hasFocus = () => documentFocused;
    ipc.emit("interaction", { session: 37, interaction: "activated" });
    await flush(); await harness.runFrame(); await harness.runFrame();
    assert.equal(harness.panel.domFocus, "failed");
    // 后端在第一帧后再次 MoveFocus，网页收到 window focus。
    documentFocused = true;
    harness.panel.windowFocus();
    await flush(); await harness.runFrame(); await harness.runFrame();
    assert.equal(harness.panel.domFocus, "ready");
    assert.equal(harness.panel.interactive, true);
    assert.deepEqual(ipc.calls.filter((call) => call.command === "retryActivation"), []);
  });

  await suite.test("文档失焦时即使 activeElement 为 input 也不能报本地就绪", async (context) => {
    const harness = await createPanel(context, PanelState, ipc, { interaction: "activation_pending" });
    document.hasFocus = () => false;
    ipc.emit("interaction", { session: 37, interaction: "activated" });
    await flush(); await harness.runFrame(); await harness.runFrame();
    assert.equal(document.activeElement, harness.panel.input);
    assert.equal(harness.panel.domFocus, "failed");
    assert.equal(harness.panel.interactive, false);
  });

  await suite.test("没有动画帧回调时焦点准备超时失败，不无限隐藏列表", async (context) => {
    context.mock.timers.enable({ apis: ["setTimeout"] });
    const { panel } = await createPanel(context, PanelState, ipc, { interaction: "activation_pending" });
    ipc.emit("interaction", { session: 37, interaction: "activated" });
    await flush();
    context.mock.timers.tick(501);
    assert.equal(panel.domFocus, "failed");
    assert.equal(panel.interactive, false);
  });

  await suite.test("普通首字由 beforeinput 自然承载，切换中数字不误取用且不重放、不重聚焦", async (context) => {
    const { panel, runFrame, focusCalls } = await activatedPanel(context, PanelState, ipc);
    const callsBefore = focusCalls();
    assert.equal(keydown(panel, { key: "a", code: "KeyA" }).defaultPrevented, false);
    const event = beforeInput(panel);
    assert.equal(event.defaultPrevented, false);
    panel.query = "合成首字";
    assert.equal(panel.searchStarting, true);
    assert.equal(panel.interactive, false);
    keydown(panel, { key: "1" });
    keyup(panel, { key: "1" });
    beforeInput(panel);
    assert.deepEqual(ipc.calls, [{ command: "startSearch", session: 37 }]);
    const switching = ipc.emit("mode", { session: 37, mode: "search" });
    await flush(); await runFrame(); await runFrame(); await switching;
    assert.equal(panel.query, "合成首字");
    assert.equal(panel.searchStarting, false);
    assert.equal(panel.mode, "search");
    assert.equal(focusCalls(), callsBefore, "已聚焦的同一输入框不能在搜索切换中再聚焦");
    assert.deepEqual(ipc.calls, [{ command: "startSearch", session: 37 }]);
  });

  await suite.test("IME compositionstart 先进入搜索，同一输入框组合不被切换打断", async (context) => {
    const { panel, runFrame, advance, focusCalls } = await activatedPanel(context, PanelState, ipc);
    const callsBefore = focusCalls();
    panel.startComposition({ type: "compositionstart", isTrusted: true, target: panel.input, timeStamp: performance.now() });
    beforeInput(panel, { inputType: "insertCompositionText", isComposing: true });
    panel.query = "合成中文";
    const switching = ipc.emit("mode", { session: 37, mode: "search" });
    await flush(); await runFrame(); await runFrame(); await switching;
    assert.equal(panel.composing, true);
    assert.equal(panel.query, "合成中文");
    assert.equal(focusCalls(), callsBefore);
    keydown(panel, { key: "Enter", isComposing: true });
    assert.deepEqual(ipc.calls, [{ command: "startSearch", session: 37 }]);
    panel.endComposition();
    advance(50);
    keydown(panel, { key: "Enter" });
    keyup(panel, { key: "Enter" });
    assert.equal(ipc.calls.at(-1).command, "pasteItem");
    assert.deepEqual(ipc.calls.at(-1).selection, { revision: 3, nonce: 1 });
  });

  for (const action of [{ key: "/", code: "Slash" }, { key: "f", code: "KeyF", ctrlKey: true }]) {
    await suite.test(`${action.key === "/" ? "/" : "Ctrl+F"} 阻止默认输入并保留空查询搜索入口`, async (context) => {
      const { panel } = await activatedPanel(context, PanelState, ipc);
      const event = keydown(panel, action);
      assert.equal(event.defaultPrevented, true);
      assert.equal(panel.query, "");
      assert.equal(panel.searchStarting, true);
      assert.deepEqual(ipc.calls, [{ command: "startSearch", session: 37 }]);
    });
  }

  await suite.test("无内容时完整指令可打开设置，↵ 收起面板并打开设置", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.query = "设置";
    assert.equal(panel.handSource[0]?.id, 101, "有内容命中时保留内容首选");
    panel.searchItems = [];
    for (const query of ["设置", "Settings", "shezhi"]) {
      panel.query = query;
      await flush();
      assert.equal(panel.handSource[0]?.action, "open_settings", query);
      assert.equal(panel.handSource.length, panel.filtered.length + 1, "动作牌不计入真实结果");
    }
    for (const query of ["se", "set", "sett", "合成", "设"]) {
      panel.query = query;
      await flush();
      assert.equal(panel.handSource.some((item) => item.action), false, query);
    }
    panel.query = "设置";
    await flush();
    panel.selected = 0;
    ipc.calls.length = 0;
    keydown(panel, { key: "Enter" });
    keyup(panel, { key: "Enter" });
    await flush();
    assert.deepEqual(ipc.calls.map((call) => call.command).sort(), ["hidePanel", "openSettings"]);
    assert.deepEqual(ipc.calls.find((call) => call.command === "openSettings"), { command: "openSettings" });
  });

  await suite.test("动作牌不能收藏、多选、删除或粘贴，负数 ID 不进内容 IPC", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.searchItems = [];
    panel.query = "设置";
    await flush();
    panel.selected = 0;
    ipc.calls.length = 0;
    await panel.toggleFavorite(panel.currentItem.id);
    panel.takeCurrent();
    panel.pressDelete();
    await panel.startStackQueue(false, "paste");
    await flush();
    assert.deepEqual(panel.stack, []);
    assert.deepEqual(ipc.calls.filter((call) => ["setFavorite", "deleteItem", "pasteItem", "startQueue"].includes(call.command)), []);
    // 内容命中后恢复普通搜索结果，照常粘贴。
    panel.searchItems = items();
    panel.selected = 1;
    assert.equal(panel.currentItem?.action, undefined);
    keydown(panel, { key: "Enter" });
    keyup(panel, { key: "Enter" });
    await flush();
    assert.equal(ipc.calls.filter((call) => call.command === "pasteItem").length, 1);
    assert.ok(ipc.calls.find((call) => call.command === "pasteItem").id > 0);
  });

  await suite.test("搜索切换 IPC 失败或超时可见，不回退 Quick 误选", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    ipc.rejectNextSearch();
    keydown(panel, { key: "/", code: "Slash" });
    await flush();
    assert.equal(panel.searchStarting, false);
    assert.equal(panel.searchStartFailed, true);
    keydown(panel, { key: "1" });
    keyup(panel, { key: "1" });
    assert.deepEqual(ipc.calls, [{ command: "startSearch", session: 37 }]);
    panel.close();
    assert.equal(ipc.calls.at(-1).command, "hidePanel");
  });

  await suite.test("普通 Quick 仍只由 panel:key 处理，DOM 字符不替它触发搜索", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    keydown(panel, { key: "1" });
    keyup(panel, { key: "1" });
    beforeInput(panel);
    assert.deepEqual(ipc.calls, []);
    ipc.emit("key", { session: 37, key: "1" });
    assert.deepEqual(ipc.calls, [{ command: "pasteItem", session: 37, id: 101, mode: "paste" }]);
  });

  for (const action of [{ key: "Enter", ctrlKey: true, mode: "text" }, { key: "Enter", shiftKey: true, mode: "copy" }]) {
    await suite.test(`Activated Search ${action.mode} 保留按下时快照，先松 Enter 再松修饰键才提交`, async (context) => {
      const { panel } = await activatedSearch(context, PanelState, ipc);
      keydown(panel, action);
      assert.deepEqual(ipc.calls, []);
      keyup(panel, action);
      panel.searchItems = items().reverse();
      panel.selected = 6;
      assert.deepEqual(ipc.calls, []);
      keyup(panel, { key: action.ctrlKey ? "Control" : "Shift", code: action.ctrlKey ? "ControlLeft" : "ShiftLeft" });
      assert.deepEqual(ipc.calls, [{ command: "pasteItem", session: 37, id: 102, mode: action.mode, selection: { revision: 3, nonce: 1 } }]);
    });
  }

  await suite.test("Activated Search 松键期间 revision 变化取消，下一新选择用递增 nonce", async (context) => {
    const { panel, advance } = await activatedSearch(context, PanelState, ipc);
    keydown(panel, { key: "Enter" });
    advance(1);
    ipc.emit("foreground-revision", { session: 37, revision: 4 });
    keyup(panel, { key: "Enter" });
    assert.deepEqual(ipc.calls, []);
    assert.equal(panel.busy, false);
    assert.match(panel.message, /重选/);
    keydown(panel, { key: "Enter" });
    keyup(panel, { key: "Enter" });
    assert.deepEqual(ipc.calls, [{ command: "pasteItem", session: 37, id: 102, mode: "paste", selection: { revision: 4, nonce: 2 } }]);
  });

  await suite.test("Activated Search 方向长按加 Ctrl+数字等所有已观察键抬起", async (context) => {
    const { panel } = await activatedSearch(context, PanelState, ipc);
    keydown(panel, { key: "ArrowDown" });
    keydown(panel, { key: "ArrowDown", repeat: true });
    keydown(panel, { key: "1", ctrlKey: true });
    keyup(panel, { key: "1", ctrlKey: true });
    keyup(panel, { key: "Control", code: "ControlLeft" });
    assert.deepEqual(ipc.calls, []);
    keyup(panel, { key: "ArrowDown" });
    assert.deepEqual(ipc.calls, [{ command: "pasteItem", session: 37, id: 101, mode: "paste", selection: { revision: 3, nonce: 1 } }]);
  });

  await suite.test("Activated 鼠标选择同样等待已观察修饰键，不凭 click 跳过配对", async (context) => {
    const { panel } = await activatedSearch(context, PanelState, ipc);
    await panel.choose(0, "copy", click({ ctrlKey: true }));
    assert.deepEqual(ipc.calls, []);
    keyup(panel, { key: "Control", code: "ControlLeft" });
    assert.deepEqual(ipc.calls, [{ command: "pasteItem", session: 37, id: 101, mode: "copy", selection: { revision: 3, nonce: 1 } }]);
  });

  await suite.test("Activated 鼠标等待松键时不刷新 revision，前台变化后取消", async (context) => {
    const { panel, advance } = await activatedSearch(context, PanelState, ipc);
    keydown(panel, { key: "ArrowDown" });
    await panel.choose(0, "paste", click());
    advance(1);
    ipc.emit("foreground-revision", { session: 37, revision: 4 });
    keyup(panel, { key: "ArrowDown" });
    assert.deepEqual(ipc.calls, []);
    await panel.choose(0, "paste", click());
    assert.deepEqual(ipc.calls, [{ command: "pasteItem", session: 37, id: 101, mode: "paste", selection: { revision: 4, nonce: 2 } }]);
  });

  await suite.test("搜索切换没有 mode 回执会超时失败，不能永久停留准备态", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    context.mock.timers.enable({ apis: ["setTimeout"] });
    keydown(panel, { key: "/", code: "Slash" });
    context.mock.timers.tick(1001);
    assert.equal(panel.searchStarting, false);
    assert.equal(panel.searchStartFailed, true);
    assert.equal(panel.interactive, false);
    assert.match(panel.message, /再呼出/);
  });

  await suite.test("Esc 撤销等待修饰键的选择，全部真实松键后只关闭", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    keydown(panel, { key: "Enter", ctrlKey: true });
    keyup(panel, { key: "Enter", ctrlKey: true });
    keydown(panel, { key: "Escape", ctrlKey: true });
    keyup(panel, { key: "Escape", ctrlKey: true });
    assert.deepEqual(ipc.calls, []);
    keyup(panel, { key: "Control", code: "ControlLeft" });
    assert.deepEqual(ipc.calls, [{ command: "hidePanel", session: 37 }]);
  });

  await suite.test("已经提交且 busy 时新 Esc 仍能在匹配松键后请求关闭", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    keydown(panel, { key: "Enter" });
    keyup(panel, { key: "Enter" });
    assert.equal(panel.busy, true);
    keydown(panel, { key: "Escape" });
    assert.equal(ipc.calls.length, 1);
    keyup(panel, { key: "Escape" });
    assert.equal(ipc.calls.length, 2);
    assert.equal(ipc.calls[1].command, "hidePanel");
  });

  await suite.test("重复或组合中的 Esc 不能产生关闭请求", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    keydown(panel, { key: "Escape", repeat: true });
    keyup(panel, { key: "Escape" });
    panel.composing = true;
    keydown(panel, { key: "Escape", isComposing: true });
    keyup(panel, { key: "Escape", isComposing: true });
    assert.deepEqual(ipc.calls, []);
  });

  await suite.test("迟到的其它键或修饰键 keyup 不清除当前待选择的 held 证据", async (context) => {
    const { panel, advance } = await activatedPanel(context, PanelState, ipc);
    keydown(panel, { key: "ArrowDown" });
    advance(1);
    keydown(panel, { key: "Enter", ctrlKey: true });
    keyup(panel, { key: "Enter", ctrlKey: true });
    keyup(panel, { key: "Control", code: "ControlLeft", timeStamp: 1000 });
    keyup(panel, { key: "ArrowDown", timeStamp: 1000 });
    assert.deepEqual(ipc.calls, []);
    keyup(panel, { key: "Control", code: "ControlLeft" });
    assert.deepEqual(ipc.calls, []);
    keyup(panel, { key: "ArrowDown" });
    assert.equal(ipc.calls.length, 1);
    assert.equal(ipc.calls[0].id, 103);
  });
});
const pasteResult = (options = {}) => ({
  session: 37, paste_result: "copied_only", reason: "target_may_be_elevated", actual_key: null,
  layer2: null, layer3: { conclusion: "unknown" }, as_text: null, selected_to_result_ms: 1, ...options,
});
const flush = () => new Promise((resolve) => setImmediate(resolve));

async function createPanel(context, PanelState, ipc, options = {}) {
  let now = 1000;
  context.mock.method(performance, "now", () => now);
  const frames = new Map();
  let frameId = 0;
  const restoreGlobals = [];
  for (const [name, value] of Object.entries({
    requestAnimationFrame: (callback) => { const id = ++frameId; frames.set(id, callback); return id; },
    cancelAnimationFrame: (id) => frames.delete(id),
    document: { activeElement: null, hasFocus: () => true },
  })) {
    const descriptor = Object.getOwnPropertyDescriptor(globalThis, name);
    Object.defineProperty(globalThis, name, { value, writable: true, configurable: true });
    restoreGlobals.push(() => { if (descriptor) Object.defineProperty(globalThis, name, descriptor); else delete globalThis[name]; });
  }
  ipc.reset();
  ipc.store.favorites = (options.favorites ?? options.history?.items.filter((item) => item.favorite) ?? [])
    .sort((a, b) => a.favorite_position - b.favorite_position);
  if (options.rejectSubscription) ipc.rejectNextSubscription();
  const panel = new PanelState();
  let focusCalls = 0;
  let focusRefused = options.focusRefused === true;
  panel.input = { focus() { focusCalls += 1; if (!focusRefused) document.activeElement = this; }, blur() { if (document.activeElement === this) document.activeElement = null; } };
  const disconnect = panel.connect();
  context.after(() => { disconnect(); restoreGlobals.forEach((restore) => restore()); });
  await flush();
  if (!options.skipShown) {
    ipc.emit("shown", shown(options));
    // 普通 quick 的夹具代表“搜索中”：搜索词非空，结果就是 searchItems。
    if (!options.interaction || options.interaction === "quick") { panel.mode = "search"; panel.query = "合成"; }
    panel.searchItems = items();
    panel.selected = 1;
  }
  assert.equal(panel.busy, false);
  return {
    panel, advance: (milliseconds) => { now += milliseconds; },
    focusCalls: () => focusCalls, allowFocus: () => { focusRefused = false; },
    runFrame: async () => {
      const current = [...frames];
      frames.clear();
      current.forEach(([, callback]) => callback(now));
      await flush();
    },
  };
}

async function activatedPanel(context, PanelState, ipc, options = {}) {
  const harness = await createPanel(context, PanelState, ipc, { ...options, interaction: "activation_pending" });
  ipc.emit("interaction", { session: 37, interaction: "activated" });
  await flush();
  await harness.runFrame();
  await harness.runFrame();
  return harness;
}

async function activatedSearch(context, PanelState, ipc) {
  const harness = await activatedPanel(context, PanelState, ipc);
  harness.panel.searchPointer({ type: "pointerdown", isTrusted: true, target: harness.panel.input, timeStamp: performance.now(), preventDefault() {} });
  const switching = ipc.emit("mode", { session: 37, mode: "search" });
  await flush(); await harness.runFrame(); await harness.runFrame(); await switching;
  ipc.calls.length = 0;
  return harness;
}

function beforeInput(panel, options = {}) {
  const event = {
    type: "beforeinput", isTrusted: true, timeStamp: performance.now(), target: panel.input,
    inputType: "insertText", isComposing: false, defaultPrevented: false, ...options,
    preventDefault() { this.defaultPrevented = true; },
  };
  panel.beforeInput(event);
  return event;
}

test("原生协调失败结束旧取用会话并保留关闭入口", async (suite) => {
  const { PanelState, ipc, cleanup } = await compilePanel();
  suite.after(cleanup);
  const message = "剪贴板被别的程序占着，这次没贴。再呼出一次";

  await suite.test("busy不隐藏，终态拒绝全部迟到重开和取用，只留鼠标关闭", async (context) => {
    const { panel } = await activatedSearch(context, PanelState, ipc);
    keydown(panel, { key: "Enter" }); keyup(panel, { key: "Enter" });
    assert.equal(panel.busy, true);
    assert.equal(ipc.calls.filter((call) => call.command === "pasteItem").length, 1);
    ipc.emit("interaction", { session: 37, interaction: "close_only" });
    ipc.emit("error", { session: 37, message, close_only: true });
    assert.equal(panel.visible, true);
    assert.equal(panel.interaction, "close_only");
    assert.equal(panel.inputSurface, false);
    assert.equal(panel.interactive, false);
    assert.equal(panel.filtered.length, 0);
    assert.equal(panel.locked, true);
    assert.equal(panel.message, message);
    assert.equal(ipc.calls.some((call) => call.command === "hidePanel"), false);
    ipc.calls.length = 0;
    ipc.emit("interaction", { session: 37, interaction: "activated" });
    await ipc.emit("mode", { session: 37, mode: "search" });
    ipc.emit("error", { session: 37, message: "迟到错误" });
    ipc.emit("history-changed", { session: 37 }); await flush();
    ipc.emit("paste-result", pasteResult());
    keydown(panel, { key: "Enter" }); keyup(panel, { key: "Enter" });
    await panel.choose(0, "paste", click());
    panel.searchPointer({ preventDefault() {} });
    assert.equal(panel.interaction, "close_only");
    assert.equal(panel.message, message);
    assert.deepEqual(ipc.calls, []);
    panel.close(click());
    assert.deepEqual(ipc.calls, [{ command: "hidePanel", session: 37 }]);
  });

  await suite.test("只接受可信新Esc配对关闭，失焦与重复事件不能关闭", async (context) => {
    const { panel } = await activatedSearch(context, PanelState, ipc);
    ipc.emit("error", { session: 37, message, close_only: true });
    keyup(panel, { key: "Escape" });
    keydown(panel, { key: "Escape", isTrusted: false }); keyup(panel, { key: "Escape" });
    keydown(panel, { key: "Escape", repeat: true }); keyup(panel, { key: "Escape" });
    keydown(panel, { key: "Escape", isComposing: true }); keyup(panel, { key: "Escape" });
    keydown(panel, { key: "Escape" }); panel.windowBlur(); keyup(panel, { key: "Escape" });
    assert.deepEqual(ipc.calls, []);
    keydown(panel, { key: "Escape" });
    assert.deepEqual(ipc.calls, []);
    keyup(panel, { key: "Escape" });
    assert.deepEqual(ipc.calls, [{ command: "hidePanel", session: 37 }]);
  });

  await suite.test("等待中Esc仍请求关闭，取消不显示busy且旧结果不影响新呼出", async (context) => {
    const { panel } = await activatedSearch(context, PanelState, ipc);
    const pending = ipc.deferNextPaste();
    keydown(panel, { key: "Enter" }); keyup(panel, { key: "Enter" });
    keydown(panel, { key: "Escape" }); keyup(panel, { key: "Escape" });
    assert.equal(ipc.calls.filter((call) => call.command === "hidePanel").length, 1);
    ipc.emit("interaction", { session: 37, interaction: "passive" });
    ipc.emit("hidden", { session: 37 });
    pending.resolve(); await flush();
    assert.equal(panel.visible, false);
    assert.doesNotMatch(panel.message, /剪贴板被别的程序占着/);
    ipc.emit("shown", shown({ session: 38 }));
    ipc.emit("error", { session: 37, message, close_only: true });
    ipc.emit("hidden", { session: 37 });
    assert.equal(panel.visible, true);
    assert.equal(panel.interaction, "quick");
    assert.equal(panel.busy, false);
    assert.equal(panel.message, "");
  });
});

test("搜索提交键的首次按下、自动重复和组合输入保护", async (suite) => {
  const { PanelState, ipc, cleanup } = await compilePanel();
  suite.after(cleanup);
  const expectedPaste = (action, nonce = 1) => ({ command: "pasteItem", session: 37, id: 101 + action.index, mode: action.mode, selection: { revision: 3, nonce } });

  for (const action of submissions) {
    await suite.test(`${action.name} 新按下保留原提交模式`, async (context) => {
      const { panel } = await createPanel(context, PanelState, ipc);
      const event = keydown(panel, action);
      assert.equal(event.defaultPrevented, true);
      if (Number(action.key) > 7) {
        assert.deepEqual(ipc.calls, [], "Ctrl+8/9 只拦截，不取用任何牌");
        assert.equal(panel.busy, false);
        return;
      }
      assert.deepEqual(ipc.calls, [expectedPaste(action)]);
    });
    await suite.test(`${action.name} 自动重复不得提交，即使 busy=false`, async (context) => {
      const { panel } = await createPanel(context, PanelState, ipc);
      const event = keydown(panel, { ...action, repeat: true });
      assert.equal(event.defaultPrevented, true);
      assert.deepEqual(ipc.calls, [], `${action.name} 的重复事件不得发出粘贴或复制 IPC`);
      assert.equal(panel.busy, false);
      assert.equal(panel.selected, 1);
    });
  }

  await suite.test("组合 Enter 上屏超过 50ms 后，重复仍不提交，新的 Enter 正常提交", async (context) => {
    const { panel, advance } = await createPanel(context, PanelState, ipc);
    panel.startComposition();
    keydown(panel, { key: "Enter", isComposing: true });
    assert.deepEqual(ipc.calls, []);
    panel.endComposition();
    advance(51);
    keydown(panel, { key: "Enter", repeat: true });
    assert.deepEqual(ipc.calls, [], "长按上屏 Enter 的自动重复不能成为新提交");
    assert.equal(panel.busy, false);
    keydown(panel, { key: "Enter", repeat: false });
    assert.deepEqual(ipc.calls, [expectedPaste(submissions[0])]);
  });

  await suite.test("IPC 失败解除 busy 后，自动重复不能重试，新的 Enter 仍可重试", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    ipc.rejectNextPaste();
    keydown(panel, { key: "Enter" });
    await new Promise((resolve) => setImmediate(resolve));
    assert.equal(panel.busy, false);
    assert.deepEqual(ipc.calls, [expectedPaste(submissions[0])]);
    keydown(panel, { key: "Enter", repeat: true });
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(ipc.calls, [expectedPaste(submissions[0])], "失败不能把长按重复转换成重试授权");
    keydown(panel, { key: "Enter", repeat: false });
    assert.deepEqual(ipc.calls, [expectedPaste(submissions[0]), expectedPaste(submissions[0], 2)]);
  });

  await suite.test("方向键长按继续导航，不提交", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    keydown(panel, { key: "ArrowDown" });
    keydown(panel, { key: "ArrowDown", repeat: true });
    keydown(panel, { key: "ArrowDown", repeat: true });
    assert.equal(panel.selected, 4);
    keydown(panel, { key: "ArrowUp", repeat: true });
    assert.equal(panel.selected, 3);
    assert.deepEqual(ipc.calls, []);
  });

  for (const guard of ["composing", "isComposing", "keyCode229"]) {
    await suite.test(`${guard} 仍阻止提交和方向键导航`, async (context) => {
      const { panel } = await createPanel(context, PanelState, ipc);
      if (guard === "composing") panel.startComposition();
      const options = guard === "isComposing" ? { isComposing: true } : guard === "keyCode229" ? { keyCode: 229 } : {};
      for (const action of [...submissions, { key: "ArrowDown" }, { key: "ArrowUp" }]) {
        keydown(panel, { ...action, ...options });
        assert.deepEqual(ipc.calls, []);
        assert.equal(panel.selected, 1);
      }
    });
  }

  await suite.test("组合结束后的原 50ms 保护及阈值保持不变", async (context) => {
    const { panel, advance } = await createPanel(context, PanelState, ipc);
    panel.startComposition();
    panel.endComposition();
    advance(49);
    for (const action of [...submissions, { key: "ArrowDown" }, { key: "ArrowUp" }]) {
      keydown(panel, action);
      assert.deepEqual(ipc.calls, []);
      assert.equal(panel.selected, 1);
    }
    advance(1);
    keydown(panel, { key: "Enter" });
    assert.deepEqual(ipc.calls, [expectedPaste(submissions[0])]);
  });
});

test("搜索选择快照与受限激活交互的反例", async (suite) => {
  const { PanelState, ipc, cleanup } = await compilePanel();
  suite.after(cleanup);
  const expected = (options = {}) => ({ command: "pasteItem", session: 37, id: 102, mode: "paste", selection: { revision: 3, nonce: 1 }, ...options });

  await suite.test("鼠标选择同样携带选择时的 revision 和 nonce", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    void panel.choose(2, "copy", click());
    assert.deepEqual(ipc.calls, [expected({ id: 103, mode: "copy" })]);
  });

  await suite.test("选择在任何 await 前固定会话、条目、模式、revision 和 nonce", async (context) => {
    const { panel, advance } = await createPanel(context, PanelState, ipc);
    const pending = ipc.deferNextPaste();
    const choosing = panel.choose(1, "text", click());
    assert.deepEqual(ipc.calls, [expected({ mode: "text" })], "第一处 await 前必须已经发出完整快照");
    advance(1);
    ipc.emit("foreground-revision", { session: 37, revision: 4 });
    panel.searchItems = [{ ...items()[0], id: 999 }];
    panel.selected = 0;
    ipc.emit("shown", shown({ session: 38, foregroundRevision: 9 }));
    pending.resolve();
    await choosing;
    assert.deepEqual(ipc.calls, [expected({ mode: "text" })]);
  });

  await suite.test("选择后收到的 revision 不得改写已发送的快照", async (context) => {
    const { panel, advance } = await createPanel(context, PanelState, ipc);
    keydown(panel, { key: "Enter" });
    advance(2);
    ipc.emit("foreground-revision", { session: 37, revision: 4 });
    assert.deepEqual(ipc.calls, [expected()]);
  });

  await suite.test("迟到 DOM 选择早于 revision 接收时刻时拒绝，并要求新选择", async (context) => {
    const { panel, advance } = await createPanel(context, PanelState, ipc);
    const event = click();
    advance(1);
    ipc.emit("foreground-revision", { session: 37, revision: 4 });
    await panel.choose(1, "paste", event);
    assert.deepEqual(ipc.calls, []);
    assert.equal(panel.busy, false);
    assert.match(panel.message, /重选/);
    await panel.choose(1, "paste", click());
    assert.deepEqual(ipc.calls, [expected({ selection: { revision: 4, nonce: 1 } })]);
  });

  await suite.test("选择前的新 revision 允许新的可信确认，不延用旧会话整轮锁存", async (context) => {
    const { panel, advance } = await createPanel(context, PanelState, ipc);
    advance(10);
    ipc.emit("foreground-revision", { session: 37, revision: 8 });
    keydown(panel, { key: "Enter" });
    assert.deepEqual(ipc.calls, [expected({ selection: { revision: 8, nonce: 1 } })]);
  });

  for (const [name, timeStamp] of [["早于快照", 999], ["负数", -1], ["NaN", NaN], ["无穷大", Infinity], ["未来时间", 1001], ["Unix 时间源", Date.now()]]) {
    await suite.test(`${name} 的选择时间戳不能建立许可`, async (context) => {
      const { panel } = await createPanel(context, PanelState, ipc);
      keydown(panel, { key: "Enter", timeStamp });
      assert.deepEqual(ipc.calls, []);
      assert.equal(panel.busy, false);
    });
  }

  for (const kind of ["keyboard", "mouse", "missing"]) {
    await suite.test(`${kind} 非可信或缺失 DOM 事件不能建立许可`, async (context) => {
      const { panel } = await createPanel(context, PanelState, ipc);
      if (kind === "keyboard") keydown(panel, { key: "Enter", isTrusted: false });
      else await panel.choose(1, "paste", kind === "mouse" ? click({ isTrusted: false }) : undefined);
      assert.deepEqual(ipc.calls, []);
      assert.equal(panel.busy, false);
    });
  }

  await suite.test("同一 DOM 事件在 IPC 失败后不能再使用，新的事件 nonce 继续递增", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    ipc.rejectNextPaste();
    const event = keydown(panel, { key: "Enter" });
    await flush();
    panel.keydown(event);
    assert.deepEqual(ipc.calls, [expected()]);
    keydown(panel, { key: "Enter" });
    assert.deepEqual(ipc.calls, [expected(), expected({ selection: { revision: 3, nonce: 2 } })]);
  });

  await suite.test("组合期间及结束后 50ms 内鼠标也不能取用", async (context) => {
    const { panel, advance } = await createPanel(context, PanelState, ipc);
    panel.startComposition();
    await panel.choose(1, "paste", click());
    panel.endComposition();
    advance(49);
    await panel.choose(1, "paste", click());
    assert.deepEqual(ipc.calls, []);
    advance(1);
    await panel.choose(1, "paste", click());
    assert.deepEqual(ipc.calls, [expected()]);
  });

  for (const revision of [2, 3]) {
    await suite.test(`旧/重复 revision ${revision} 保持高水位，挡旧 DOM 后允许新的确认`, async (context) => {
      const { panel, advance } = await createPanel(context, PanelState, ipc);
      const event = click();
      advance(1);
      ipc.emit("foreground-revision", { session: 37, revision });
      await panel.choose(1, "paste", event);
      assert.deepEqual(ipc.calls, []);
      await panel.choose(1, "paste", click());
      assert.deepEqual(ipc.calls, [expected()]);
    });
  }

  for (const revision of [-1, NaN, Number.MAX_SAFE_INTEGER + 1]) {
    await suite.test(`无效 revision ${String(revision)} 保守冻结，新的合法通知才恢复`, async (context) => {
      const { panel, advance } = await createPanel(context, PanelState, ipc);
      advance(1);
      ipc.emit("foreground-revision", { session: 37, revision });
      keydown(panel, { key: "Enter" });
      assert.deepEqual(ipc.calls, []);
      assert.match(panel.message, /再呼出/);
      advance(1);
      ipc.emit("foreground-revision", { session: 37, revision: 4 });
      keydown(panel, { key: "Enter" });
      assert.deepEqual(ipc.calls, [expected({ selection: { revision: 4, nonce: 1 } })]);
    });
  }

  await suite.test("防抖期内产生但延迟超过 50ms 才处理的选择不能取用", async (context) => {
    const { panel, advance } = await createPanel(context, PanelState, ipc);
    panel.startComposition();
    panel.endComposition();
    advance(49);
    const event = click();
    advance(10);
    await panel.choose(1, "paste", event);
    keydown(panel, { key: "Enter", timeStamp: 1049 });
    assert.deepEqual(ipc.calls, []);
    keydown(panel, { key: "Enter" });
    assert.deepEqual(ipc.calls, [expected()]);
  });

  await suite.test("旧会话和未来会话通知不能推进当前会话 revision 或其接收时刻", async (context) => {
    const { panel, advance } = await createPanel(context, PanelState, ipc);
    advance(100);
    for (const session of [36, 38]) {
      ipc.emit("foreground-revision", { session, revision: 10 });
      ipc.emit("interaction", { session, interaction: "passive" });
      ipc.emit("mode", { session, mode: "search" });
    }
    keydown(panel, { key: "Enter", timeStamp: 1050 });
    assert.deepEqual(ipc.calls, [expected()]);
  });

  await suite.test("同一会话重复 shown 不重置 nonce，不覆盖条目和 revision", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    ipc.rejectNextPaste();
    keydown(panel, { key: "Enter" });
    await flush();
    ipc.emit("shown", shown({ foregroundRevision: 0 }));
    assert.equal(panel.mode, "search");
    keydown(panel, { key: "Enter" });
    assert.deepEqual(ipc.calls, [expected(), expected({ selection: { revision: 3, nonce: 2 } })]);
  });

  await suite.test("新会话独立初始化 nonce，旧请求错误不能解除新会话 busy", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    const pending = ipc.deferNextPaste();
    keydown(panel, { key: "Enter" });
    ipc.emit("shown", shown({ session: 38, foregroundRevision: 5 }));
    panel.mode = "search";
    panel.searchItems = items();
    keydown(panel, { key: "Enter" });
    pending.reject(new Error("旧会话失败"));
    await flush();
    assert.equal(panel.busy, true);
    assert.deepEqual(ipc.calls, [expected(), expected({ session: 38, id: 101, selection: { revision: 5, nonce: 1 } })]);
  });

  await suite.test("panel:key 和无 DOM 的 navigate 不能在搜索模式建立许可", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    for (const key of ["Enter", "Ctrl+Enter", "Shift+Enter", "1"]) {
      ipc.emit("key", { session: 37, key });
      panel.navigate(key);
    }
    assert.deepEqual(ipc.calls, []);
    assert.equal(panel.busy, false);
  });

  for (const interaction of ["activation_pending", "activation_failed"]) {
    await suite.test(`${interaction} 没有可取用列表，数字和鼠标都不能提交`, async (context) => {
      const { panel } = await createPanel(context, PanelState, ipc, { interaction });
      assert.equal(panel.filtered.length, 0);
      assert.equal(panel.locked, true);
      ipc.emit("key", { session: 37, key: "1" });
      keydown(panel, { key: "Enter" });
      await panel.choose(1, "paste", click());
      panel.searchPointer({ preventDefault() {} });
      assert.deepEqual(ipc.calls, []);
    });
  }

  await suite.test("激活失败只允许当前会话的可信鼠标重试", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc, { interaction: "activation_failed" });
    await panel.retryActivation(click({ isTrusted: false }));
    await panel.retryActivation(click({ detail: 0 }));
    assert.deepEqual(ipc.calls, []);
    await panel.retryActivation(click());
    assert.deepEqual(ipc.calls, [{ command: "retryActivation", session: 37 }]);
  });

  await suite.test("已激活列表仍是 quick，DOM 数字松开取用且 panel:key 不双发", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    assert.equal(panel.mode, "quick");
    assert.equal(panel.filtered.length, 9);
    keydown(panel, { key: "1" });
    assert.equal(panel.mode, "quick");
    assert.deepEqual(ipc.calls, []);
    ipc.emit("key", { session: 37, key: "1" });
    assert.deepEqual(ipc.calls, []);
    keyup(panel, { key: "1" });
    assert.deepEqual(ipc.calls, [{ command: "pasteItem", session: 37, id: 101, mode: "paste" }]);
  });

  await suite.test("activated 可显式进入搜索，重复 activated 不能重置搜索，DOM 选择仍需快照", async (context) => {
    const { panel, runFrame } = await activatedPanel(context, PanelState, ipc);
    panel.searchPointer({ type: "pointerdown", isTrusted: true, target: panel.input, timeStamp: performance.now(), preventDefault() {} });
    assert.deepEqual(ipc.calls, [{ command: "startSearch", session: 37 }]);
    ipc.calls.length = 0;
    const switching = ipc.emit("mode", { session: 37, mode: "search" });
    await flush();
    await runFrame();
    await runFrame();
    await switching;
    ipc.emit("interaction", { session: 37, interaction: "activated" });
    assert.equal(panel.mode, "search");
    assert.equal(panel.locked, false);
    keydown(panel, { key: "Enter" });
    assert.deepEqual(ipc.calls, [], "Activated Search 也必须等待选择键松开");
    keyup(panel, { key: "Enter" });
    assert.deepEqual(ipc.calls, [expected()]);
  });

  await suite.test("被动提示移除全部取用和搜索入口，迟到 activated 不能重新打开", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    ipc.emit("paste-result", pasteResult({ hint_dwell_ms: 3000, hint_message: "已复制。点一下要贴的地方，再按 Ctrl+V" }));
    assert.equal(panel.interaction, "passive");
    assert.equal(panel.filtered.length, 0);
    assert.equal(panel.locked, true);
    assert.equal(panel.busy, true);
    assert.equal(panel.message, "已复制。点一下要贴的地方，再按 Ctrl+V");
    ipc.emit("interaction", { session: 37, interaction: "activated" });
    ipc.emit("interaction", { session: 37, interaction: "passive" });
    await ipc.emit("mode", { session: 37, mode: "search" });
    keydown(panel, { key: "Enter" });
    ipc.emit("key", { session: 37, key: "1" });
    await panel.choose(1, "paste", click());
    panel.searchPointer({ preventDefault() {} });
    assert.equal(panel.interaction, "passive");
    assert.equal(panel.message, "已复制。点一下要贴的地方，再按 Ctrl+V");
    assert.deepEqual(ipc.calls, []);
    panel.close();
    assert.deepEqual(ipc.calls, [{ command: "hidePanel", session: 37 }]);
  });

  await suite.test("原生命令结果未知始终被动锁定，提示先检查目标而非再次粘贴", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    ipc.emit("paste-result", pasteResult({ paste_result: "native_submission_unknown", reason: "native_submission_unknown" }));
    assert.equal(panel.interaction, "passive");
    assert.equal(panel.busy, true);
    assert.equal(panel.locked, true);
    assert.equal(panel.message, "不确定贴上没有，先看一眼，别贴两遍");
    assert.doesNotMatch(panel.message, /已复制|Ctrl\+V|已粘贴/);
    keydown(panel, { key: "Enter" });
    keyup(panel, { key: "Enter" });
    await flush();
    assert.deepEqual(ipc.calls, []);
    ipc.emit("interaction", { session: 37, interaction: "activated" });
    assert.equal(panel.interaction, "passive");
  });

  await suite.test("没有 hint_message 时不把权限未知目标说成管理员", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    ipc.emit("paste-result", pasteResult({ hint_dwell_ms: 3000 }));
    assert.match(panel.message, /已复制/);
    assert.doesNotMatch(panel.message, /管理员/);
    assert.match(panel.message, /点一下要贴的地方/);
  });

  await suite.test("已确认的被动提示不被迟到同会话 IPC 失败或错误事件覆盖", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    const pending = ipc.deferNextPaste();
    keydown(panel, { key: "Enter" });
    const hint = "已复制。点一下要贴的地方，再按 Ctrl+V";
    ipc.emit("paste-result", pasteResult({ hint_dwell_ms: 3000, hint_message: hint }));
    pending.reject(new Error("迟到的 IPC 失败"));
    await flush();
    assert.equal(panel.message, hint);
    ipc.emit("error", { session: 37, message: "迟到的错误" });
    assert.equal(panel.message, hint);
    assert.equal(panel.busy, true);
  });

  await suite.test("旧会话或隐藏后的结果不改变当前可见状态和提示", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.message = "当前会话";
    ipc.emit("paste-result", pasteResult({ session: 36, hint_dwell_ms: 3000, hint_message: "旧提示" }));
    assert.equal(panel.message, "当前会话");
    ipc.emit("hidden", { session: 37 });
    ipc.emit("paste-result", pasteResult({ hint_dwell_ms: 3000, hint_message: "迟到提示" }));
    assert.equal(panel.visible, false);
    assert.equal(panel.message, "当前会话");
  });
});

test("普通 Quick 的 Tab 与 Esc 浮层分层键位", async (suite) => {
  const { PanelState, ipc, cleanup } = await compilePanel();
  suite.after(cleanup);

  await suite.test("Tab 开合，Esc 先关浮层、再次 Esc 才请求收起", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    assert.equal(panel.previewOpen, false);
    ipc.emit("key", { session: 37, key: "Tab" });
    assert.equal(panel.previewOpen, true);
    ipc.emit("key", { session: 37, key: "Tab" });
    assert.equal(panel.previewOpen, false);
    ipc.emit("key", { session: 37, key: "Tab" });
    assert.equal(panel.previewOpen, true);
    ipc.emit("key", { session: 37, key: "Escape" });
    assert.equal(panel.previewOpen, false);
    assert.equal(panel.visible, true);
    assert.deepEqual(ipc.calls, []);
    ipc.emit("key", { session: 37, key: "Escape" });
    assert.deepEqual(ipc.calls, [{ command: "hidePanel", session: 37 }]);
  });

  await suite.test("完整预览开着时 Z 切换适应 / 原尺寸，钩子同步开关；关着时 Z 不起作用", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    ipc.emit("key", { session: 37, key: "Z" });
    assert.equal(panel.previewZoom, "fit", "预览没开，Z 不起作用");
    ipc.emit("key", { session: 37, key: "Tab" });
    assert.deepEqual(ipc.previewKeys, [true], "打开预览时通知钩子");
    ipc.emit("key", { session: 37, key: "Z" });
    assert.equal(panel.previewZoom, "original");
    ipc.emit("key", { session: 37, key: "Z" });
    assert.equal(panel.previewZoom, "fit");
    ipc.emit("key", { session: 37, key: "Z" });
    ipc.emit("key", { session: 37, key: "Escape" });
    assert.deepEqual(ipc.previewKeys, [true, false], "关闭预览时通知钩子");
    ipc.emit("key", { session: 37, key: "Tab" });
    assert.equal(panel.previewZoom, "fit", "重新打开从“适应”开始");
  });

  await suite.test("完整预览开着时方向键、翻页键用来滚动预览，不切换条目；关掉后照常切换", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    const start = panel.selected;
    ipc.emit("key", { session: 37, key: "Tab" });
    for (const key of ["ArrowDown", "ArrowUp", "PageDown", "End", "Home"]) ipc.emit("key", { session: 37, key });
    assert.equal(panel.selected, start, "预览开着时不切换条目");
    assert.equal(panel.previewOpen, true);
    ipc.emit("key", { session: 37, key: "Tab" });
    ipc.emit("key", { session: 37, key: "ArrowDown" });
    assert.equal(panel.selected, start + 1, "关掉预览后方向键照常切换");
  });

  await suite.test("完整预览里 Ctrl+C 只复制选中的文字，面板不关；没选中时提示", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    const original = globalThis.window;
    let selected = "";
    globalThis.window = { ...(original ?? {}), getSelection: () => ({ toString: () => selected }) };
    context.after(() => { globalThis.window = original; });
    ipc.emit("key", { session: 37, key: "Ctrl+C" });
    assert.deepEqual(ipc.calls, [], "预览没开时不处理");
    ipc.emit("key", { session: 37, key: "Tab" });
    ipc.emit("key", { session: 37, key: "Ctrl+C" });
    await flush();
    assert.deepEqual(ipc.calls, []);
    assert.match(panel.message, /先选中要复制的字/);
    selected = "选中的字😀";
    ipc.emit("key", { session: 37, key: "Ctrl+C" });
    await flush();
    assert.deepEqual(ipc.calls, [{ command: "copySelection", id: panel.currentItem.id, text: "选中的字😀" }]);
    assert.equal(panel.notice, "已复制选中的 5 字");
    assert.equal(panel.message, "");
    assert.equal(panel.previewOpen, true, "复制后预览和面板都不关");
  });

  await suite.test("搜索模式 Space 仍交给输入框，列表上下键始终换牌", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    const before = panel.selected;
    const event = keydown(panel, { key: " ", code: "Space" });
    assert.equal(event.defaultPrevented, false);
    assert.deepEqual(ipc.calls, []);
    panel.mode = "quick";
    ipc.emit("key", { session: 37, key: "ArrowDown" });
    assert.equal(panel.selected, before + 1);
    ipc.emit("key", { session: 37, key: "ArrowUp" });
    assert.equal(panel.selected, before);
  });
});

test("交互优化：收藏不占槽位、本次呼出不挪位置、删除可撤销、修饰键提示与静默成功", async (suite) => {
  const { PanelState, ipc, cleanup } = await compilePanel();
  suite.after(cleanup);
  const favorite = (item, position) => ({ ...item, favorite: true, favorite_position: position });
  const pinnedHistory = () => {
    const list = items().map((item) => ({ ...item, favorite: false, favorite_position: null }));
    list[7] = favorite(list[7], 1);
    list[8] = favorite(list[8], 2);
    return { items: list, total: list.length, recording: true, last_recorded_ms: null, store_status: null };
  };
  const quick = async (context, history = pinnedHistory()) => {
    const harness = await createPanel(context, PanelState, ipc, { history });
    harness.panel.mode = "quick";
    await flush();
    return harness;
  };

  await suite.test("常用排在前面但不占数字槽，数字从最近区当前页第一张开始", async (context) => {
    const { panel } = await quick(context);
    assert.deepEqual(panel.filtered.slice(0, 3).map((item) => item.id), [108, 109, 101]);
    assert.deepEqual(panel.handSource.map((item) => item.id), [101, 102, 103, 104, 105, 106, 107]);
    ipc.emit("key", { session: 37, key: "1" });
    assert.deepEqual(ipc.calls, [{ command: "pasteItem", session: 37, id: 101, mode: "paste" }]);
  });

  await suite.test("面板开着时收藏/取消只换星标不挪位置，下次呼出才重排", async (context) => {
    const { panel } = await quick(context);
    panel.selected = 2;
    const before = panel.filtered.map((item) => item.id);
    ipc.emit("key", { session: 37, key: "Ctrl+D" });
    await flush();
    assert.deepEqual(ipc.calls, [{ command: "setFavorite", id: 103, favorite: true }]);
    assert.deepEqual(panel.filtered.map((item) => item.id), before, "收藏后顺序不变");
    assert.equal(panel.currentItem.id, 103);
    assert.equal(panel.currentItem.favorite, true);
    assert.equal(panel.handSource[2].id, 103, "数字与当前页键帽保持一致");
    ipc.emit("key", { session: 37, key: "ArrowDown" });
    assert.equal(panel.currentItem.id, 104, "紧接着的方向键落在原来的下一条");
    panel.switchHandList("favorites");
    panel.selected = 0;
    ipc.emit("key", { session: 37, key: "Ctrl+D" });
    await flush();
    assert.equal(panel.favoriteItems.some((item) => item.id === 108), false, "取消后立即移出收藏");
    assert.equal(panel.recentItems.at(-1).id, 108, "取消的收藏出现在最近末尾");
    assert.deepEqual(panel.recentItems.slice(0, 7).map((item) => item.id), [101,102,103,104,105,106,107]);
    const next = pinnedHistory();
    next.items[2] = favorite(next.items[2], 3);
    ipc.emit("shown", shown({ session: 38, history: next }));
    assert.deepEqual(panel.filtered.slice(0, 3).map((item) => item.id), [108, 109, 103], "下次呼出按新收藏排");
  });

  await suite.test("Delete 移到回收站并停在原位置，Ctrl+Z 撤销回来", async (context) => {
    const { panel } = await quick(context);
    const full = pinnedHistory();
    panel.selected = 1;
    ipc.emit("key", { session: 37, key: "Delete:down" });
    await flush();
    assert.deepEqual(ipc.calls, [{ command: "deleteItem", id: 102 }], "普通条目按下就删");
    ipc.emit("key", { session: 37, key: "Delete" });
    await flush();
    assert.equal(ipc.calls.length, 1, "松开不再删第二条");
    assert.ok(panel.filtered.every((item) => item.id !== 102));
    assert.equal(panel.currentItem.id, 103);
    assert.equal(panel.undo.id, 102);
    assert.equal(panel.undo.session, 37);
    assert.equal(panel.undo.label, "合成条目");
    assert.equal(panel.undo.duration, 5000);
    ipc.store.history = full;
    ipc.store.undoable = 102;
    ipc.emit("key", { session: 37, key: "Ctrl+Z" });
    await flush(); await flush();
    assert.deepEqual(ipc.calls.at(-1), { command: "undoDelete" });
    assert.equal(panel.undo, null);
    assert.equal(panel.currentItem.id, 102);
    ipc.store.undoable = null;
    ipc.emit("key", { session: 37, key: "Ctrl+Z" });
    await flush();
    assert.match(panel.message, /没有能撤销的/);
  });

  await suite.test("收藏的要按住 Delete：按满才删，提前松开或移开选择都取消", async (context) => {
    context.mock.timers.enable({ apis: ["setTimeout"] });
    const { panel } = await quick(context);
    panel.switchHandList("favorites");
    panel.selected = 0;
    const pinned = panel.currentItem;
    assert.equal(pinned.favorite, true);
    ipc.emit("key", { session: 37, key: "Delete:down" });
    await flush();
    assert.deepEqual(ipc.calls, [], "按下只开始计时");
    assert.equal(panel.holdDelete.id, pinned.id);
    assert.equal(panel.holdDelete.phase, "holding");
    assert.equal(panel.holdDelete.duration, 600);
    assert.equal(panel.message, "", "不用红色提示行");
    context.mock.timers.tick(300);
    ipc.emit("key", { session: 37, key: "Delete" });
    await flush();
    assert.equal(panel.holdDelete.phase, "hint", "提前松开换成提示");
    context.mock.timers.tick(600);
    await flush();
    assert.deepEqual(ipc.calls, [], "提前松开不删");
    context.mock.timers.tick(1000);
    assert.equal(panel.holdDelete, null, "提示过一会儿消失");

    ipc.emit("key", { session: 37, key: "Delete:down" });
    ipc.emit("key", { session: 37, key: "ArrowDown" });
    assert.equal(panel.holdDelete, null, "按住时移开选择就取消");
    context.mock.timers.tick(700);
    await flush();
    assert.deepEqual(ipc.calls, []);

    panel.switchHandList("favorites");
    panel.selected = 0;
    ipc.emit("key", { session: 37, key: "Delete:down" });
    ipc.emit("key", { session: 37, key: "Delete:down" });
    context.mock.timers.tick(600);
    await flush();
    assert.deepEqual(ipc.calls, [{ command: "deleteItem", id: pinned.id }], "按满才删，且只删一次");
    assert.equal(panel.holdDelete.phase, "holding", "拍底版之前进度保持铺满");
    context.mock.timers.tick(100);
    assert.equal(panel.holdDelete, null);
    assert.equal(panel.undo.id, pinned.id, "删掉后照常给撤销标签");
    ipc.emit("key", { session: 37, key: "Delete" });
    await flush();
    assert.equal(ipc.calls.length, 1, "按满后的松开什么都不做");
  });

  await suite.test("主线程忙、计时器晚到时，松开按实际按住的时长算：已满就删", async (context) => {
    context.mock.timers.enable({ apis: ["setTimeout"] });
    const { panel } = await quick(context);
    panel.switchHandList("favorites");
    panel.selected = 0;
    const pinned = panel.currentItem;
    ipc.emit("key", { session: 37, key: "Delete:down" });
    const now = Date.now;
    Date.now = () => now() + 700;
    try {
      ipc.emit("key", { session: 37, key: "Delete" });
    } finally {
      Date.now = now;
    }
    await flush();
    assert.deepEqual(ipc.calls, [{ command: "deleteItem", id: pinned.id }]);
    context.mock.timers.tick(600);
    await flush();
    assert.equal(ipc.calls.length, 1, "晚到的计时器不再删第二次");
  });

  await suite.test("搜索模式：Delete 留给输入框，Ctrl+Delete 删当前结果，收藏的同样要按住", async (context) => {
    context.mock.timers.enable({ apis: ["setTimeout"] });
    const { panel } = await quick(context);
    panel.mode = "search";
    panel.selected = 3;
    ipc.emit("key", { session: 37, key: "Delete:down" });
    ipc.emit("key", { session: 37, key: "Delete" });
    await flush();
    assert.deepEqual(ipc.calls, [], "搜索模式的 Delete 留给输入框");
    panel.searchItems = pinnedHistory().items;
    const target = panel.currentItem;
    const event = keydown(panel, { key: "Delete", ctrlKey: true });
    await flush();
    assert.ok(event.defaultPrevented);
    assert.equal(target.favorite, false);
    assert.deepEqual(ipc.calls, [{ command: "deleteItem", id: target.id }], "搜索模式用 Ctrl+Delete 删除当前结果");
    ipc.calls.length = 0;
    panel.selected = 0;
    assert.equal(panel.currentItem.favorite, true);
    keydown(panel, { key: "Delete", ctrlKey: true });
    assert.equal(panel.holdDelete.keys, "Ctrl+Delete");
    keyup(panel, { key: "Delete", ctrlKey: true });
    assert.equal(panel.holdDelete.phase, "hint");
    context.mock.timers.tick(700);
    await flush();
    assert.deepEqual(ipc.calls, [], "提前松开不删");
  });

  await suite.test("新一次呼出清掉上一会话的撤销提示，Ctrl+Z 仍能撤销", async (context) => {
    const { panel } = await quick(context);
    panel.selected = 1;
    ipc.emit("key", { session: 37, key: "Delete:down" });
    await flush();
    assert.ok(panel.undo);
    ipc.emit("shown", shown({ session: 38, history: pinnedHistory() }));
    assert.equal(panel.undo, null);
    ipc.store.history = pinnedHistory();
    ipc.store.undoable = 102;
    ipc.calls.length = 0;
    ipc.emit("key", { session: 38, key: "Ctrl+Z" });
    await flush(); await flush();
    assert.deepEqual(ipc.calls, [{ command: "undoDelete" }]);
    assert.equal(panel.currentItem.id, 102);
  });

  await suite.test("按住 Ctrl/Shift 超过 300 ms 才换页脚提示，快速组合键不闪", async (context) => {
    const { panel } = await quick(context);
    ipc.emit("key", { session: 37, key: "Mod:Ctrl" });
    assert.equal(panel.heldModifier, "");
    ipc.emit("key", { session: 37, key: "Mod:" });
    await new Promise((resolve) => setTimeout(resolve, 350));
    assert.equal(panel.heldModifier, "", "快速松开不出提示");
    ipc.emit("key", { session: 37, key: "Mod:Shift" });
    await new Promise((resolve) => setTimeout(resolve, 350));
    assert.equal(panel.heldModifier, "shift");
    ipc.emit("key", { session: 37, key: "Mod:Ctrl+Shift" });
    assert.equal(panel.heldModifier, "", "两个都按着不显示单键提示");
    ipc.emit("key", { session: 37, key: "Mod:" });
    assert.equal(panel.heldModifier, "");
    assert.deepEqual(ipc.calls, [], "修饰键事件不触发任何取用");
  });

  await suite.test("粘贴成功不出声，只说需要用户知道的偏差", async (context) => {
    const { panel } = await quick(context);
    panel.message = "旧消息";
    ipc.emit("paste-result", pasteResult({ paste_result: "confirmed", reason: null, layer3: { conclusion: "confirmed" } }));
    assert.equal(panel.message, "");
    ipc.emit("paste-result", pasteResult({ paste_result: "sent", reason: null, layer2: { timed_out: true } }));
    assert.equal(panel.message, "贴了，但那边可能没收到");
    ipc.emit("paste-result", pasteResult({ paste_result: "confirmed", reason: null, as_text: { error: "x" } }));
    assert.equal(panel.message, "没能转成纯文字，按原样贴了");
  });
});

test("鼠标点条目的行为按设置选择粘贴模式（M2-8）", async (suite) => {
  const { PanelState, ipc, cleanup } = await compilePanel();
  suite.after(cleanup);
  const auxclick = (options = {}) => click({ type: "auxclick", button: 1, ...options });
  const withSettings = async (context, interaction, harness = createPanel) => {
    const created = await harness(context, PanelState, ipc);
    // applySettings 会写 documentElement.dataset；替身 document 里补一个。
    document.documentElement = { dataset: {} };
    if (interaction !== undefined) created.panel.applySettings({ interaction });
    return created;
  };
  // 每次点击后清掉 busy（真实流程里由粘贴结果清除），以便连续点击。
  const pointer = (panel, index, event) => { panel.chooseByMouse(index, event); panel.busy = false; };
  const modes = () => ipc.calls.filter((call) => call.command === "pasteItem").map((call) => call.mode);

  await suite.test("默认：单击粘贴，中键纯文本粘贴", async (context) => {
    const { panel } = await withSettings(context);
    pointer(panel, 1, click());
    pointer(panel, 2, auxclick());
    assert.deepEqual(ipc.calls.map((call) => [call.id, call.mode]), [[102, "paste"], [103, "text"]]);
  });

  await suite.test("单击和中键各自跟随设置，包括只复制与纯文本", async (context) => {
    const { panel } = await withSettings(context, { placement: "mouse", click: "copy", middle_click: "paste" });
    pointer(panel, 1, click());
    pointer(panel, 1, auxclick());
    assert.deepEqual(modes(), ["copy", "paste"]);
    ipc.calls.length = 0;
    panel.applySettings({ interaction: { click: "text", middle_click: "copy" } });
    pointer(panel, 1, click());
    pointer(panel, 1, auxclick());
    assert.deepEqual(modes(), ["text", "copy"]);
  });

  await suite.test("不做额外操作：只选中该条，不发任何命令", async (context) => {
    const { panel } = await withSettings(context, { click: "none", middle_click: "none" });
    panel.selected = 0;
    panel.chooseByMouse(3, click());
    assert.equal(panel.selected, 3);
    panel.chooseByMouse(2, auxclick());
    assert.equal(panel.selected, 2);
    assert.deepEqual(ipc.calls, []);
  });

  await suite.test("无效或缺失的设置值回到默认", async (context) => {
    const { panel } = await withSettings(context, { click: "double", middle_click: 7 });
    assert.deepEqual({ ...panel.mouseActions }, { click: "paste", middle: "text" });
    panel.applySettings({});
    assert.deepEqual({ ...panel.mouseActions }, { click: "paste", middle: "text" });
  });

  await suite.test("键盘不受鼠标设置影响", async (context) => {
    const { panel } = await withSettings(context, { click: "none", middle_click: "none" });
    keydown(panel, { key: "Enter" });
    keyup(panel, { key: "Enter" });
    assert.deepEqual(modes(), ["paste"]);
  });

  await suite.test("Activated 搜索里中键同样走选择快照，鼠标事件类型 / 键位不符则拒绝", async (context) => {
    const { panel } = await withSettings(context, undefined, activatedSearch);
    panel.chooseByMouse(0, auxclick());
    assert.deepEqual(ipc.calls, [{ command: "pasteItem", session: 37, id: 101, mode: "text", selection: { revision: 3, nonce: 1 } }]);
  });

  await suite.test("Activated 搜索里 auxclick 的键位必须是中键，非可信事件被忽略", async (context) => {
    const { panel } = await withSettings(context, undefined, activatedSearch);
    await panel.choose(0, "text", auxclick({ button: 2 }));
    await panel.choose(0, "text", auxclick({ isTrusted: false }));
    await panel.choose(0, "text", auxclick({ detail: 0 }));
    assert.deepEqual(ipc.calls, []);
  });
});

test("v10 手牌：分页、拈一叠、逐张放和数字搜索", async (suite) => {
  const { PanelState, ipc, cleanup } = await compilePanel();
  suite.after(cleanup);

  await suite.test("列表：↑ ↓ 逐条、到头不动，Home / End、PgDn，顺序不变", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    panel.selected = 3;
    const order = panel.handSource.map((item) => item.id);
    ipc.emit("key", { session: 37, key: "ArrowDown" });
    assert.equal(panel.currentItem.id, 105, "↓ 下一条");
    ipc.emit("key", { session: 37, key: "ArrowUp" });
    assert.equal(panel.currentItem.id, 104, "↑ 上一条");
    assert.deepEqual(panel.handSource.map((item) => item.id), order, "移动不重排");
    ipc.emit("key", { session: 37, key: "Home" });
    assert.equal(panel.selected, 0);
    ipc.emit("key", { session: 37, key: "ArrowUp" });
    assert.equal(panel.selected, 0, "第一条再按 ↑ 不动");
    ipc.emit("key", { session: 37, key: "End" });
    assert.equal(panel.selected, order.length - 1, "End 到最后一条");
    ipc.emit("key", { session: 37, key: "ArrowDown" });
    assert.equal(panel.selected, order.length - 1, "最后一条再按 ↓ 不动");
    ipc.emit("key", { session: 37, key: "Home" });
    ipc.emit("key", { session: 37, key: "PageDown" });
    assert.ok(panel.selected > 1, "PgDn 翻一屏");
    assert.deepEqual(ipc.calls, []);
  });

  await suite.test("← → 切换最近 / 收藏；没有收藏时给提示；搜索中留给输入框", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    assert.equal(panel.searching, true);
    const before = panel.selected;
    const event = keydown(panel, { key: "ArrowRight" });
    assert.equal(event.defaultPrevented, false, "搜索中 ← → 移动输入光标");
    assert.equal(panel.selected, before);
    assert.equal(panel.handList, "recent");
    panel.mode = "quick"; panel.query = "";
    ipc.emit("key", { session: 37, key: "ArrowRight" });
    assert.equal(panel.handList, "recent", "没有收藏就不切");
    assert.match(panel.notice, /还没有收藏/);
  });

  await suite.test("收藏标签：← → 来回切，切过去从第一条开始；数字对应当前标签", async (context) => {
    const list = items().map((item, index) => index < 3 ? { ...item, favorite: true, favorite_position: index + 1 } : item);
    const history = { items: list, total: list.length, recording: true, last_recorded_ms: null, store_status: null };
    const { panel } = await createPanel(context, PanelState, ipc, { history });
    panel.mode = "quick"; panel.selected = 2;
    assert.equal(panel.handList, "recent");
    assert.deepEqual(panel.handSource.map((item) => item.id).slice(0, 2), [104, 105]);
    ipc.emit("key", { session: 37, key: "ArrowRight" });
    assert.equal(panel.handList, "favorites");
    assert.equal(panel.selected, 0);
    assert.deepEqual(panel.handSource.map((item) => item.id), [101, 102, 103]);
    ipc.emit("key", { session: 37, key: "ArrowRight" });
    assert.equal(panel.handList, "favorites", "已经在收藏，再按 → 不动");
    ipc.emit("key", { session: 37, key: "2" });
    assert.deepEqual(ipc.calls.at(-1), { command: "pasteItem", session: 37, id: 102, mode: "paste" });
    panel.busy = false;
    ipc.emit("key", { session: 37, key: "ArrowLeft" });
    assert.equal(panel.handList, "recent");
    assert.equal(panel.currentItem.id, 104);
  });

  await suite.test("最近列表和搜索结果滚到底都接着取下一页", async (context) => {
    const dated = (id, copied_ms) => ({ ...items()[0], id, copied_ms, sort_order: 0 });
    const { panel } = await createPanel(context, PanelState, ipc,
      { history: { items: [dated(101, 30), dated(102, 29), dated(103, 28)], total: 5, recording: true, last_recorded_ms: null, store_status: null } });
    await flush();
    assert.equal(panel.recentMore, true);
    ipc.store.pages = [{ items: [dated(103, 28), dated(201, 10), dated(202, 9)], has_more: false }];
    ipc.calls.length = 0;
    panel.query = "";
    panel.mode = "quick";
    // 状态层测试不挂载组件、不跑 watch() 里的副作用：直接调用滚到底时触发的那一步。
    await panel.loadMore();
    assert.deepEqual(ipc.calls.filter((call) => call.after).map(({ query, after }) => ({ query, after })), [{ query: "", after: [28, 0] }]);
    assert.deepEqual(panel.visibleItems.map((item) => item.id), [101, 102, 103, 201, 202], "接在冻结的手牌后面，不重复");
    assert.equal(panel.recentMore, false);
    await panel.loadMore();
    assert.equal(ipc.calls.filter((call) => call.after).length, 1, "取完就不再请求");

    panel.mode = "search";
    panel.query = "合成";
    await flush();
    ipc.store.pages = [{ items: [dated(301, 5)], has_more: false }];
    ipc.calls.length = 0;
    panel.searchItems = [dated(110, 20), dated(111, 19)];
    panel.searchedQuery = "合成";
    panel.hasMore = true;
    await panel.loadMore();
    assert.deepEqual(ipc.calls.filter((call) => call.after).map(({ query, after }) => ({ query, after })), [{ query: "合成", after: [19, 0] }]);
    assert.deepEqual(panel.visibleItems.map((item) => item.id), [110, 111, 301]);
    assert.equal(panel.hasMore, false);
  });

  await suite.test("最近为空而常用有内容时落到常用", async (context) => {
    const list = items().slice(0, 3).map((item, index) => ({ ...item, favorite: true, favorite_position: index + 1 }));
    const { panel } = await createPanel(context, PanelState, ipc, { history: { items: list, total: 3, recording: true, last_recorded_ms: null, store_status: null } });
    assert.equal(panel.handList, "favorites");
  });

  await suite.test("Shift+Enter 始终只复制，Ctrl+Shift+Enter 才逐张放", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    panel.selected = 1;
    ipc.emit("key", { session: 37, key: "Space" });
    ipc.emit("key", { session: 37, key: "Space" });
    assert.deepEqual(panel.stack.map((item) => item.id), [102, 103]);
    ipc.emit("key", { session: 37, key: "Shift+Enter" });
    assert.deepEqual(ipc.calls, [], "有已选时 Shift+Enter 不执行");
    assert.match(panel.notice, /已选 2 张，Shift\+↵ 不会丢掉它们/);
    assert.deepEqual(panel.stack.map((item) => item.id), [102, 103], "已选没有被悄悄丢掉");
    panel.stack = [];
    ipc.emit("key", { session: 37, key: "Shift+Enter" });
    assert.deepEqual(ipc.calls, [{ command: "pasteItem", session: 37, id: 104, mode: "copy" }], "没有已选时只复制当前一张");
    panel.busy = false;
    panel.stack = items().slice(1, 3);
    ipc.emit("key", { session: 37, key: "Ctrl+Shift+Enter" });
    assert.deepEqual(ipc.calls.at(-1), { command: "startQueue", session: 37, ids: [102, 103], automatic: false, mode: "paste" });
    panel.busy = false;
    ipc.emit("key", { session: 37, key: "Enter" });
    assert.deepEqual(ipc.calls.at(-1), { command: "startQueue", session: 37, ids: [102, 103], automatic: true, mode: "paste" });
    panel.busy = false;
    ipc.emit("key", { session: 37, key: "Ctrl+Enter" });
    assert.deepEqual(ipc.calls.at(-1), { command: "startQueue", session: 37, ids: [102, 103], automatic: true, mode: "text" });
  });

  await suite.test("Backspace 放回最后一张，选中回到那一条", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    panel.selected = 0;
    ipc.emit("key", { session: 37, key: "Space" });
    assert.deepEqual(panel.stack.map((item) => item.id), [101]);
    ipc.emit("key", { session: 37, key: "Backspace" });
    assert.equal(panel.stack.length, 0);
    assert.equal(panel.currentItem.id, 101);
  });

  await suite.test("搜索框的plain数字不取用，Ctrl+数字才取用", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    const plain = keydown(panel, { key: "1" });
    assert.equal(plain.defaultPrevented, false);
    assert.deepEqual(ipc.calls, []);
    keydown(panel, { key: "1", ctrlKey: true });
    assert.deepEqual(ipc.calls, [{ command: "pasteItem", session: 37, id: 101, mode: "paste", selection: { revision: 3, nonce: 1 } }]);
  });

  await suite.test("Activated 逐张放也等 Enter、Ctrl、Shift 全部真实松开", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    panel.selected = 1;
    keydown(panel, { key: " ", code: "Space" });
    keyup(panel, { key: " ", code: "Space" });
    keydown(panel, { key: " ", code: "Space" });
    keyup(panel, { key: " ", code: "Space" });
    keydown(panel, { key: "Enter", ctrlKey: true, shiftKey: true });
    keyup(panel, { key: "Enter", ctrlKey: true, shiftKey: true });
    keyup(panel, { key: "Control", code: "ControlLeft", shiftKey: true });
    assert.deepEqual(ipc.calls, []);
    keyup(panel, { key: "Shift", code: "ShiftLeft" });
    assert.deepEqual(ipc.calls, [{ command: "startQueue", session: 37, ids: [102, 103], automatic: false, mode: "paste" }]);
    assert.deepEqual(panel.stack.map((item) => item.id), [102, 103]);
    // 松键提交路径同样在 IPC Promise continuation 之前接受入队事件。
    ipc.emit("queue", { session: 37, remaining: 2, total: 2, automatic: false, busy: false });
    assert.equal(panel.stack.length, 0);
    await flush();
  });

  await suite.test("被动提示仍保留当前那张牌，不回跳第一条", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.selected = 3;
    ipc.emit("paste-result", pasteResult({ hint_dwell_ms: 3000, hint_message: "只复制提示" }));
    assert.equal(panel.interaction, "passive");
    assert.equal(panel.currentItem.id, 104);
  });
});

test("v10 前端审查：冻结手牌、当前页数字、一叠和边界保护", async (suite) => {
  const { PanelState, ipc, cleanup } = await compilePanel();
  suite.after(cleanup);

  await suite.test("搜索结果含常用时 Ctrl+数字取到的就是键帽上那一条；只认 1–7", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    // 搜索结果里 108、109 是常用：排在最前，自成一组；键帽从看得见的第一条开始数。
    panel.searchItems = items().map((item) => item.id >= 108 ? { ...item, favorite: true, favorite_position: item.id - 107 } : item);
    panel.selected = 0;
    const keycap = (digit) => panel.handSource[panel.spread.visible[digit - 1]].id;
    assert.equal(keycap(1), 108);
    for (const digit of [1, 2, 3, 7]) {
      const expected = keycap(digit);
      keydown(panel, { key: String(digit), ctrlKey: true });
      assert.equal(ipc.calls.at(-1)?.id, expected, `Ctrl+${digit} 等于键帽 ${digit} 那张`);
      panel.busy = false;
    }
    ipc.calls.length = 0;
    for (const key of ["8", "9", "0"]) {
      const event = keydown(panel, { key, ctrlKey: true });
      assert.equal(event.defaultPrevented, true);
    }
    assert.deepEqual(ipc.calls, [], "Ctrl+8/9/0 不取用");
    // 选中滚到下面后，键帽跟着看得见的行重排，数字仍对应眼前的条目。
    const many = Array.from({ length: 30 }, (_, index) => ({ ...items()[0], id: 401 + index }));
    panel.searchItems = many;
    panel.selected = 25;
    const first = panel.handSource[panel.spread.visible[0]].id;
    assert.ok(first > 401, "滚动后第一条可见行不是第 1 条");
    keydown(panel, { key: "1", ctrlKey: true });
    assert.equal(ipc.calls.at(-1)?.id, first);
  });

  await suite.test("多选 2 张 → 进入搜索 → Enter / Ctrl+Enter 发出队列", async (context) => {
    for (const action of [{ key: "Enter", mode: "paste" }, { key: "Enter", ctrlKey: true, mode: "text" }]) {
      await context.test(`普通 quick 搜索 ${action.ctrlKey ? "Ctrl+" : ""}Enter`, async (subcontext) => {
        const { panel } = await createPanel(subcontext, PanelState, ipc);
        panel.mode = "quick"; panel.selected = 0;
        ipc.emit("key", { session: 37, key: "Space" });
        ipc.emit("key", { session: 37, key: "Space" });
        assert.deepEqual(panel.stack.map((item) => item.id), [101, 102]);
        panel.mode = "search"; panel.query = "别的词";
        panel.searchItems = items().slice(5);
        keydown(panel, action);
        assert.deepEqual(ipc.calls.at(-1), { command: "startQueue", session: 37, ids: [101, 102], automatic: true, mode: action.mode, selection: { revision: 3, nonce: 1 } });
        assert.doesNotMatch(panel.message, /无法确认/);
      });
      await context.test(`Activated 搜索 ${action.ctrlKey ? "Ctrl+" : ""}Enter（已选不在当前结果里）`, async (subcontext) => {
        const { panel } = await activatedSearch(subcontext, PanelState, ipc);
        panel.stack = [{ ...items()[0], id: 900 }, { ...items()[0], id: 901 }];
        keydown(panel, action); keyup(panel, action);
        if (action.ctrlKey) keyup(panel, { key: "Control", code: "ControlLeft" });
        assert.deepEqual(ipc.calls.at(-1), { command: "startQueue", session: 37, ids: [900, 901], automatic: true, mode: action.mode, selection: { revision: 3, nonce: 1 } });
      });
    }
  });

  await suite.test("面板可见时来了新复制：数字 1–7 对应的 id 不变，只给“新来 N 张”", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    const before = [1, 2, 3, 4, 5, 6, 7].map((digit) => panel.handSource[panel.digitTarget(digit)].id);
    ipc.store.history = { ...panel.history, items: [{ ...items()[0], id: 200 }, { ...items()[0], id: 201 }, ...items()] };
    ipc.emit("history-changed", { session: 37 });
    await flush(); await flush();
    assert.deepEqual([1, 2, 3, 4, 5, 6, 7].map((digit) => panel.handSource[panel.digitTarget(digit)].id), before);
    assert.equal(panel.arrivals, 2);
    ipc.emit("key", { session: 37, key: "1" });
    assert.deepEqual(ipc.calls.at(-1), { command: "pasteItem", session: 37, id: before[0], mode: "paste" });
  });

  await suite.test("Esc 逐层退出：看全 → 搜索 → 已选（可撤销）→ 收起", async (context) => {
    context.mock.timers.enable({ apis: ["setTimeout"] });
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.stack = items().slice(0, 2);
    panel.query = "周报";
    panel.navigate("Tab");
    assert.equal(panel.previewOpen, true, "搜索中 Tab 也能放大预览");
    keydown(panel, { key: "Escape" });
    assert.equal(panel.previewOpen, false);
    assert.equal(panel.query, "周报");
    keydown(panel, { key: "Escape" });
    assert.equal(panel.query, "", "第二下清空搜索");
    assert.equal(panel.handList, "recent", "并回到“最近”");
    assert.equal(panel.stack.length, 2);
    keydown(panel, { key: "Escape" });
    assert.equal(panel.stack.length, 0, "第三下清空已选");
    assert.match(panel.notice, /Ctrl\+Z 恢复/);
    const undo = keydown(panel, { key: "z", ctrlKey: true });
    assert.equal(undo.defaultPrevented, true);
    assert.deepEqual(panel.stack.map((item) => item.id), [101, 102], "Ctrl+Z 恢复已选");
    panel.stack = [];
    keydown(panel, { key: "ArrowDown" });
    assert.deepEqual(ipc.calls, []);
    keydown(panel, { key: "Escape" });
    assert.deepEqual(ipc.calls, [{ command: "hidePanel", session: 37 }], "最后收起面板");
  });

  await suite.test("搜索框删空仍可编辑，数字、空格、退格和删除不取用内容", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.query = "";
    assert.equal(panel.searching, false);
    for (const key of [..."0123456789 a", "Backspace", "Delete", "ArrowRight"]) {
      assert.equal(keydown(panel, { key }).defaultPrevented, false, key);
    }
    assert.equal(panel.stack.length, 0);
    assert.deepEqual(ipc.calls, []);
    keydown(panel, { key: "3", code: "Digit3", ctrlKey: true });
    assert.equal(ipc.calls.at(-1)?.id, panel.handSource[2].id);
  });

  await suite.test("收藏不依赖最近缓存，当前会话增删同步且最近数字不动", async (context) => {
    const old = { ...items()[0], id: 9876, favorite: true, favorite_position: 1 };
    const { panel } = await createPanel(context, PanelState, ipc, { favorites: [old] });
    await flush();
    panel.mode = "quick";
    const ids = panel.handSource.map((item) => item.id);
    await panel.toggleFavorite(101);
    assert.deepEqual(panel.handSource.map((item) => item.id), ids);
    panel.switchHandList("favorites");
    assert.deepEqual(panel.handSource.map((item) => item.id), [9876, 101]);
    await panel.toggleFavorite(9876);
    assert.deepEqual(panel.handSource.map((item) => item.id), [101]);
    await panel.toggleFavorite(101);
    assert.equal(panel.handList, "recent");
    assert.deepEqual(panel.handSource.map((item) => item.id), ids);
  });

  await suite.test("不可见行和未完成的查询不能取用或删除", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    for (const pending of [false, true]) {
      panel.searchPending = pending;
      panel.rowVisible = () => pending;
      keydown(panel, { key: "Enter" });
      keydown(panel, { key: "1", ctrlKey: true });
      panel.pressDelete();
      assert.deepEqual(ipc.calls, []);
    }
  });

  await suite.test("滚轮翻列表并选中指针底下那条；短列表和到头后只换选中；放大预览时不动", async (context) => {
    const many = Array.from({ length: 40 }, (_, index) => ({ ...items()[0], id: 101 + index }));
    const { panel } = await createPanel(context, PanelState, ipc, { history: { items: many, total: 40, recording: true, last_recorded_ms: null, store_status: null } });
    panel.mode = "quick"; panel.selected = 0;
    // 指针停在可视区第三行的位置（分组标题 24，行高 40）。
    const pointer = 24 + 40 * 2 + 10;
    panel.scrollList(3, pointer);
    assert.equal(panel.spread.visible[0], 3, "翻了三行");
    const under = panel.spread.rows[panel.selected];
    assert.ok(under.y - panel.spread.scroll <= pointer && pointer < under.y - panel.spread.scroll + under.h, "选中的就在指针底下");
    panel.scrollList(-3, pointer);
    assert.equal(panel.spread.scroll, 0, "翻回顶上，分组标题也露出来");
    assert.equal(panel.selected, 2);
    panel.scrollList(100, pointer);
    assert.ok(panel.spread.visible.includes(39), "翻到底");
    panel.scrollList(100, pointer);
    assert.equal(panel.selected, 39, "已经到底就把选中项走到头");
    panel.previewOpen = true;
    panel.scrollList(-3, pointer);
    assert.equal(panel.selected, 39, "放大预览时滚轮留给预览");
  });

  await suite.test("放得下的短列表：滚轮只换选中", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc, { history: { items: items().slice(0, 4), total: 4, recording: true, last_recorded_ms: null, store_status: null } });
    panel.mode = "quick"; panel.selected = 1;
    panel.scrollList(2, 100);
    assert.equal(panel.selected, 3);
    panel.scrollList(-9, 100);
    assert.equal(panel.selected, 0);
  });

  await suite.test("鼠标指到哪条选中哪条，列表不跟着滚；菜单开着、忙时和没完整露出的行不换", async (context) => {
    const many = Array.from({ length: 40 }, (_, index) => ({ ...items()[0], id: 101 + index }));
    const { panel } = await createPanel(context, PanelState, ipc, { history: { items: many, total: 40, recording: true, last_recorded_ms: null, store_status: null } });
    panel.mode = "quick"; panel.selected = 0;
    const last = panel.spread.visible.at(-1);
    panel.hover(last);
    assert.equal(panel.selected, last);
    assert.equal(panel.spread.scroll, 0);
    panel.hover(last + 1);
    assert.equal(panel.selected, last, "半露的行不选，免得列表自己滚起来");
    panel.menu = { id: 101, x: 0, y: 0 };
    panel.hover(1);
    panel.menu = null; panel.busy = true;
    panel.hover(1);
    assert.equal(panel.selected, last);
    panel.busy = false;
    panel.hover(1);
    assert.equal(panel.selected, 1);
    assert.deepEqual(ipc.calls, [], "只换选中，不取用");
  });

  await suite.test("空格再按一次就不选了，其余已选的顺序不变", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick"; panel.selected = 0;
    for (let i = 0; i < 3; i++) ipc.emit("key", { session: 37, key: "Space" });
    panel.selected = 1;
    ipc.emit("key", { session: 37, key: "Space" });
    assert.deepEqual(panel.stack.map((item) => item.id), [101, 103]);
    assert.equal(panel.selected, 1, "取消时留在这一条");
  });

  await suite.test("搜索里最后一个词是类型、时间或程序名：Tab 换成筛选，Backspace 逐个去掉", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.history = { ...panel.history, items: items().map((item, index) => index ? item : { ...item, source: "chrome.exe", source_name: "Google Chrome" }) };
    panel.query = "周报 昨天";
    assert.equal(panel.filterHint.label, "昨天");
    keydown(panel, { key: "Tab" });
    assert.equal(panel.query, "周报");
    assert.equal(panel.previewOpen, false, "采用筛选时不放大预览");
    assert.deepEqual(panel.filterChips.map((chip) => chip.label), ["昨天"]);
    panel.query = "周报 今天";
    assert.equal(panel.filterHint, null, "时间已经筛过，不再提示");
    panel.query = "chr";
    keydown(panel, { key: "Tab" });
    assert.equal(panel.filter.source, "chrome.exe");
    assert.deepEqual(panel.filterChips.map((chip) => chip.label), ["昨天", "Google Chrome"]);
    assert.equal(panel.searching, true, "搜索框空着，只有筛选也算搜索");
    keydown(panel, { key: "Backspace" });
    assert.equal(panel.filter.source, undefined);
    keydown(panel, { key: "Backspace" });
    assert.equal(panel.filterCount, 0);
    panel.query = "普通内容";
    keydown(panel, { key: "Tab" });
    assert.equal(panel.previewOpen, true, "没有筛选提示时 Tab 放大预览");
  });

  await suite.test("搜索中点“收藏”：清空搜索并切过去", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.favorites = [{ ...items()[0], id: 200, favorite: true, favorite_position: 1 }];
    panel.query = "找点什么";
    assert.equal(panel.searching, true);
    await panel.openTab("favorites");
    assert.equal(panel.query, "");
    assert.equal(panel.handList, "favorites");
  });

  await suite.test("新复制和复用置顶不重排冻结手牌，下次呼出才采用新顺序", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    const before = panel.handSource.map((item) => item.id);
    const added = { ...items()[0], id: 100 };
    const next = [added, ...items()];
    ipc.store.history = { ...panel.history, items: next };
    ipc.emit("history-changed", { session: 37 });
    await flush(); await flush();
    assert.deepEqual(panel.handSource.map((item) => item.id), before);
    const reused = [next[5], ...next.filter((item) => item.id !== next[5].id)];
    ipc.store.history = { ...panel.history, items: reused };
    ipc.emit("history-changed", { session: 37 });
    await flush(); await flush();
    assert.deepEqual(panel.handSource.map((item) => item.id), before);
    ipc.emit("shown", shown({ session: 38, history: { ...panel.history, items: next } }));
    assert.equal(panel.handSource[0].id, 100);
  });

  await suite.test("一叠跨隐藏和呼出保留，Backspace 退回及队列确认入队才清空", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    panel.selected = 0;
    panel.takeCurrent(); panel.takeCurrent();
    assert.deepEqual(panel.stack.map((item) => item.id), [101, 102]);
    ipc.emit("hidden", { session: 37 });
    assert.equal(panel.stack.length, 2);
    ipc.emit("shown", shown({ session: 38 }));
    assert.deepEqual(panel.stack.map((item) => item.id), [101, 102]);
    panel.untake();
    assert.deepEqual(panel.stack.map((item) => item.id), [101]);
    const starting = panel.startStackQueue(false, "paste");
    assert.deepEqual(ipc.calls.at(-1), { command: "startQueue", session: 38, ids: [101], automatic: false, mode: "paste" });
    assert.equal(panel.stack.length, 1, "IPC resolve 之前不能先清 stack");
    // 事件故意先于 startQueue 的 Promise continuation 到达，回归早到事件被漏掉的竞态。
    ipc.emit("queue", { session: 38, remaining: 1, total: 1, automatic: false, busy: false });
    assert.equal(panel.stack.length, 0);
    await starting;
  });

  await suite.test("旧会话或参数不匹配的队列事件不能清栈，真正确认仍可随后到达", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    panel.stack = items().slice(0, 2);
    const starting = panel.startStackQueue(true, "paste");
    assert.equal(ipc.calls.at(-1)?.command, "startQueue");
    for (const event of [
      { session: 36, remaining: 2, total: 2, automatic: true, busy: false },
      { session: 37, remaining: 1, total: 1, automatic: true, busy: false },
      { session: 37, remaining: 2, total: 2, automatic: false, busy: false },
    ]) {
      ipc.emit("queue", event);
      assert.deepEqual(panel.stack.map((item) => item.id), [101, 102]);
    }
    ipc.emit("queue", { session: 37, remaining: 2, total: 2, automatic: true, busy: true });
    assert.equal(panel.stack.length, 0);
    await starting;
  });

  await suite.test("入队确认只消费提交时的快照，提交后变化的一叠必须保留", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    panel.stack = items().slice(0, 2);
    const starting = panel.startStackQueue(false, "paste");
    assert.equal(ipc.calls.at(-1)?.command, "startQueue");
    panel.stack = [...panel.stack, items()[2]];
    ipc.emit("queue", { session: 37, remaining: 2, total: 2, automatic: false, busy: false });
    assert.deepEqual(panel.stack.map((item) => item.id), [101, 102, 103]);
    // 后续进度事件没有待确认快照，也不能把后来的一叠清掉。
    ipc.emit("queue", { session: 37, remaining: 1, total: 2, automatic: false, busy: true });
    assert.deepEqual(panel.stack.map((item) => item.id), [101, 102, 103]);
    await starting;
  });

  await suite.test("队列 IPC 失败保留一叠，之后的无关确认不能补清", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    panel.stack = items().slice(0, 2);
    ipc.rejectNextQueue();
    await panel.startStackQueue(true, "paste");
    await flush();
    assert.equal(ipc.calls.at(-1)?.command, "startQueue");
    assert.deepEqual(panel.stack.map((item) => item.id), [101, 102]);
    assert.equal(panel.busy, false);
    ipc.emit("queue", { session: 37, remaining: 2, total: 2, automatic: true, busy: false });
    assert.deepEqual(panel.stack.map((item) => item.id), [101, 102]);
  });

  await suite.test("搜索一叠接受普通、Ctrl、Ctrl+Shift Enter，拒绝 Shift+Enter 启动队列", async (context) => {
    for (const action of [
      { key: "Enter", automatic: true, mode: "paste" },
      { key: "Enter", ctrlKey: true, automatic: true, mode: "text" },
      { key: "Enter", ctrlKey: true, shiftKey: true, automatic: false, mode: "paste" },
    ]) {
      await context.test(`${action.ctrlKey ? "Ctrl+" : ""}${action.shiftKey ? "Shift+" : ""}Enter`, async (subcontext) => {
        const { panel } = await activatedSearch(subcontext, PanelState, ipc);
        panel.stack = items().slice(0, 2);
        keydown(panel, action); keyup(panel, action);
        if (action.ctrlKey) keyup(panel, { key: "Control", code: "ControlLeft", shiftKey: action.shiftKey });
        if (action.shiftKey) keyup(panel, { key: "Shift", code: "ShiftLeft" });
        assert.deepEqual(ipc.calls.at(-1), { command: "startQueue", session: 37, ids: [101, 102], automatic: action.automatic, mode: action.mode, selection: { revision: 3, nonce: 1 } });
      });
    }
    await context.test("Shift+Enter", async (subcontext) => {
      const { panel } = await activatedSearch(subcontext, PanelState, ipc);
      panel.stack = items().slice(0, 2); panel.selected = 2;
      const action = { key: "Enter", shiftKey: true };
      keydown(panel, action); keyup(panel, action);
      keyup(panel, { key: "Shift", code: "ShiftLeft" });
      assert.deepEqual(ipc.calls, [], "有已选时 Shift+Enter 不执行，也不启动队列");
      assert.match(panel.notice, /不会丢掉它们/);
      assert.equal(panel.stack.length, 2);
    });
  });

  await suite.test("首尾边界：首条 PgUp、末条 PgDn 不动", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick"; panel.selected = 0;
    ipc.emit("key", { session: 37, key: "PageUp" });
    assert.equal(panel.selected, 0, "首条 PgUp 不动");
    for (let step = 0; step < 4; step += 1) ipc.emit("key", { session: 37, key: "PageDown" });
    assert.equal(panel.selected, 8, "翻屏不越过最后一条");
    ipc.emit("key", { session: 37, key: "PageDown" });
    assert.equal(panel.selected, 8, "末条 PgDn 不动");
    for (let step = 0; step < 4; step += 1) ipc.emit("key", { session: 37, key: "PageUp" });
    assert.equal(panel.selected, 0);
  });

  await suite.test("已选的牌不响应数字和单击单独取用；删除时同步移出已选", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick"; panel.selected = 0;
    panel.takeCurrent(); panel.selected = 0;
    await panel.choose(0, "paste");
    panel.chooseByMouse(0, click());
    ipc.emit("key", { session: 37, key: "1" });
    assert.deepEqual(ipc.calls, []);
    assert.match(panel.notice, /已在已选里/);
    ipc.emit("key", { session: 37, key: "Delete:down" });
    await flush();
    assert.deepEqual(ipc.calls, [{ command: "deleteItems", ids: [101] }]);
    assert.equal(panel.stack.length, 0, "删掉的牌从已选里移除");
  });

  await suite.test("已选的一起删、一起收藏：收藏的留下，撤销标签报条数", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick"; panel.selected = 0;
    for (let i = 0; i < 3; i++) panel.takeCurrent();
    ipc.store.kept = [102];
    ipc.emit("key", { session: 37, key: "Delete:down" });
    await flush();
    assert.deepEqual(ipc.calls, [{ command: "deleteItems", ids: [101, 102, 103] }]);
    assert.deepEqual(panel.stack.map((item) => item.id), [102]);
    assert.equal(panel.undo.text, "2 条已放进回收站，收藏的 1 条没删");
    assert.equal(panel.history.total, 7);
    assert.equal(panel.handSource.some((item) => [101, 103].includes(item.id)), false);
    ipc.calls.length = 0;
    ipc.emit("key", { session: 37, key: "Delete:down" });
    await flush();
    assert.match(panel.message, /收藏的不会一起删/);

    panel.selected = panel.handSource.findIndex((item) => item.id === 104);
    panel.takeCurrent();
    ipc.calls.length = 0;
    ipc.store.favorites = [102, 104].map((id) => ({ ...items()[id - 101], favorite: true, favorite_position: id }));
    ipc.emit("key", { session: 37, key: "Ctrl+D" });
    await flush();
    assert.deepEqual(ipc.calls[0], { command: "setFavorites", ids: [102, 104], favorite: true });
    assert.deepEqual(panel.favorites.map((item) => item.id), [102, 104]);
    assert.equal(panel.stack.length, 0);
    assert.equal(panel.notice, "已收藏 2 条");
  });

  await suite.test("菜单开着时标出的快捷键作用于这一条，其它键只收起菜单；Ctrl+J 对已选整批生效", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick"; panel.selected = 1;
    const menu = () => { panel.menu = { id: 102, x: 0, y: 0 }; };
    menu(); ipc.emit("key", { session: 37, key: "3" }); await flush();
    assert.deepEqual([panel.menu, ipc.calls.length], [null, 0]);
    menu(); ipc.emit("key", { session: 37, key: "Escape" }); await flush();
    assert.deepEqual([panel.menu, ipc.calls.length], [null, 0]);
    menu(); ipc.emit("key", { session: 37, key: "Ctrl+J" }); await flush();
    assert.deepEqual(ipc.calls, [{ command: "pasteItem", session: 37, id: 102, mode: "flat" }]);
    panel.busy = false; ipc.calls.length = 0;
    menu(); ipc.emit("key", { session: 37, key: "Ctrl+E" }); await flush();
    assert.deepEqual(ipc.calls, [{ command: "startSearch", session: 37 }]);
    ipc.calls.length = 0;
    panel.stack = items().slice(0, 2);
    ipc.emit("key", { session: 37, key: "Ctrl+J" }); await flush();
    assert.deepEqual([ipc.calls[0].command, ipc.calls[0].ids, ipc.calls[0].mode], ["startQueue", [101, 102], "flat"]);
  });

  await suite.test("编辑：快速模式先进搜索拿焦点；保存改原来那条，接着粘贴；收起时留草稿", async (context) => {
    const harness = await createPanel(context, PanelState, ipc);
    const { panel } = harness;
    panel.mode = "quick"; panel.selected = 1;
    ipc.store.fullText = "原文\r\n第二行";
    const open = async () => {
      panel.startEdit();
      if (panel.mode === "quick") {
        assert.equal(ipc.calls.at(-1).command, "startSearch");
        assert.equal(panel.editing, null, "拿到焦点前不开编辑框");
        const switching = ipc.emit("mode", { session: panel.session, mode: "search" });
        await flush(); await harness.runFrame(); await harness.runFrame(); await switching;
      }
      await flush();
    };
    await open();
    assert.equal(panel.editing.text, "原文\n第二行");
    // 编辑框开着：面板自己的键、取用、删除都不生效。
    ipc.calls.length = 0;
    keydown(panel, { key: "1", ctrlKey: true }); keydown(panel, { key: "Delete", ctrlKey: true }); keydown(panel, { key: "Enter" });
    await panel.choose(0, "paste", click());
    ipc.emit("key", { session: 37, key: "Ctrl+D" });
    await flush();
    assert.deepEqual(ipc.calls, []);
    // Esc：没改动直接关；改过先提醒一次。
    panel.editing.text = "改过";
    keydown(panel, { key: "Escape" });
    assert.match(panel.editing.error, /还没保存/);
    // 保存失败：编辑框留着，原因照实显示。
    ipc.rejectNextMutation();
    keydown(panel, { key: "s", ctrlKey: true });
    await flush();
    assert.equal(panel.editing.error, "磁盘满了，腾点地方再试");
    // 改成和 103 一样：103 并进来，从列表里去掉，然后粘贴这一条。
    ipc.calls.length = 0;
    ipc.store.edited = { item: { ...items()[1], preview: "改过" }, removed: [103], changed: true };
    keydown(panel, { key: "Enter", ctrlKey: true });
    await flush(); await flush();
    assert.equal(panel.editing, null);
    assert.deepEqual(ipc.calls.map(({ command, id, text, mode }) => ({ command, id, text, mode })), [
      { command: "editItem", id: 102, text: "改过", mode: undefined }, { command: "pasteItem", id: 102, text: undefined, mode: "paste" }]);
    assert.equal(panel.currentItem.preview, "改过");
    assert.equal(panel.handSource.some((item) => item.id === 103), false);
    assert.equal(panel.undo.text, "已保存修改");
    // 没保存就收起：再编辑同一条时放回来。
    panel.busy = false;
    await open();
    panel.editing.text = "写到一半";
    ipc.emit("hidden", { session: 37 });
    assert.equal(panel.editing, null);
    ipc.emit("shown", shown({ session: 38 }));
    await flush();
    panel.selected = 1;
    await open();
    assert.equal(panel.editing.text, "写到一半");
    assert.match(panel.editing.error, /没保存/);
  });

  await suite.test("start_queue 返回的中文原因原样显示，不当成通用失败", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    panel.stack = items().slice(0, 2);
    ipc.rejectNextQueue("逐张放不支持“只复制”模式");
    await panel.startStackQueue(false, "paste");
    await flush();
    assert.equal(panel.message, "逐张放不支持“只复制”模式");
    assert.equal(panel.busy, false);
    assert.equal(panel.stack.length, 2);
  });

  await suite.test("避让外形：列表固定，不随选中变化；拖牌时不带；没有手牌画面时为 null", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick"; panel.selected = 0;
    const list = { left: 54, top: 0, width: 852, height: 505 };
    assert.deepEqual({ ...panel.avoidOutline }, list);
    for (const index of [3, 8]) { panel.selected = index; assert.deepEqual({ ...panel.avoidOutline }, list, `选中第 ${index + 1} 条时外形不变`); }
    panel.switchHandList("favorites");
    assert.deepEqual({ ...panel.avoidOutline }, list);
    panel.dragging = true;
    assert.equal(panel.avoidOutline, undefined, "拖牌期间不带 avoid");
    panel.dragging = false;
    ipc.emit("hidden", { session: 37 });
    assert.equal(panel.avoidOutline, null);
  });

  await suite.test("逐张放异常停止：小指示停留显示原因，没放出去的下次呼出放回已选并提示", async (context) => {
    context.mock.timers.enable({ apis: ["setTimeout"] });
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.stack = [];
    ipc.emit("hidden", { session: 37, queue: true });
    const stop = { session: 37, remaining: 0, total: 4, automatic: false, busy: false, error: "两分钟没粘贴，逐张放已停止。重新选择剩下的", stopped: "idle_timeout", remaining_ids: [103, 999, 101] };
    ipc.emit("queue", stop);
    ipc.emit("hidden", { session: 37 });
    assert.equal(panel.queue?.error, stop.error, "收起后小指示仍显示原因");
    context.mock.timers.tick(3300);
    assert.equal(panel.queue, null, "约 3 秒后消失");
    ipc.emit("shown", shown({ session: 38 }));
    assert.deepEqual(panel.stack.map((item) => item.id), [103, 101], "按原顺序放回，过滤已不存在的");
    assert.match(panel.notice, /上次还剩 2 张没粘贴，已放回已选/);
  });

  for (const stopped of ["done", "cancelled", "escape"]) {
    await suite.test(`逐张放正常结束（${stopped}）不放回、不提示`, async (context) => {
      const { panel } = await createPanel(context, PanelState, ipc);
      panel.stack = [];
      ipc.emit("queue", { session: 37, remaining: 0, total: 2, automatic: false, busy: false, error: null, stopped, remaining_ids: [101] });
      assert.equal(panel.queue, null);
      ipc.emit("hidden", { session: 37 });
      ipc.emit("shown", shown({ session: 38 }));
      assert.equal(panel.stack.length, 0);
      assert.equal(panel.notice, "");
    });
  }

  await suite.test("已选跨呼出保留时，呼出给轻提示", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.stack = items().slice(0, 2);
    ipc.emit("hidden", { session: 37 });
    ipc.emit("shown", shown({ session: 38 }));
    assert.match(panel.notice, /还有 2 张已选/);
  });

  await suite.test("收起后清掉手牌画面，下一次 panel:shown 前不留旧牌", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    panel.selected = 3;
    assert.ok(panel.handSource.length > 0);
    ipc.emit("hidden", { session: 37 });
    assert.equal(panel.visible, false);
    assert.equal(panel.history.items.length, 0);
    assert.equal(panel.handSource.length, 0);
    assert.equal(panel.selected, 0);
    assert.equal(panel.query, "");
    ipc.emit("shown", shown({ session: 38, history: { items: items().slice(0, 3), total: 3, recording: true, last_recorded_ms: null, store_status: null } }));
    assert.deepEqual(panel.handSource.map((item) => item.id), [101, 102, 103]);
  });

  await suite.test("已选第 33 张在前端拦住并给出明确提示", async (context) => {
    const many = Array.from({ length: 40 }, (_, index) => ({ ...items()[0], id: 101 + index }));
    const history = { items: many, total: many.length, recording: true, last_recorded_ms: null, store_status: null };
    const { panel } = await createPanel(context, PanelState, ipc, { history });
    panel.mode = "quick"; panel.selected = 0;
    for (let index = 0; index < 32; index++) panel.takeCurrent();
    assert.equal(panel.stack.length, 32);
    panel.selected = 32; panel.takeCurrent();
    assert.equal(panel.stack.length, 32);
    assert.match(panel.notice, /最多选 32 张/);
    assert.deepEqual(ipc.calls, []);
  });

  await suite.test("搜索 Esc 先清空搜索词，空搜索词时再按才收起", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.query = "待清空";
    keydown(panel, { key: "Escape" });
    assert.equal(panel.query, "");
    assert.equal(panel.mode, "search");
    assert.deepEqual(ipc.calls, []);
    keydown(panel, { key: "Escape" });
    assert.deepEqual(ipc.calls, [{ command: "hidePanel", session: 37 }]);
  });
});

test("九种牌面判定与网址拆分（纯函数）", async (suite) => {
  const { cards, cleanup } = await compilePanel();
  suite.after(cleanup);
  const text = (preview) => ({ kind: "文本", preview, file_names: [] });
  const cases = [
    ["short", text("周四下午三点过设计稿")],
    ["short", text("收到，谢谢！")],
    ["long", text("本周进展\n手牌改成每手七张，牌摆得更平。")],
    ["long", text("好的，那我先把初稿发你，有空帮忙看看，晚点再对一下细节。")],
    ["link", text("https://github.com/eiaao/nianlai/pull/31")],
    ["link", text("www.zhihu.com/question/20297180")],
    ["code", text("const hand = await openHand({\n  near: caret,\n});")],
    ["code", text("git pull --rebase")],
    ["image", { kind: "图片", preview: "图片 1280×720", file_names: [] }],
    ["color", text("#C8432B")],
    ["color", text("rgb(58, 110, 165)")],
    ["color", text("hsl(9, 65%, 48%)")],
    ["file", { kind: "文件", preview: "", file_names: ["设计稿-v10.pdf", "图标源文件.zip"] }],
    ["mail", text("hugh@nianlai.app")],
    ["number", text("138 0000 1234")],
    ["number", text("6222 0210 0112 3456 789")],
    ["number", text("91310000MA1234567X")],
    ["number", text("2026-1108-0031")],
    ["short", text("")],
    ["long", { kind: "富文本", preview: "第一行\n第二行", file_names: [] }],
  ];
  for (const [kind, item] of cases) {
    await suite.test(`${kind}：${item.preview || item.file_names.join("、") || "（空）"}`, () => {
      assert.equal(cards.cardKind(item), kind);
    });
  }
  await suite.test("不是颜色、网址、邮箱、号码的近似文本", () => {
    for (const value of ["#C8432", "rgb(1,2)", "github", "a@b", "12345", "第 3 版", "hello world"]) {
      assert.ok(["short", "long"].includes(cards.cardKind(text(value))), value);
    }
  });
  await suite.test("相似网址：末两段墨色、前缀淡色，彼此可区分", () => {
    const parts = [
      "https://github.com/eiaao/nianlai/pull/31",
      "https://github.com/eiaao/nianlai/pull/32",
      "https://github.com/eiaao/nianlai/issues/31",
      "https://github.com/eiaao/nianlai/pull/31/files",
      "https://github.com/tauri-apps/tauri/issues/31",
    ].map((url) => cards.linkParts(url));
    assert.deepEqual(parts.map((part) => part.host), Array(5).fill("github.com"));
    assert.deepEqual(parts.map((part) => part.tail), ["pull/31", "pull/32", "issues/31", "31/files", "issues/31"]);
    assert.deepEqual(parts.map((part) => part.prefix), ["/eiaao/nianlai/", "/eiaao/nianlai/", "/eiaao/nianlai/", "/eiaao/nianlai/pull/", "/tauri-apps/tauri/"]);
    assert.equal(new Set(parts.map((part) => part.prefix + part.tail)).size, 5);
    assert.deepEqual(cards.linkParts("https://www.figma.com/"), { href: "https://www.figma.com/", host: "figma.com", prefix: "", tail: "" });
    assert.equal(cards.linkParts("https://a.com/x?q=1 y"), null);
  });
  await suite.test("搜索命中在一行后半句时，从命中前面一点开始显示", () => {
    assert.equal(cards.hitStart("会议地点改到三楼", ["地点"]), 0, "看得见就从头显示");
    assert.equal(cards.hitStart("没有这个词", ["会议"]), 0);
    const text = `cmd.exe /c "pnpm tauri build --no-bundle" && cp target/release/nianlai.exe`;
    const from = cards.hitStart(text, ["NIANLAI"]);
    assert.equal(text.slice(from), "lease/nianlai.exe");
    assert.equal(cards.hitStart(`${"长".repeat(30)}😀一二三四五目标`, ["目标"]), 30, "不切开代理对");
    assert.equal(cards.hitStart(`前面 ${"a".repeat(80)}b`, ["b", "前面"]), 0, "多个词以最靠前的为准");
  });
  await suite.test("避让外形的数值与推导", () => {
    // 底板 70, 13, 820 × 476，四边各加 16px 阴影；上边裁到窗口内。左右居中。
    assert.deepEqual(cards.listOutline(), { left: 70 - 16, top: 0, width: 820 + 32, height: 13 + 476 + 16 });
    assert.deepEqual(cards.listOutline(), { left: 54, top: 0, width: 852, height: 505 });
    assert.equal(cards.ORIGIN_X * 2 + cards.PANEL_W, cards.WINDOW_W);
  });
  await suite.test("颜色值换算：rgb 输入附 HEX，HSL 正确", () => {
    const color = cards.colorValue("rgb(200, 67, 43)");
    assert.equal(color.hex, "#C8432B");
    assert.deepEqual(color.hsl, [9, 65, 48]);
    assert.deepEqual(cards.colorValue("#fff").rgb, [255, 255, 255]);
  });
  await suite.test("换选中时没有一行移动，一组里数字 1–7 都有对应的行", () => {
    const many = ["短", "长".repeat(400), "一\n二\n三\n四\n五", "https://example.com/a/b/c"].flatMap((preview, index) => [0, 1, 2].map((n) => ({ ...text(preview), id: index * 3 + n, copied_ms: 0 })));
    const first = cards.spreadLayout(many, 0, 0, () => "刚才");
    assert.ok(first.visible.length >= cards.FAN);
    for (const selected of first.visible) assert.deepEqual(cards.spreadLayout(many, selected, 0, () => "刚才"), first, `选中 ${selected}`);
  });
  await suite.test("网址和路径从中间省略，别的内容不拆", () => {
    assert.deepEqual(cards.middleCut("https://github.com/eiaao/nianlai/pull/81/files"), { head: "github.com/eiaao/nia", tail: "nlai/pull/81/files" });
    assert.equal(cards.middleCut("D:\\project\\nianlai\\release\\0.1.4\\nianlai.exe").tail, "\\0.1.4\\nianlai.exe".slice(-18));
    assert.equal(cards.middleCut("/usr/local/bin/node").tail, "usr/local/bin/node".slice(-18));
    for (const value of ["今天 1/2 完成", "/help", "第一行\nD:\\a", "and/or"]) assert.equal(cards.middleCut(value), null, value);
  });
  await suite.test("预览用等宽字体的内容", () => {
    const mono = (value) => cards.isMono(value, cards.cardKind(text(value)));
    for (const value of ["git log --oneline", "D:\\project\\nianlai\\a.exe", "https://example.com/x", "error[E0308]\n  --> a.rs:1\n   |\n   | ^^^"]) assert.equal(mono(value), true, value);
    for (const value of ["今天开会", "第一段\n\n第二段", "　　全角缩进\n　　也是正文"]) assert.equal(mono(value), false, value);
  });
  await suite.test("打字筛选：至少两个字，认类型、时间和程序名的任意单词开头", () => {
    const now = new Date(2026, 11, 22, 1).getTime();
    const sources = cards.sourceOptions([
      { source: "chrome.exe", source_name: "Google Chrome" }, { source: "GameViewer.exe", source_name: "网易UU远程" },
      { source: "来源不明", source_name: null }, { source: "chrome.exe", source_name: null },
    ]);
    assert.deepEqual(sources.map((option) => option.label), ["Google Chrome", "网易UU远程"]);
    const hint = (query, filter = {}) => cards.suggestFilter(query, filter, now, sources)?.label ?? null;
    assert.equal(hint("图片"), "图片");
    assert.equal(hint("截图"), "图片");
    assert.equal(hint("会议 昨天"), "昨天");
    assert.equal(hint("7天"), "近 7 天");
    assert.equal(hint("Chrome"), "Google Chrome");
    assert.equal(hint("gamev"), "网易UU远程");
    assert.equal(hint("图"), null, "一个字不提示");
    assert.equal(hint("昨天 会议"), null, "只看最后一个词");
    assert.equal(hint("图片", { kind: "文件" }), null);
    assert.equal(hint(""), null);
    const yesterday = cards.suggestFilter("昨天", {}, now, sources).patch;
    assert.equal(yesterday.since_ms, new Date(2026, 11, 21).getTime());
    assert.equal(yesterday.before_ms, new Date(2026, 11, 22).getTime());
  });
  await suite.test("列表版面：选中项总在可视区，顶边不切半截，看得见的行连续", () => {
    const many = Array.from({ length: 40 }, (_, index) => ({ ...text(`第 ${index} 条`), id: index, copied_ms: 0 }));
    let scroll = 0;
    for (const selected of [0, 5, 12, 30, 39, 20, 3]) {
      const layout = cards.spreadLayout(many, selected, scroll, () => "更早");
      scroll = layout.scroll;
      assert.ok(layout.visible.includes(selected), `选中 ${selected} 可见`);
      for (let index = 1; index < layout.visible.length; index++) assert.equal(layout.visible[index], layout.visible[index - 1] + 1);
      const blocks = [...layout.heads.map((head) => ({ y: head.y, h: cards.HEAD_H })), ...layout.rows];
      assert.ok(blocks.every((block) => !(block.y < scroll - 0.5 && block.y + block.h > scroll + 0.5)), `顶边不切半截（选中 ${selected}）`);
    }
  });
  await suite.test("时间分组", () => {
    const now = new Date(2026, 10, 12, 14, 32).getTime();
    assert.equal(cards.timeGroup(now - 5 * 60_000, now), "刚才");
    assert.equal(cards.timeGroup(new Date(2026, 10, 12, 9, 0).getTime(), now), "今天上午");
    assert.equal(cards.timeGroup(new Date(2026, 10, 12, 12, 30).getTime(), now), "今天下午");
    assert.equal(cards.timeGroup(new Date(2026, 10, 11, 20, 0).getTime(), now), "昨天");
    assert.equal(cards.timeGroup(new Date(2026, 10, 10, 20, 0).getTime(), now), "这周早些时候");
    assert.equal(cards.timeGroup(new Date(2026, 10, 1).getTime(), now), "更早");
    assert.equal(cards.relativeTime(new Date(2026, 10, 11, 14, 51).getTime(), now), "昨天 14:51");
  });
});

test("v11 HandCard 藏印与普通点击接线", () => {
  const source = readFileSync(join(root, "src/lib/panel/HandCard.svelte"), "utf8");
  assert.match(source, /<i class="sl">藏<\/i>/);
  assert.doesNotMatch(source, /<i class="sl">常<\/i>/);
  for (const name of ["sl"]) {
    const rule = source.match(new RegExp(`\\.${name} \\{[^}]*\\}`))?.[0];
    assert.ok(rule, `缺少 .${name} 规则`);
    assert.match(rule, /width: 18px/);
    assert.match(rule, /height: 18px/);
    assert.match(rule, /border-radius: 4px/);
    assert.match(rule, /background: var\(--hand-seal\)/);
  }
  // 本任务只换印面，不改变普通点击、拖动收尾和 Enter 的既有调用。
  assert.match(source, /onclick=\{click\}/);
  assert.match(source, /panel\.chooseByMouse\(index, event\)/);
  assert.match(source, /void panel\.choose\(index, "paste", event\)/);
});

test("v11 D PanelState 用户提示与粘贴结果分支", async (suite) => {
  const { PanelState, ipc, cleanup } = await compilePanel();
  suite.after(cleanup);

  for (const testCase of [
    {
      name: "权限更高的程序只复制",
      payload: { hint_dwell_ms: 3000 },
      detail: "那个程序权限更高，贴不进去。切过去按 Ctrl+V",
      message: "已复制。点一下要贴的地方，再按 Ctrl+V",
    },
    {
      name: "窗口变化只复制",
      payload: { reason: "external_switch", hint_dwell_ms: 3000 },
      detail: "窗口换了，怕贴错，只复制了。按 Ctrl+V 贴上",
      message: "已复制。点一下要贴的地方，再按 Ctrl+V",
    },
    {
      name: "位置可靠时按 Ctrl+V",
      payload: { reason: "external_switch", hint_dwell_ms: 3000, hint_message: "已复制，按 Ctrl+V 贴上" },
      detail: "已复制，按 Ctrl+V 贴上",
      message: "已复制，按 Ctrl+V 贴上",
    },
  ]) {
    await suite.test(testCase.name, async (context) => {
      const { panel } = await createPanel(context, PanelState, ipc);
      ipc.emit("paste-result", pasteResult(testCase.payload));
      assert.equal(panel.feedback.title, "复制好了，没贴上");
      assert.equal(panel.feedback.detail, testCase.detail);
      assert.equal(panel.message, testCase.message);
    });
  }

  await suite.test("原生未知结果不宣称只复制", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    ipc.emit("paste-result", pasteResult({ paste_result: "native_submission_unknown" }));
    assert.equal(panel.message, "不确定贴上没有，先看一眼，别贴两遍");
  });

  await suite.test("普通偏差结果逐句对应", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    ipc.emit("paste-result", pasteResult({ paste_result: "sent", reason: null, layer2: { timed_out: true } }));
    assert.equal(panel.message, "贴了，但那边可能没收到");
    ipc.emit("paste-result", pasteResult({ paste_result: "confirmed", reason: null, as_text: { error: "x" } }));
    assert.equal(panel.message, "没能转成纯文字，按原样贴了");
    ipc.emit("paste-result", pasteResult({ reason: "external_switch" }));
    assert.equal(panel.message, "已复制。点一下要贴的地方，再按 Ctrl+V");
  });

  for (const message of ["这张已经删了，没贴", "原文件不在了，没贴", "没读出这张，剪贴板没动", "没放进剪贴板，再试一次"]) {
    await suite.test(`失败标题：${message}`, async (context) => {
      const { panel } = await createPanel(context, PanelState, ipc);
      ipc.emit("error", { session: 37, message, close_only: false });
      assert.equal(panel.feedback.title, "没贴上");
      assert.equal(panel.feedback.detail, message);
    });
  }

  await suite.test("删除、撤销、常用与复制错误", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    panel.mode = "quick";
    ipc.store.favoriteMissing = true;
    await panel.toggleFavorite(panel.currentItem.id);
    assert.equal(panel.message, "这张已经不在了");
    ipc.store.favoriteMissing = false;
    ipc.rejectNextMutation();
    await panel.toggleFavorite(panel.currentItem.id);
    assert.equal(panel.message, "没设成收藏，再试一次");

    ipc.store.deletable = false;
    panel.pressDelete();
    await flush();
    assert.equal(panel.message, "这张已经不在了");
    ipc.store.deletable = true;
    ipc.rejectNextMutation();
    panel.pressDelete();
    await flush();
    assert.equal(panel.message, "没删掉，再试一次");

    ipc.store.undoable = null;
    await panel.undoDelete();
    assert.equal(panel.message, "没有能撤销的");
    ipc.rejectNextMutation();
    await panel.undoDelete();
    assert.equal(panel.message, "没撤销成，再试一次");

    const original = globalThis.window;
    let selected = "";
    globalThis.window = { ...(original ?? {}), getSelection: () => ({ toString: () => selected }) };
    context.after(() => { globalThis.window = original; });
    panel.previewOpen = true;
    await panel.copySelection();
    assert.equal(panel.message, "先选中要复制的字");
    selected = "字";
    ipc.rejectNextMutation();
    await panel.copySelection();
    assert.equal(panel.message, "没复制成，再试一次");
  });

  await suite.test("搜索、读取和通用命令错误", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc);
    ipc.rejectNextHistorySearch();
    await panel.search("新词");
    assert.equal(panel.searchFailed, true);
    assert.equal(panel.searchPending, false);
    await panel.search("重试");
    assert.equal(panel.searchFailed, false);
    ipc.rejectNextHistoryRead();
    await panel.refreshRecordingStatus();
    assert.equal(panel.message, "没读到，稍后再试");
    panel.message = "";
    ipc.rejectNextHistoryRead();
    ipc.emit("history-changed", { session: 37 });
    await flush();
    assert.equal(panel.message, "没打开你记下的东西。收起再呼出试试");
    panel.searchItems = items();
    panel.selected = 1;
    ipc.rejectNextPaste();
    await panel.choose(1, "paste", click());
    assert.equal(panel.message, "没做成，再试一次");
  });

  await suite.test("搜索切换和启动失败", async (context) => {
    const { panel } = await activatedPanel(context, PanelState, ipc);
    ipc.rejectNextSearch();
    keydown(panel, { key: "/", code: "Slash" });
    await flush();
    assert.equal(panel.message, "没能开始搜，收起再呼出一次");
  });

  await suite.test("前端启动失败", async (context) => {
    const { panel } = await createPanel(context, PanelState, ipc, { skipShown: true, rejectSubscription: true });
    assert.equal(panel.message, "拈来没启动好。退出后重新打开");
  });
});

// 无法在不启动真实应用的前提下实例化的 Svelte 与原生/Tauri 分支，逐句钉住实际渲染源。
// 这不是禁用词反向断言：每一项都是应当出现的完整新文案。
const v11CopySources = {
  "src/lib/cards.ts": ['item.source || "来源不明"'],
  "src/lib/panel/SearchBox.svelte": ['输入关键词或数字', '>拼完再搜</span>'],
  "src/lib/panel/HandPanel.svelte": [
    '正在搜索…', '正在加载更早的…', '<b>{panel.filtered.length}</b>{panel.hasMore ? "+" : ""} 条结果', '"打开设置"', '快捷操作',
    '往下翻会接着加载更早的', '新来 {panel.arrivals} 条，下次呼出时显示',
    '没有匹配的内容', '清空搜索', '取用对应条目', '"选 / 不选"', '"最近 / 收藏"', '"直接贴"', '设为收藏', '取消收藏',
  ],
  "src/lib/panel/Footer.svelte": [
    '>知道了</button>', '收藏的要按住 {panel.holdDelete.keys} 才删',
    '<span class="undo-text">{panel.undo.text ?? "已放进回收站"} ·</span>',
  ],
  "src/lib/panel/Panel.svelte": [
    '这次没贴。收起再呼出一次', '没能开始搜，收起再呼出一次', '打字没反应？点一下这里',
    '按键没反应？点一下这里', '>点这里继续</button>', '"稍等…"',
  ],
  "src/lib/panel/Preview.svelte": [
    '没找到“${panel.query}”', '还没复制过东西', '复制点什么，它就出现在这里。',
    '换个短点的词试试。按 Esc 回到全部。', '先显示 {count(full.shown)} 字，往下滚看剩下的 {count(full.total - full.shown)} 字',
    '这里只显示文字，不显示原来的格式', '（空白）', 'aria-label="连不上"', '>连不上</small>',
    '原文件不在了，贴不了', '个不在了，只贴剩下的', '网络位置连不上，暂时不知道还在不在',
    '只记文件在哪，不存文件本身', '有些格式没记下，这里只显示记下的部分',
  ],
  "src/lib/panel/HandCard.svelte": ['（空白）', '<span class="missing">不在了</span>'],
  "src/lib/panel/RecordBanner.svelte": [
    '"正在打开"', '已暂停，现在复制的不会记下', '正在打开，稍等', '存不进去了：',
    '现在复制的，关掉拈来就没了', '暂时没在记录，正在自己恢复', '>再看看</button>',
  ],
  "src/lib/state.svelte.ts": [
    '已复制。点一下要贴的地方，再按 Ctrl+V', '没读到，稍后再试', '这张已经不在了',
    '没设成收藏，再试一次', '没删掉，再试一次', '没有能撤销的', '没撤销成，再试一次',
    '先选中要复制的字', '没复制成，再试一次', 'title: "没贴上"', 'this.searchFailed = true',
    '没做成，再试一次', '松开就贴', '松开就收起', '松开就开始逐张放',
    '窗口变了，请重选一张', '出了点岔子，收起再呼出一次', '正在复制…',
    '没打开你记下的东西。收起再呼出试试', '拈来没启动好。退出后重新打开',
    '不确定贴上没有，先看一眼，别贴两遍', '那个程序权限更高，贴不进去。切过去按 Ctrl+V',
    '窗口换了，怕贴错，只复制了。按 Ctrl+V 贴上', 'title: "复制好了，没贴上"',
    '贴了，但那边可能没收到', '没能转成纯文字，按原样贴了',
  ],
  "src-tauri/src/panel.rs": [
    '没做成，再试一次', '已复制，按 Ctrl+V 贴上', '已复制。点一下要贴的地方，再按 Ctrl+V',
    '那个程序权限更高，逐张放用不了。请一张一张粘贴', '请在搜索面板重新选择一张',
    '选择期间窗口变了，请重选一张', '面板模式变了，请重选一张',
    '没法确认剪贴板的变化，逐张放没开始。再试一次', '这张已经删了，没贴',
    '原文件不在了，没贴', '没读出这张，剪贴板没动', '没放进剪贴板，再试一次',
  ],
  "src-tauri/src/platform/windows/paste.rs": ['json!("不确定贴上没有，先看一眼，别贴两遍")'],
  "src-tauri/src/app.rs": ['ok_or("这张已经不在了")'],
  "src-tauri/src/lib.rs": [
    '设置没保存上，再试一次', '存东西的文件没打开，暂时不能使用存档',
    '存档没生成，再试一次', '恢复没完成，再试一次', '文件对话框没完成，再试一次',
    '没做成，再试一次', '没复制成，再试一次',
  ],
  "src-tauri/src/settings.rs": ['呼出键必须是字符串', '没保存上，还是原来的设置'],
  "src-tauri/src/shortcut.rs": ['这个组合已经留给退出或调试，换一个', '未列出的系统组合也可能用不了'],
  "src-tauri/src/history/backup.rs": [
    '存东西的文件没打开，备份与导入暂时用不了', '没能统计备份内容，稍后再试',
    '没导出成，现有数据没动', '没合并成，现有数据没动',
  ],
  "src-tauri/src/history/storage.rs": ['存东西的文件没打开，存储管理暂时用不了'],
  "src-tauri/src/recovery.rs": ['已停止自动重启。详细信息在 {}'],
};

for (const [file, expected] of Object.entries(v11CopySources)) {
  test(`v11 D 源码对照 ${file}`, () => {
    const source = readFileSync(join(root, file), "utf8");
    assert.deepEqual(expected.filter((text) => !source.includes(text)), []);
  });
}

function handPanelBranch(className) {
  const source = readFileSync(join(root, "src/lib/panel/HandPanel.svelte"), "utf8");
  const match = source.match(new RegExp(`<div class="${className}"[\\s\\S]*?</div>`));
  assert.ok(match, `缺少 ${className} 生产分支`);
  return match[0];
}

test("v11 D HandPanel 空白行使用精确说明", () => {
  assert.ok(handPanelBranch("blank-row").includes('复制点什么，它就出现在这里。文字、图片、文件都可以。'));
});
