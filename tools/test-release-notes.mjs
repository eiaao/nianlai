// 仓库根目录运行：node tools/test-release-notes.mjs
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import {
  DOWNLOAD_PREFIX, buildFeed, buildNotes, checkVersion, compareVersions, itemsFor, noteVersions, parseNotes, readSignature, verifySignature, clientPublicKeys,
} from "./release-notes.mjs";

function notesDir(files) {
  const dir = mkdtempSync(join(tmpdir(), "nianlai-notes-"));
  for (const [name, text] of Object.entries(files)) writeFileSync(join(dir, `${name}.md`), text);
  return dir;
}
const note = (common, windows = [], macos = []) =>
  [["通用", common], ["Windows", windows], ["macOS", macos]]
    .filter(([, items]) => items.length)
    .map(([title, items]) => `## ${title}\n${items.map((item) => `- ${item}`).join("\n")}\n`).join("\n");

test("三节结构按平台合并", () => {
  const sections = parseNotes(note(["通用一"], ["只在 Windows"], ["只在 Mac"]));
  assert.deepEqual(itemsFor(sections, "windows"), ["通用一", "只在 Windows"]);
  assert.deepEqual(itemsFor(sections, "macos"), ["通用一", "只在 Mac"]);
});

test("小节可省略，CRLF 和 BOM 可接受", () => {
  const sections = parseNotes("\uFEFF## macOS\r\n- 只有 Mac\r\n");
  assert.deepEqual(sections, { common: [], windows: [], macos: ["只有 Mac"], common_en: [], windows_en: [], macos_en: [] });
});

test("结构错误要报错", () => {
  assert.throws(() => parseNotes("## 其他\n- x"), /未知的小节/);
  assert.throws(() => parseNotes("- 没有小节"), /小节下面/);
  assert.throws(() => parseNotes("## 通用\n随便一段话"), /只能写/);
});

test("版本比较遵循语义化版本", () => {
  assert.ok(compareVersions("0.10.0", "0.9.9") > 0);
  assert.ok(compareVersions("1.0.0-rc.1", "1.0.0") < 0);
  assert.ok(compareVersions("1.0.0-rc.2", "1.0.0-rc.10") < 0);
  assert.equal(compareVersions("0.1.2", "0.1.2"), 0);
  assert.throws(() => compareVersions("abc", "0.1.0"));
});

test("缺少当前版本的说明文件就失败", () => {
  const dir = notesDir({ "0.1.1": note(["旧"]) });
  assert.throws(() => checkVersion(dir, "0.1.2"), /缺少更新说明/);
  assert.throws(() => checkVersion(dir, "bad"), /无效的版本号/);
  rmSync(dir, { recursive: true });
});

test("0.1.5 起有中文的节必须有英文，版本文件里带上英文条目", () => {
  const english = "## Common (en)\n- New\n";
  const dir = notesDir({ "0.1.4": note(["旧"]), "0.1.5": note(["新"]) + english, "0.1.6": note(["新"], ["只在 Windows"]) + english });
  assert.deepEqual(buildNotes(dir, "0.1.5", "windows"), [{ version: "0.1.5", items: ["新"], items_en: ["New"] }, { version: "0.1.4", items: ["旧"] }]);
  assert.throws(() => checkVersion(dir, "0.1.6"), /缺少英文小节“## Windows \(en\)”/);
  rmSync(dir, { recursive: true });
});

test("空说明文件失败", () => {
  const dir = notesDir({ "0.1.2": "## 通用\n" });
  assert.throws(() => checkVersion(dir, "0.1.2"), /没有任何更新条目/);
  rmSync(dir, { recursive: true });
});

test("只取最近 5 个版本（含本版），更新的版本不进入", () => {
  const files = {};
  for (let n = 0; n <= 8; n++) files[`0.1.${n}`] = `${note([`说明 ${n}`])}## Common (en)\n- Note ${n}\n`;
  files["0.2.0"] = note(["未来"]);
  const dir = notesDir(files);
  const notes = buildNotes(dir, "0.1.7", "windows");
  assert.deepEqual(notes.map((entry) => entry.version), ["0.1.7", "0.1.6", "0.1.5", "0.1.4", "0.1.3"]);
  rmSync(dir, { recursive: true });
});

test("没有该平台条目的旧版本被跳过", () => {
  const dir = notesDir({ "0.1.1": note([], [], ["只有 Mac"]), "0.1.2": note(["通用"]) });
  assert.deepEqual(buildNotes(dir, "0.1.2", "windows").map((entry) => entry.version), ["0.1.2"]);
  assert.deepEqual(buildNotes(dir, "0.1.2", "macos").map((entry) => entry.version), ["0.1.2", "0.1.1"]);
  rmSync(dir, { recursive: true });
});

test("版本文件字段符合客户端约定", () => {
  const dir = notesDir({ "0.1.2": note(["新"]) });
  const packageFile = join(dir, "nianlai-0.1.2-windows-x64-portable.zip");
  writeFileSync(packageFile, "abc");
  const feed = buildFeed({ dir, platform: "windows", version: "0.1.2", packageFile, date: "2026-11-25", signature: "sig" });
  assert.deepEqual(Object.keys(feed), ["version", "date", "url", "sha256", "signature", "notes"]);
  assert.equal(feed.signature, "sig");
  assert.throws(() => buildFeed({ dir, platform: "windows", version: "0.1.2", packageFile, date: "x" }), /签名/);
  assert.equal(feed.url, `${DOWNLOAD_PREFIX}v0.1.2/nianlai-0.1.2-windows-x64-portable.zip`);
  assert.equal(feed.sha256, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
  assert.deepEqual(feed.notes, [{ version: "0.1.2", items: ["新"] }]);
  assert.throws(() => buildFeed({ dir, platform: "linux", version: "0.1.2", packageFile, date: "x", signature: "sig" }), /平台/);
  rmSync(dir, { recursive: true });
});

test("签名文件必须是这个安装包和版本的 minisign 签名", () => {
  const dir = notesDir({});
  const packageFile = join(dir, "nianlai-9.9.9-windows-x64-portable.zip");
  const sigFile = `${packageFile}.sig`;
  // tauri signer sign --app-version 9.9.9 的实际输出（一次性测试密钥）。
  const text = [
    "untrusted comment: signature from tauri secret key",
    "RUTNb8g7fabSbeXzg3wo4N0q//B1VHki9zebx2aVpCuatDShCkwdNvz3Gnepxy+y5FpAE2zz1gZWUr5PKKBzjzS6qy2S3AiwvAE=",
    "trusted comment: timestamp:1797699384\tfile:nianlai-9.9.9-windows-x64-portable.zip\tversion:9.9.9",
    "2BHoXr9eNFlzYjyRzCSW60BIGnGBy9wGwjeffdg6SFCgQqBH4rdjWFgQBAKC2mH4O7tw/M3lVYqk85A1nYfWAg==",
    "",
  ].join("\n");
  writeFileSync(sigFile, Buffer.from(text).toString("base64"));
  assert.equal(readSignature(sigFile, packageFile, "9.9.9"), text);
  assert.throws(() => readSignature(sigFile, packageFile, "9.9.8"), /--app-version/);
  assert.throws(() => readSignature(sigFile, join(dir, "nianlai-9.9.9-macos-universal.dmg"), "9.9.9"), /受信注释/);
  // 完整验签：数据、公钥、受信注释任何一项不对都验不过。
  const testKey = "RWTNb8g7fabSbSIiQvE3AyKGxjghk0DRHFgmy+9W09Mhco29+HE5Xe3c";
  const data = Buffer.from("hello nianlai\n");
  assert.equal(verifySignature(text, data, [testKey]), true);
  assert.equal(verifySignature(text, Buffer.from("hello nianlai!\n"), [testKey]), false);
  assert.equal(verifySignature(text, data, clientPublicKeys()), false, "正式公钥验不过测试密钥的签名");
  assert.equal(verifySignature(text.replace("version:9.9.9", "version:10.0.0"), data, [testKey]), false);
  assert.equal(clientPublicKeys()[0], "RWT8yMSoHb/lPTGGOojAfkMySllTMN64su2L80mPysF7YscRCSqJiGzg");
  writeFileSync(sigFile, Buffer.from("hello").toString("base64"));
  assert.throws(() => readSignature(sigFile, packageFile, "9.9.9"), /不是 minisign/);
  rmSync(dir, { recursive: true });
});

test("仓库里的 release-notes 全部有效", () => {
  const dir = new URL("../release-notes", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1");
  const versions = noteVersions(dir);
  assert.ok(versions.length >= 3);
  assert.equal(readdirSync(dir).filter((name) => name.endsWith(".md")).length, versions.length, "文件名必须是版本号");
  for (const version of versions) {
    checkVersion(dir, version);
    assert.ok(readFileSync(join(dir, `${version}.md`), "utf8").trim());
  }
});
