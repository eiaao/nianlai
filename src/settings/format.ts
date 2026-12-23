// 设置页共用的显示格式。
import { t, time as format } from "../lib/i18n.svelte";

export function size(bytes: number) {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(bytes >= 100 * 1024 ** 2 ? 0 : 1)} MB`;
  if (bytes <= 0) return "0 KB";
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

export function time(ms: number) {
  return format(ms, { year: "numeric", month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
}

/** 今天的只写时分，其余写月-日 时:分。 */
export function shortTime(ms: number) {
  const d = new Date(ms);
  const today = new Date();
  return d.toDateString() === today.toDateString()
    ? t("time.today", { time: format(ms, { hour: "numeric", minute: "2-digit" }) })
    : format(ms, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
}

export function message(error: unknown) {
  return typeof error === "string" ? error : error instanceof Error ? error.message : t("err.generic");
}

export { count } from "../lib/format";

export function limitLabel(mb: number) {
  return mb >= 1024 ? `${mb / 1024} GB` : `${mb} MB`;
}
