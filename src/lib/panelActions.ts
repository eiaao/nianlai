import type { HistoryItem, PanelActionId } from "./ipc";
import { t } from "./i18n.svelte";

/** 面板动作牌（搜索时置顶的“打开设置”等）。与新手牌一样只在前端合成，负数保留 ID 绝不送入内容 IPC。 */
export const PANEL_ACTION_RESERVED_IDS: Readonly<Record<PanelActionId, number>> = { open_settings: -100 };

export const panelActionCopy = (id: PanelActionId): { title: string; body: string } => ({
  open_settings: { title: t("action.settings"), body: t("action.settings_body") },
})[id];

// 只匹配完整指令，避免输入代码前缀时误触发。中英文说法哪种界面语言都认，再加上当前语言自己的。
const KEYWORDS: Readonly<Record<PanelActionId, readonly string[]>> = {
  open_settings: ["设置", "打开设置", "设定", "偏好设置", "选项", "settings", "setting", "preferences", "preference", "options", "config", "shezhi"], // i18n:allow 搜索时认的说法
};

export function matchesAction(id: PanelActionId, query: string): boolean {
  const value = query.trim().toLowerCase();
  return KEYWORDS[id].includes(value) || t("action.settings_words").toLowerCase().split(",").includes(value);
}

export function panelActionItem(id: PanelActionId): HistoryItem {
  const copy = panelActionCopy(id);
  return {
    id: PANEL_ACTION_RESERVED_IDS[id], action: id, kind: "文本",
    preview: copy.body, title: copy.title,
    file_names: [], source: "", source_name: null, source_icon: null,
    copied_ms: 0, copy_count: 0, partial: false, favorite: false, favorite_position: null,
  };
}

/** 搜索词命中的动作牌，按固定顺序置顶。 */
export function matchedActionItems(query: string): HistoryItem[] {
  return (Object.keys(PANEL_ACTION_RESERVED_IDS) as PanelActionId[])
    .filter((id) => matchesAction(id, query)).map(panelActionItem);
}
