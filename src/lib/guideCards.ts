import type { GuideCardId, GuideSettings, HistoryItem } from "./ipc";
import { t } from "./i18n.svelte";
import { isMac } from "./platform";

export const GUIDE_CARD_IDS: readonly GuideCardId[] = ["t1", "t2", "t3", "t4"];
export const GUIDE_CARD_RESERVED_IDS: Readonly<Record<GuideCardId, number>> = { t1: -1, t2: -2, t3: -3, t4: -4 };
export const guideCardCopy = (id: GuideCardId): { title: string; body: string } => ({
  t1: { title: t("tips.digits"), body: t("tips.digits_body") },
  t2: { title: t("tips.records"), body: isMac ? t("tips.records_body_mac") : t("tips.records_body") },
  t3: { title: t("tips.hotkey"), body: "" },
  t4: { title: t("tips.autostart"), body: "" },
})[id];

export function defaultGuideSettings(): GuideSettings {
  return { version: 1, phase: "await_copy", baseline_ms: null, baseline_total: 0, sample_id: null, cards_dealt: false, dismissed: [] };
}

export function normalizePanelGuide(value?: GuideSettings): GuideSettings {
  const fallback = defaultGuideSettings();
  if (!value) return fallback;
  const phase = value.phase === "await_copy" || value.phase === "await_show" || value.phase === "await_paste"
    || value.phase === "completed" || value.phase === "skipped" ? value.phase : fallback.phase;
  const terminal = phase === "completed" || phase === "skipped";
  return {
    ...fallback, ...value, version: 1, phase,
    cards_dealt: terminal && value.cards_dealt === true,
    dismissed: GUIDE_CARD_IDS.filter((id) => value.dismissed?.includes(id)),
  };
}

export function guideCardItem(id: GuideCardId): HistoryItem {
  const copy = guideCardCopy(id);
  return {
    id: GUIDE_CARD_RESERVED_IDS[id], guide_id: id, kind: "文本",
    preview: copy.body || copy.title, title: copy.title,
    file_names: [], source: "", source_name: null, source_icon: null,
    copied_ms: 0, copy_count: 0, partial: false, favorite: false, favorite_position: null,
  };
}

export function dealtGuideItems(guide: GuideSettings): HistoryItem[] {
  if (!guide.cards_dealt || (guide.phase !== "completed" && guide.phase !== "skipped")) return [];
  return GUIDE_CARD_IDS.filter((id) => !guide.dismissed.includes(id)).map(guideCardItem);
}
