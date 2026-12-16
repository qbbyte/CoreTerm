import { beforeEach, describe, expect, it } from "vitest";

import {
  broadcastCandidates,
  broadcastSiblingKey,
  broadcastTargets,
  selectBroadcastSibling,
  toggleBroadcast,
  toggleBroadcastTarget,
} from "./broadcast";
import { store } from "./state";

function conn(sessionId: string) {
  return { sessionId, banner: "", latency: null };
}

describe("命令广播目标", () => {
  beforeEach(() => {
    store.conns = {
      a: conn("s-a"),
      b: conn("s-b"),
      c: conn("s-c"),
      "a#split": conn("s-split"),
    };
    store.tabs = [
      { id: "a", name: "web-01", status: "online" },
      { id: "b", name: "db-01", status: "online" },
      { id: "c", name: "test-01", status: "online" },
    ];
    store.sessions = [];
    store.ui.broadcast = false;
    store.ui.broadcastSelected = [];
  });

  it("候选排除当前连接，并可带分屏", () => {
    const list = broadcastCandidates("s-a");
    expect(list.map((c) => c.key)).toEqual(["b", "c", "a#split"]);
    expect(list.find((c) => c.key === "a#split")?.name).toBe("web-01 · 分屏");
  });

  it("只有勾选过的在线目标会收到输入", () => {
    store.ui.broadcastSelected = ["b", "a", "b#split"];
    // a 是当前连接被排除；b 需要保持在线
    store.conns.b.sessionId = "s-b2";
    expect(broadcastTargets("s-a")).toEqual(["s-b2"]);
  });

  it("开启广播时若上次目标都不在线，默认全选当前候选", () => {
    store.ui.broadcastSelected = ["c-gone"];
    toggleBroadcast("s-a");
    expect(store.ui.broadcast).toBe(true);
    expect(store.ui.broadcastSelected).toEqual(["b", "c", "a#split"]);
    // 再点一次关闭
    toggleBroadcast("s-a");
    expect(store.ui.broadcast).toBe(false);
  });

  it("可逐项取消目标，也可只把分屏另一块设为目标", () => {
    store.ui.broadcastSelected = ["b", "c"];
    toggleBroadcastTarget("c");
    expect(store.ui.broadcastSelected).toEqual(["b"]);
    expect(broadcastSiblingKey("s-a")).toBe("a#split");
    selectBroadcastSibling("s-a");
    expect(store.ui.broadcastSelected).toEqual(["a#split"]);
  });
});
