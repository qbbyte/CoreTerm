import { describe, expect, it } from "vitest";

import {
  buildLocalCrumbs,
  canMoveEntry,
  countMatched,
  defaultConflictChoices,
  defaultSortDir,
  filterAndSortEntries,
  moveTargetPath,
  newerConflictChoices,
} from "./sftp";

const entries = [
  { name: "readme.md", dir: false, size: 200, mtime: 300 },
  { name: "src", dir: true, size: 0, mtime: 100 },
  { name: "a10.log", dir: false, size: 50, mtime: 500 },
  { name: "a2.log", dir: false, size: 500, mtime: 200 },
  { name: "docs", dir: true, size: 0, mtime: 400 },
];

describe("filterAndSortEntries", () => {
  it("默认按名称升序，目录永远排在文件前面，数字按自然顺序", () => {
    const names = filterAndSortEntries(entries).map((e) => e.name);
    expect(names).toEqual(["docs", "src", "a2.log", "a10.log", "readme.md"]);
  });

  it("按大小降序排文件，目录仍在最前", () => {
    const names = filterAndSortEntries(entries, { sortKey: "size", sortDir: "desc" }).map(
      (e) => e.name
    );
    expect(names).toEqual(["docs", "src", "a2.log", "readme.md", "a10.log"]);
  });

  it("按修改时间升序排", () => {
    const names = filterAndSortEntries(entries, { sortKey: "mtime", sortDir: "asc" }).map(
      (e) => e.name
    );
    expect(names).toEqual(["src", "docs", "a2.log", "readme.md", "a10.log"]);
  });

  it("筛选不区分大小写，只匹配名称", () => {
    const names = filterAndSortEntries(entries, { query: " LOG " }).map((e) => e.name);
    expect(names).toEqual(["a2.log", "a10.log"]);
    expect(filterAndSortEntries(entries, { query: "readme" }).map((e) => e.name)).toEqual([
      "readme.md",
    ]);
  });

  it("空列表与无命中都返回空数组", () => {
    expect(filterAndSortEntries([], { query: "x" })).toEqual([]);
    expect(filterAndSortEntries(entries, { query: "nope" })).toEqual([]);
  });

  it("不修改传入数组", () => {
    const input = [...entries];
    filterAndSortEntries(input, { sortKey: "size", sortDir: "desc" });
    expect(input).toEqual(entries);
  });
});

describe("countMatched / defaultSortDir", () => {
  it("没有筛选词时返回总数，有筛选词时返回命中数", () => {
    expect(countMatched(entries, "")).toBe(entries.length);
    expect(countMatched(entries, "   ")).toBe(entries.length);
    expect(countMatched(entries, ".log")).toBe(2);
  });

  it("名称默认升序，大小与时间默认降序", () => {
    expect(defaultSortDir("name")).toBe("asc");
    expect(defaultSortDir("size")).toBe("desc");
    expect(defaultSortDir("mtime")).toBe("desc");
  });
});

describe("buildLocalCrumbs", () => {
  it("Windows 盘符路径拆成可跳转层级", () => {
    expect(buildLocalCrumbs("C:\\Users\\QB\\docs")).toEqual([
      { label: "C:", path: "C:\\" },
      { label: "Users", path: "C:\\Users" },
      { label: "QB", path: "C:\\Users\\QB" },
      { label: "docs", path: "C:\\Users\\QB\\docs" },
    ]);
    expect(buildLocalCrumbs("D:\\")).toEqual([{ label: "D:", path: "D:\\" }]);
  });

  it("POSIX 路径以 / 开头", () => {
    expect(buildLocalCrumbs("/home/qb")).toEqual([
      { label: "/", path: "/" },
      { label: "home", path: "/home" },
      { label: "qb", path: "/home/qb" },
    ]);
  });

  it("UNC 路径以 server\\share 为根", () => {
    expect(buildLocalCrumbs("\\\\nas\\share\\data")).toEqual([
      { label: "\\\\nas\\share", path: "\\\\nas\\share" },
      { label: "data", path: "\\\\nas\\share\\data" },
    ]);
  });

  it("空路径返回空数组", () => {
    expect(buildLocalCrumbs("")).toEqual([]);
  });
});

describe("canMoveEntry / moveTargetPath", () => {
  const file = { name: "app.log", path: "/var/log/app.log", dir: false };
  const dir = { name: "old", path: "/var/log/old", dir: true };

  it("同目录内不算移动", () => {
    expect(canMoveEntry(file, "/var/log")).toBe(false);
    expect(canMoveEntry(file, "/var/log/")).toBe(false);
  });

  it("文件和目录都可以拖入其它目录", () => {
    expect(canMoveEntry(file, "/var/log/archive")).toBe(true);
    expect(canMoveEntry(dir, "/var/log/archive")).toBe(true);
  });

  it("目录不能拖进自己或自己的子孙目录", () => {
    expect(canMoveEntry(dir, "/var/log/old")).toBe(false);
    expect(canMoveEntry(dir, "/var/log/old/sub")).toBe(false);
    // 同前缀但不同目录是允许的
    expect(canMoveEntry(dir, "/var/log/other")).toBe(true);
    expect(canMoveEntry(dir, "/var/log/old2")).toBe(true);
  });

  it("目标必须是绝对路径", () => {
    expect(canMoveEntry(file, "archive")).toBe(false);
    expect(canMoveEntry(file, "")).toBe(false);
  });

  it("拼出移动后的完整路径", () => {
    expect(moveTargetPath(file, "/var/log/archive")).toBe("/var/log/archive/app.log");
    expect(moveTargetPath(file, "/var/log/archive/")).toBe("/var/log/archive/app.log");
    expect(moveTargetPath(file, "/")).toBe("/app.log");
  });
});

function conflict(patch: Partial<import("../types").ConflictInfo> = {}) {
  return {
    name: "a.txt",
    localPath: "C:/tmp/a.txt",
    localDir: false,
    localSize: 10,
    localMtime: 200,
    remotePath: "/srv/a.txt",
    remoteDir: false,
    remoteSize: 8,
    remoteMtime: 100,
    nestedConflicts: 0,
    nestedNewer: 0,
    nestedLimited: false,
    ...patch,
  };
}

describe("上传冲突处理", () => {
  it("默认全部跳过", () => {
    const c = [conflict(), conflict({ localPath: "C:/tmp/b.txt", name: "b.txt" })];
    expect(defaultConflictChoices(c)).toEqual({
      "C:/tmp/a.txt": "skip",
      "C:/tmp/b.txt": "skip",
    });
  });

  it("只传较新：本地较新覆盖，远端较新跳过，同名目录增量合并，类型不同保留两者", () => {
    const choices = newerConflictChoices([
      conflict({ localPath: "new", localMtime: 300, remoteMtime: 100 }),
      conflict({ localPath: "old", localMtime: 100, remoteMtime: 300 }),
      conflict({ localPath: "unknown", remoteMtime: 0 }),
      conflict({
        localPath: "dir",
        localDir: true,
        remoteDir: true,
        localMtime: 100,
        remoteMtime: 300,
        nestedConflicts: 3,
        nestedNewer: 1,
      }),
      conflict({ localPath: "mixed", localDir: true, remoteDir: false }),
    ]);
    expect(choices).toEqual({
      new: "overwrite",
      old: "skip",
      unknown: "overwrite",
      dir: "newer",
      mixed: "keep",
    });
  });
});
