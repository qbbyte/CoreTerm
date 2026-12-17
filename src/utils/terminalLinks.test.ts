import { describe, expect, it } from "vitest";

import { scanLinks } from "./terminalLinks";

const paths = (line: string) =>
  scanLinks(line)
    .filter((l) => l.kind === "path")
    .map((l) => (l.kind === "path" ? l.path : ""));

describe("终端里的可点链接", () => {
  it("认出绝对路径，并带上行号", () => {
    const line = "open /var/log/nginx/error.log and /etc/nginx/nginx.conf:42";
    const [a, b] = scanLinks(line);
    expect(a).toMatchObject({ kind: "path", path: "/var/log/nginx/error.log" });
    expect(b).toMatchObject({ kind: "path", path: "/etc/nginx/nginx.conf", line: 42 });
    // start / end 是行内下标、end 开区间，配合 xterm 的 1 基坐标
    expect(line.slice(a.start, a.end)).toBe("/var/log/nginx/error.log");
    expect(line.slice(b.start, b.end)).toBe("/etc/nginx/nginx.conf:42");
  });

  it("不把 URL 的尾巴或相对路径当路径", () => {
    expect(paths("see https://example.com/a/b for details")).toEqual([]);
    expect(paths("cd src/utils/format.ts")).toEqual([]);
    // 行首就是路径时要能认
    expect(paths("/etc/hosts")).toEqual(["/etc/hosts"]);
  });

  it("句末标点不算路径的一部分", () => {
    const [m] = scanLinks("日志在 /var/log/app.log.");
    expect(m).toMatchObject({ path: "/var/log/app.log" });
    expect(m.text).toBe("/var/log/app.log");
  });

  it("认出 ssh 命令，端口与用户名都能解析", () => {
    const [a, b] = scanLinks("ssh root@10.0.0.9 和 ssh -p 2222 ops@bastion.example.com");
    expect(a).toMatchObject({ kind: "ssh", user: "root", host: "10.0.0.9", port: undefined });
    expect(b).toMatchObject({ kind: "ssh", user: "ops", host: "bastion.example.com", port: 2222 });
  });

  it("裸的 user@host 不认：它和邮箱长得一样", () => {
    expect(scanLinks("联系 zhang@example.com 处理").filter((l) => l.kind === "ssh")).toEqual([]);
  });

  it("`ssh -V` 这类没有主机的写法不当成可连目标", () => {
    expect(scanLinks("ssh -V").filter((l) => l.kind === "ssh")).toEqual([]);
  });

  it("同一行里两条路径按出现顺序排好", () => {
    const got = scanLinks("cp /data/a.tar.gz /srv/app/");
    expect(got.map((l) => l.kind)).toEqual(["path", "path"]);
    expect(got[0].start).toBeLessThan(got[1].start);
    // `ops@backup:/srv` 这种 scp 远端写法里，冒号后面的不是本机路径
    expect(paths("scp /data/a.tar.gz ops@backup:/srv")).toEqual(["/data/a.tar.gz"]);
  });
});
