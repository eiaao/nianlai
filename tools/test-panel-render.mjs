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
  const press = async (key, code, windowsVirtualKeyCode, modifiers = 0, text = "", editCommand) => {
    const args = { key, code, windowsVirtualKeyCode, modifiers };
    // Mac 上 CDP 合成按键不会经过 AppKit 的文本按键绑定，需要附带对应的原生编辑命令。
    const commands = process.platform === "darwin" && editCommand ? [editCommand] : undefined;
    await cdp.send("Input.dispatchKeyEvent", { ...args, type: "keyDown", text, commands });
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
  const mac = await read('navigator.userAgent.includes("Mac")');
  const primary = mac ? 4 : 2;
  const undo = () => press("z", "KeyZ", 90, primary);

  // 清词只移除输入内容，筛选和输入焦点保留；Esc 仍负责清掉整个搜索。
  await fresh();
  await focus();
  for (const term of ["微信", "文本"]) {
    await input(term);
    await press("Tab", "Tab", 9);
  }
  const chips = () => read('[...document.querySelectorAll(".chip")].map(el => el.textContent.replace("×", ""))');
  assert.deepEqual(await chips(), ["文本", "微信"]);
  const filtered = await rows();
  assert.ok(filtered.includes(14) && !filtered.includes(17));
  await input("会议");
  assert.deepEqual(await rows(), [1, 10, 12]);
  const clear = '.search-box button[aria-label="清空关键词"]';
  assert.ok(await read('!!document.querySelector(' + JSON.stringify(clear) + ')'), "有词时显示清词按钮");
  await capture("clear-keywords");
  await click(clear);
  assert.deepEqual(await chips(), ["文本", "微信"]);
  assert.deepEqual(await rows(), filtered);
  assert.ok(await read('document.activeElement === document.querySelector(".search-box input") && !document.activeElement.value'));
  await input("慢");
  await click(clear);
  await sleep(450);
  assert.deepEqual(await rows(), filtered, "旧请求不得覆盖清词后的结果");
  await cdp.send("Input.imeSetComposition", { text: "hui", selectionStart: 3, selectionEnd: 3 });
  await sleep(90);
  assert.equal(await read('!!document.querySelector(' + JSON.stringify(clear) + ')'), false);
  await input("会议");
  await click(clear);
  await press("Backspace", "Backspace", 8);
  assert.deepEqual(await chips(), ["文本"], "空查询的退格仍然只去掉最后一个筛选");
  await esc();
  assert.deepEqual(await chips(), []);
  await input("会议");
  await click(clear);
  assert.equal(await selected(), 1);
  assert.ok((await rows()).length > 5 && await read('document.activeElement?.tagName === "INPUT"'));
  assert.deepEqual(await calls(), []);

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
  await press("Delete", "Delete", 46, primary);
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
  await press("Delete", "Delete", 46, primary);
  assert.deepEqual(await rows(), [10, 12, 17]);
  await undo();
  assert.equal((await calls()).at(-1)?.command, "undo_delete");
  assert.equal(await read('document.querySelector("input").value'), "会议");
  assert.deepEqual(await rows(), [1, 10, 12, 17]);
  await press("d", "KeyD", 68, primary);
  assert.equal((await calls()).at(-1)?.command, "set_favorite");
  assert.equal((await calls()).at(-1)?.id, 10);
  await esc();
  await input("https://example.invalid/" + "a".repeat(140));
  assert.equal(await content(".position"), "0 条结果");
  assert.ok(await read('document.querySelector(".position").getBoundingClientRect().left > document.querySelector(".search-float").getBoundingClientRect().right'));
  assert.equal(await content(".view"), "", "没有结果时预览空着");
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
  await press("Delete", "Delete", 46, primary);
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
  assert.ok(await read('!!document.querySelector(".view.wide")'));
  await input("Timeout");
  assert.equal(await read('!!document.querySelector(".view.wide")'), false, "继续编辑时收回预览");
  await esc();
  await input("config");
  assert.deepEqual(await rows(), [2], "完整指令也让内容优先");
  await esc();
  await input("设置");
  assert.equal(await content(".position"), "快捷操作");
  assert.match(await content(".card.on"), /打开设置/);

  // 命中在后半句也看得见；长网址保留域名，命中前省略的部分有省略号。
  await fresh("long-hits");
  await focus();
  await input("needle");
  assert.deepEqual(await rows(), [1, 2, 3]);
  await press("End", "End", 35, primary);
  for (const id of [2, 3]) assert.ok(await read(`(() => { const row = document.querySelector('[data-card-id="${id}"] .r1'), hit = row.querySelector("mark"); return hit.getBoundingClientRect().right <= row.getBoundingClientRect().right; })()`), `第 ${id} 条看得见命中`);
  assert.match(await content('[data-card-id="3"] .r1'), /^github\.com\/….*needle/);
  await capture("long-hits");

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
  assert.match(await content(".view.wide header"), /这条没选/);
  assert.match(await content(".hint"), /已选\s*2\s*条[\s\S]*一起粘贴/);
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
  assert.ok(await read('document.querySelector(".actions").getBoundingClientRect().bottom <= 489'), "菜单不超出面板");
  assert.match(await content(".actions"), mac ? /编辑\s*⌘E/ : /编辑\s*Ctrl\+E/);
  await capture("text-menu");
  await key("Ctrl+J", 120);
  assert.deepEqual([(await calls()).at(-1)?.id, (await calls()).at(-1)?.mode], [1, "flat"]);
  assert.equal(await content(".actions"), "");

  // 编辑：从快速模式点开，编辑框拿到焦点，处理按钮能用 Ctrl+Z 退回，保存后列表更新并能粘贴。
  await fresh();
  await key("Ctrl+E", 60);
  await waitFor(() => read('document.activeElement?.tagName === "TEXTAREA" && !document.activeElement.readOnly'), "编辑框聚焦");
  await press("a", "KeyA", 65, primary, "", "selectAll");
  await input("第一行\n第二行");
  await capture("editor");
  await click(".editor header button:nth-of-type(1)");
  assert.equal(await read('document.querySelector("textarea").value'), "第一行第二行");
  await press("z", "KeyZ", 90, primary, "", "undo");
  assert.equal(await read('document.querySelector("textarea").value'), "第一行\n第二行");
  await esc();
  assert.match(await content(".editor .note"), /还没保存/);
  await input("！");
  await press("s", "KeyS", 83, primary);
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
  assert.match(await content(".acts"), mac ? /⌘D[\s\S]*删除已选/ : /Ctrl\+D[\s\S]*Delete/);
  assert.deepEqual(await read('[...document.querySelectorAll(".kc.pick")].map(el => el.textContent)'), ["1", "2"], "行里标着第几个选的");
  assert.equal(await read('getComputedStyle(document.querySelector(\'[data-card-id="1"] .r1\')).opacity'), "1", "已选的文字不变淡");
  await click(".acts button:nth-child(3)");
  assert.equal((await calls()).at(-1)?.command, "delete_items");
  assert.equal((await rows()).some((id) => before.slice(0, 2).includes(id)), false);
  assert.match(await content(".undo"), /2 条已放进回收站/);

  // 分栏：换选中时没有一行移动，右边总是显示选中的那条。
  await fresh();
  const tops = () => read('[...document.querySelectorAll(".card")].map(el => Math.round(el.getBoundingClientRect().y))');
  const still = await tops();
  assert.match(await content(".view-body"), /投影转接头/);
  for (const [id, expected] of [[2, /render\(item\)/], [3, /releases/]]) {
    await key("ArrowDown", 220);
    assert.equal(await selected(), id);
    assert.match(await content(".view-body"), expected);
    assert.deepEqual(await tops(), still);
  }
  await key("ArrowDown", 300);
  assert.ok(await read('document.querySelector(".view .image-stage img")?.getBoundingClientRect().width > 380'), "图片占满预览");
  const shownImage = () => read('document.querySelector(".view .image-stage img").src.split("#")[1]');
  assert.equal(await shownImage(), "820", "停下来后换成清楚的图");
  await key("Tab", 200);
  assert.equal(await shownImage(), "original", "放大后用原图");
  await key("Tab", 200);

  // 鼠标：呼出时停在原地的指针不抢选中，明确移动之后指到哪条选中哪条；滚轮翻列表。
  await fresh();
  const move = async (x, y) => { await cdp.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y }); await sleep(60); };
  const at = await read('(() => { const r = document.querySelector(\'[data-card-id="3"]\').getBoundingClientRect(); return { x: r.x + 200, y: r.y + 20 }; })()');
  await move(at.x, at.y);
  assert.equal(await selected(), 1);
  await move(at.x + 3, at.y);
  assert.equal(await selected(), 1, "轻微抖动不换");
  await move(at.x + 30, at.y);
  assert.equal(await selected(), 3);
  await key("ArrowDown", 120);
  await move(at.x + 34, at.y);
  assert.equal(await selected(), 4, "键盘选过之后，碰一下鼠标不抢");
  await cdp.send("Input.dispatchMouseEvent", { type: "mouseWheel", x: at.x, y: at.y, deltaX: 0, deltaY: 120 });
  await sleep(260);
  assert.ok((await selected()) > 4, "翻过去之后选中指针底下那条");
  assert.ok(await read(`(() => { const r = document.querySelector(".card.on").getBoundingClientRect(); return r.y - 24 <= ${at.y} && r.bottom + 24 >= ${at.y}; })()`), "选中的就在指针旁边");
  assert.deepEqual(await calls(), [], "移动和滚动都不取用");

  // 打字筛选：最后一个词换成标签，搜索框空着时 Backspace 去掉。
  await fresh();
  await focus();
  await input("截图");
  assert.match(await content(".search-box"), mac ? /⇥ 只看“图片”/ : /Tab 只看“图片”/);
  await press("Tab", "Tab", 9);
  await sleep(120);
  assert.deepEqual(await rows(), [4, 20]);
  assert.equal(await read('document.querySelector("input").value'), "");
  assert.match(await content(".chip"), /图片/);
  await capture("filter-chip");
  await press("Backspace", "Backspace", 8);
  await sleep(120);
  assert.equal(await content(".chip"), "");
  assert.ok((await rows()).length > 5);

  // 搜到的词在长文后半段：预览滚到第一处命中。
  await fresh("long-hits");
  await focus();
  await input("farword");
  await sleep(250);
  assert.ok(await read('(() => { const box = document.querySelector(".view-body"), hit = box.querySelector("mark"); const b = box.getBoundingClientRect(), h = hit.getBoundingClientRect(); return box.scrollTop > 0 && h.top >= b.top && h.bottom <= b.bottom; })()'), "预览里看得见命中");
  await capture("long-hit-preview");
  assert.deepEqual(cdp.errors, []);
  console.log("通过面板渲染回归，搜索、拼音、数字、撤销、手动粘贴、收藏、引导、多选、分栏预览、鼠标、筛选与右键操作均符合预期");
}
