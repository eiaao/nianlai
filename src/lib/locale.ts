// 加载语言：问后端当前是哪种，再取那份文案。每个窗口启动时先等它，设置里改了语言再来一次，不用重启。
import * as ipc from "./ipc";
import { setMessages, type Messages } from "./i18n.svelte";
import { isMac } from "./platform";

const files = import.meta.glob<Messages>("../../i18n/*.json", { import: "default" });
const read = (tag: string) => files[`../../i18n/${tag}.json`]?.();
let loaded = "";

async function load(tag: string) {
  if (tag === loaded) return;
  // 缺的翻译先用英语补；键齐不齐由 Rust 那边的测试把关。
  const [fallback, own] = await Promise.all([tag === "zh-CN" ? undefined : read("en-US"), read(tag)]);
  if (!own) return load("en-US");
  setMessages(tag, { ...fallback, ...own }, isMac ? "⌘V" : `${own["key.ctrl"]}+V`);
  loaded = tag;
}

const refresh = async () => load((await ipc.getLanguage().catch(() => null))?.current ?? "zh-CN");

/** 挂载界面之前调用。 */
export async function startLocale() {
  await refresh();
  void ipc.onSettingsChanged(() => void refresh()).catch(() => {});
}
