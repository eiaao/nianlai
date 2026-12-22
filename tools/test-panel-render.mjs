// 运行 node tools/readme-media.mjs regression。使用隔离的 Edge、真实组件和内存 IPC。
import assert from "node:assert/strict";

export async function runPanelRegression({ cdp, demo, key, show, panelBase, navigate, waitFor, settle, sleep, shot }) {
  const read = (expression) => cdp.evaluate(expression);
  const capture = async (name) => {
    await settle();
    if (process.env.PANEL_SHOT_DIR) await shot(name);
  };
  const fresh = async (scenario = "basic") => {
    await navigate(panelBase + "/tools/readme-media/demo.html?scenario=" + scenario, 960, 540);
    await waitFor(() => read("!!window.__demo && window.__demo.ready()"), "面板订阅");
    await sleep(150);
    await show();
  };
  const focus = async () => {
    await demo('emit("panel:mode",{session:window.__demo.session(),mode:"search"})');
    await waitFor(() => read('document.activeElement?.tagName === "INPUT"'), "搜索框聚焦");
    await sleep(90);
  };
  const press = async (key, code, windowsVirtualKeyCode, modifiers = 0, text = "") => {
    const args = { key, code, windowsVirtualKeyCode, modifiers };
    await cdp.send("Input.dispatchKeyEvent", { ...args, type: "keyDown", text });
    await cdp.send("Input.dispatchKeyEvent", { ...args, type: "keyUp" });
    await sleep(85);
  };
  const click = async (selector, button = "left") => {
    const point = await read(`(() => {
      const el = document.querySelector(${JSON.stringify(selector)});
      if (!el) throw Error("找不到 " + ${JSON.stringify(selector)});
      const r = el.getBoundingClientRect();
      return {x:r.x+r.width/2, y:r.y+r.height/2};
    })()`);
    for (const type of ["mousePressed", "mouseReleased"]) {
      await cdp.send("Input.dispatchMouseEvent", { ...point, type, button, clickCount: 1 });
    }
    await sleep(110);
  };
  const input = async (text) => { await cdp.send("Input.insertText", { text }); await sleep(100); };
  const rows = () => read(`[...document.querySelectorAll(".card")].filter(el => el.checkVisibility({opacityProperty:true,visibilityProperty:true}) && el.getBoundingClientRect().height>0).map(el => Number(el.dataset.cardId))`);
  const selected = () => read('Number(document.querySelector(".card.on")?.dataset.cardId)');
  const content = (selector) => read(`document.querySelector(${JSON.stringify(selector)})?.innerText ?? ""`);
  const calls = () => demo("calls()");
  const enter = () => press("Enter", "Enter", 13);
  const esc = () => press("Escape", "Escape", 27);
  const undo = () => press("z", "KeyZ", 90, 2);

  await fresh("manual");
  await focus();
  await input("会议");
  await capture("first-search");
  assert.deepEqual(await rows(), [1, 10, 12, 17]);
  assert.equal(await selected(), 1);
  assert.match(await content(".hint"), /复制后手动粘贴/);
  await press("ArrowDown", "ArrowDown", 40);
  assert.equal(await selected(), 10);
  await read('document.querySelector(".card.on").parentElement.style.opacity = "0"');
  await enter();
  await press("Delete", "Delete", 46, 2);
  assert.deepEqual(await calls(), [], "隐藏行不可提交或删除");
  await read('document.querySelector(".card.on").parentElement.style.opacity = "1"');
  await enter();
  assert.equal((await calls()).at(-1)?.id, 10);
  await demo('emit("panel:hidden", {session:window.__demo.session()})');
  await demo('emit("panel:shown", {session:window.__demo.session(), terminal_feedback:true, interaction:"close_only", history:{items:[],total:0}})');
  await demo('emit("panel:error", {session:window.__demo.session(), close_only:true, manualHint:true, message:"已复制。点回输入位置，按 Ctrl+V 粘贴"})');
  assert.match(await content(".terminal-feedback"), /Ctrl\+V/);
  await capture("copy-feedback");

  await fresh();
  await focus();
  assert.ok(await read('[...document.querySelectorAll(".card")].every(el => el.querySelector(".kc").getBoundingClientRect().right <= el.querySelector(".tm").getBoundingClientRect().left)'), "空搜索框的组合键提示不遮挡内容类型");
  await press("1", "Digit1", 49, 0, "1");
  await press("2", "Numpad2", 98, 0, "2");
  assert.equal(await read('document.querySelector("input").value'), "12");
  await esc();
  await press("3", "Digit3", 51, 0, "3");
  await press("Backspace", "Backspace", 8);
  await press("4", "Digit4", 52, 0, "4");
  assert.equal(await read('document.querySelector("input").value'), "4");
  assert.deepEqual(await calls(), []);
  await esc();
  await input("慢");
  await enter();
  await esc();
  await input("会议");
  await sleep(450);
  assert.deepEqual(await rows(), [1, 10, 12, 17]);
  assert.deepEqual(await calls(), []);
  await press("Delete", "Delete", 46, 2);
  assert.deepEqual(await rows(), [10, 12, 17]);
  await undo();
  assert.equal((await calls()).at(-1)?.command, "undo_delete");
  assert.equal(await read('document.querySelector("input").value'), "会议");
  assert.deepEqual(await rows(), [1, 10, 12, 17]);
  await press("d", "KeyD", 68, 2);
  assert.equal((await calls()).at(-1)?.command, "set_favorite");
  assert.equal((await calls()).at(-1)?.id, 10);
  await esc();
  await input("https://example.invalid/" + "a".repeat(140));
  assert.equal(await content(".position"), "0 条结果");
  assert.ok(await read('document.querySelector(".position").getBoundingClientRect().left > document.querySelector(".search-float").getBoundingClientRect().right'));
  await capture("long-search");
  await click(".blank-row button");
  assert.equal(await selected(), 1);
  await cdp.send("Input.imeSetComposition", { text: "hui", selectionStart: 3, selectionEnd: 3 });
  await sleep(90);
  assert.match(await content(".search-box"), /拼完再搜/);
  assert.equal(await content(".blank-row"), "");
  await cdp.send("Input.insertText", { text: "会议" });
  await sleep(180);
  assert.deepEqual(await rows(), [10, 1, 12, 17], "刚收藏的结果在前");

  await fresh();
  await focus();
  await input("会议");
  await press("Delete", "Delete", 46, 2);
  await input("纪");
  assert.equal(await read('document.querySelector(".undo kbd") ? 1 : null'), null);
  await undo();
  assert.equal((await calls()).filter((call) => call.command === "undo_delete").length, 0);
  await click(".undo button");
  assert.equal((await calls()).at(-1)?.command, "undo_delete");
  await esc();
  assert.equal(await read('document.querySelectorAll(".card mark").length'), 0);

  await fresh("code");
  await focus();
  await input("set");
  assert.deepEqual(await rows(), [2], "不抢占代码前缀");
  await press("Tab", "Tab", 9);
  assert.ok(await content(".preview-overlay"));
  await input("Timeout");
  assert.equal(await content(".preview-overlay"), "", "继续编辑时退出看全");
  await esc();
  await input("config");
  assert.deepEqual(await rows(), [2], "完整指令也让内容优先");
  await esc();
  await input("设置");
  assert.equal(await content(".position"), "快捷操作");
  assert.match(await content(".card.on"), /打开设置/);

  await fresh("empty-favorites");
  await key("Ctrl+D", 100);
  await key("ArrowRight", 100);
  assert.deepEqual(await rows(), [1]);
  await key("Ctrl+D", 100);
  assert.deepEqual((await rows()).slice(0, 2), [1, 2]);

  await fresh("old");
  await key("ArrowRight", 100);
  assert.deepEqual(await rows(), [21, 22, 23, 24]);
  await key("ArrowLeft", 100);
  await key("Ctrl+D", 100);
  await key("ArrowRight", 100);
  assert.deepEqual(await rows(), [21, 22, 23, 24, 1]);
  await capture("favorites");

  await fresh("tips");
  await capture("tips");
  assert.deepEqual((await rows()).slice(0, 3), [1, 2, 3]);
  assert.ok(await content(".tips"));
  await click(".tips > button:last-child");
  assert.equal(await content(".tips"), "");
  await key("Space", 90);
  await key("Space", 90);
  await key("Tab", 140);
  assert.match(await content(".preview-overlay footer"), /当前预览未加入/);
  assert.match(await content(".preview-overlay footer"), /粘贴已选 2 条/);
  await capture("stack-preview");
  await key("Enter", 100);
  assert.deepEqual((await calls()).at(-1)?.ids, [1, 2]);

  await fresh();
  await click("button.filters");
  await capture("filters");
  assert.equal(await read('getComputedStyle(document.querySelector(".backdrop")).backgroundColor'), "rgba(0, 0, 0, 0)");
  await click("section.filters div:first-child button:nth-of-type(4)");
  await click(".done");
  assert.deepEqual(await rows(), [4, 20]);
  await click(".card.on", "right");
  await capture("row-menu");
  await click(".actions button:nth-child(2)");
  const copy = (await calls()).at(-1);
  assert.equal(copy?.id, 4);
  assert.equal(copy?.mode, "copy");

  // 右键菜单：标出快捷键；菜单开着时按快捷键作用于这一条。
  await fresh();
  await click('[data-card-id="1"]', "right");
  assert.ok(await read('document.querySelector(".actions").getBoundingClientRect().bottom <= 473'), "菜单不超出面板");
  assert.match(await content(".actions"), /编辑\s*Ctrl\+E/);
  await capture("text-menu");
  await key("Ctrl+J", 120);
  assert.deepEqual([(await calls()).at(-1)?.id, (await calls()).at(-1)?.mode], [1, "flat"]);
  assert.equal(await content(".actions"), "");

  // 编辑：从快速模式点开，编辑框拿到焦点，处理按钮能用 Ctrl+Z 退回，保存后列表更新并能粘贴。
  await fresh();
  await key("Ctrl+E", 60);
  await waitFor(() => read('document.activeElement?.tagName === "TEXTAREA" && !document.activeElement.readOnly'), "编辑框聚焦");
  await press("a", "KeyA", 65, 2);
  await input("第一行\n第二行");
  await capture("editor");
  await click(".editor header button:nth-of-type(1)");
  assert.equal(await read('document.querySelector("textarea").value'), "第一行第二行");
  await undo();
  assert.equal(await read('document.querySelector("textarea").value'), "第一行\n第二行");
  await esc();
  assert.match(await content(".editor .note"), /还没保存/);
  await input("！");
  await press("s", "KeyS", 83, 2);
  assert.equal(await content(".editor"), "");
  assert.equal((await calls()).at(-1)?.command, "edit_item");
  assert.match((await calls()).at(-1)?.text, /！/);
  assert.equal(await read('document.activeElement?.tagName'), "INPUT", "关掉后焦点回到搜索框");
  assert.match(await content(".undo"), /已保存修改/);
  await capture("editor-saved");

  // 多选后一起删。
  await fresh();
  await key("Space", 90);
  await key("Space", 90);
  await capture("batch");
  const before = await rows();
  assert.match(await content(".stack p"), /Ctrl\+D[\s\S]*Delete/);
  await click(".stack p button:nth-child(2)");
  assert.equal((await calls()).at(-1)?.command, "delete_items");
  assert.equal((await rows()).some((id) => before.slice(0, 2).includes(id)), false);
  assert.match(await content(".undo"), /2 条已放进回收站/);
  assert.deepEqual(cdp.errors, []);
  console.log("通过面板渲染回归，搜索、拼音、数字、撤销、手动粘贴、收藏、引导、多选、筛选与右键操作均符合预期");
}
