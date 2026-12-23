// 缩略图滚到看得见的地方才取，同时最多取 3 张：回收站和挑图页可能有几百张，不能一打开就全部解码。
import * as ipc from "../lib/ipc";

const queue: { id: number; done: (url: string | null) => void }[] = [];
let running = 0;

function pump() {
  while (running < 3 && queue.length) {
    const { id, done } = queue.shift()!;
    running += 1;
    ipc.getThumbnail(id).then(done).catch(() => done(null)).finally(() => { running -= 1; pump(); });
  }
}

/** 用法：use:lazyThumb={{ id, done }}。元素移除后，还没取的不再取，已经在取的结果丢掉。 */
export function lazyThumb(node: HTMLElement, { id, done }: { id: number; done: (url: string | null) => void }) {
  let alive = true;
  const request = { id, done: (url: string | null) => { if (alive) done(url); } };
  const observer = new IntersectionObserver((entries) => {
    if (!entries.some((entry) => entry.isIntersecting)) return;
    observer.disconnect();
    queue.push(request);
    pump();
  }, { rootMargin: "120px" });
  observer.observe(node);
  return {
    destroy() {
      alive = false;
      observer.disconnect();
      const waiting = queue.indexOf(request);
      if (waiting >= 0) queue.splice(waiting, 1);
    },
  };
}
