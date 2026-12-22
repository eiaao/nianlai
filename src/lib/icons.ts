import { convertFileSrc } from "@tauri-apps/api/core";
import type { HistoryItem } from "./ipc";

/** 来源程序的图标地址；没取到图标时为 null。后端只放开了数据目录下的 icons。 */
export const sourceIcon = (item: HistoryItem) => item.source_icon ? convertFileSrc(item.source_icon) : null;
