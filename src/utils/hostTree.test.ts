import { describe, expect, it } from "vitest";

import { groupTree } from "./groups";
import { hostRows, matchSession, recentRows } from "./hostTree";

function host(name: string, group: string, extra: Partial<{ host: string; user: string }> = {}) {
  return {
    id: name,
    name,
    host: extra.host ?? "10.0.0.1",
    port: 22,
    user: extra.user ?? "root",
    auth: "password" as const,
    group,
  };
}

const sessions = [
  host("web-01", "生产/华东"),
  host("web-02", "生产/华东"),
  host("db-01", "生产"),
  host("jump", ""),
];

describe("hostRows", () => {
  it("分组行先出，随后是子目录与本层主机", () => {
    const rows = hostRows(sessions, groupTree(sessions), new Set(), "");
    expect(rows.map((r) => `${r.type}:${r.label}`)).toEqual([
      "group:生产",
      "group:华东",
      "host:web-01",
      "host:web-02",
      "host:db-01",
      "group:未分组",
      "host:jump",
    ]);
    // 深度：生产 0、华东 1、华东下的主机 2
    expect(rows[1].depth).toBe(1);
    expect(rows[2].depth).toBe(2);
  });

  it("分组行带总数，折叠后整个子树只剩分组这一行", () => {
    const rows = hostRows(sessions, groupTree(sessions), new Set(["生产"]), "");
    expect(rows.map((r) => r.label)).toEqual(["生产", "未分组", "jump"]);
    expect(rows[0].count).toBe(3);
    expect(rows[0].kids).toBe(true);
    expect(rows[0].closed).toBe(true);
  });

  it("未分组节点标出来，前端好弱化它", () => {
    const rows = hostRows([host("jump", "")], groupTree([host("jump", "")]), new Set(), "");
    expect(rows[0].ungrouped).toBe(true);
    expect(rows[0].key).toBe("");
  });

  it("搜索时拍平、不带分组行，且分组名也参与匹配", () => {
    const flat = hostRows(sessions, groupTree(sessions), new Set(["生产"]), "web");
    expect(flat.map((r) => r.label)).toEqual(["web-01", "web-02"]);
    expect(flat.every((r) => r.depth === 0)).toBe(true);

    const byGroup = hostRows(sessions, groupTree(sessions), new Set(), "华东");
    expect(byGroup.map((r) => r.label)).toEqual(["web-01", "web-02"]);
  });

  it("空查询与纯空格查询都等于不过滤", () => {
    const tree = groupTree(sessions);
    expect(hostRows(sessions, tree, new Set(), "   ").length).toBe(
      hostRows(sessions, tree, new Set(), "").length
    );
  });
});

describe("matchSession", () => {
  const s = host("web-01", "生产", { host: "10.1.2.3", user: "deploy" });

  it("名字、地址、user@host、分组都能命中", () => {
    expect(matchSession(s, "WEB")).toBe(true);
    expect(matchSession(s, "10.1.2")).toBe(true);
    expect(matchSession(s, "deploy@10.1.2.3")).toBe(true);
    expect(matchSession(s, "生产")).toBe(true);
    expect(matchSession(s, "nope")).toBe(false);
  });
});

describe("recentRows", () => {
  it("按传入顺序取，删掉的会话自然跳过，超过上限就截断", () => {
    const list = recentRows(sessions, ["db-01", "deleted", "web-02"], 5);
    expect(list.map((s) => s.name)).toEqual(["db-01", "web-02"]);
    expect(recentRows(sessions, ["db-01", "web-02", "jump"], 2).length).toBe(2);
    expect(recentRows(sessions, [], 5)).toEqual([]);
  });
});
