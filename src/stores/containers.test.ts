import { beforeEach, describe, expect, it, vi } from "vitest";

/**
 * 进容器的标签：同一台机器上的同一个容器只开一条，关掉标签后会话记录也要清掉。
 *
 * 纯内存逻辑，不需要 Tauri 后端 —— `openSession` 只动 store，`crypto.randomUUID`
 * 在 node 里本来就有。
 */

class MemStorage {
  private map = new Map<string, string>();
  getItem(k: string) {
    return this.map.has(k) ? this.map.get(k)! : null;
  }
  setItem(k: string, v: string) {
    this.map.set(k, String(v));
  }
  removeItem(k: string) {
    this.map.delete(k);
  }
  clear() {
    this.map.clear();
  }
}

beforeEach(() => {
  vi.stubGlobal("localStorage", new MemStorage());
});

async function load() {
  vi.resetModules();
  const { store } = await import("./state");
  const { openContainerTab } = await import("./containers");
  const { activeIsContainer, closeTab, findSessionMeta } = await import("./session");
  return { store, openContainerTab, activeIsContainer, closeTab, findSessionMeta };
}

describe("进容器的标签", () => {
  it("同一个宿主机的同一个容器再点一次，切回原来那条标签", async () => {
    const { store, openContainerTab } = await load();
    const first = openContainerTab("host-1", "生产-Web", "nginx");
    const again = openContainerTab("host-1", "生产-Web", "nginx");
    expect(first).not.toBeNull();
    expect(again?.id).toBe(first?.id);
    expect(store.containerSessions).toHaveLength(1);
    expect(store.tabs).toHaveLength(1);
  });

  it("不同宿主机上的同名容器是两条会话", async () => {
    const { store, openContainerTab } = await load();
    const a = openContainerTab("host-1", "A", "nginx");
    const b = openContainerTab("host-2", "B", "nginx");
    expect(a?.id).not.toBe(b?.id);
    expect(store.containerSessions).toHaveLength(2);
  });

  it("没有宿主机会话 id 就不开标签", async () => {
    const { store, openContainerTab } = await load();
    expect(openContainerTab("", "A", "nginx")).toBeNull();
    expect(store.containerSessions).toHaveLength(0);
  });

  it("标签认得出来、关掉后会话记录一并清掉", async () => {
    const { store, openContainerTab, activeIsContainer, closeTab, findSessionMeta } = await load();
    const meta = openContainerTab("host-1", "生产-Web", "nginx");
    expect(meta).not.toBeNull();
    expect(findSessionMeta(meta!.id)?.containerName).toBe("nginx");
    expect(activeIsContainer()).toBe(true);
    closeTab(meta!.id);
    expect(store.containerSessions).toHaveLength(0);
    expect(activeIsContainer()).toBe(false);
  });
});
