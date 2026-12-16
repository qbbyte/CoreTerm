import { describe, expect, it } from "vitest";

import {
  BUNDLE_FORMAT,
  buildPayload,
  decryptBundle,
  encryptBundle,
  KDF_ITERATIONS,
  mergeSessions,
  peekBundle,
  sanitizeSessions,
} from "./bundle";
import type { SessionMeta } from "../types";

const host = (over: Partial<SessionMeta> = {}): SessionMeta => ({
  id: "s1",
  name: "web-01",
  group: "生产/华东",
  host: "10.0.0.1",
  port: 22,
  user: "root",
  savePassword: true,
  ...over,
});

describe("sanitizeSessions", () => {
  it("剥掉跳板机内存里的密码与私钥口令", () => {
    const s = host({
      proxy: {
        kind: "jump",
        host: "bastion",
        port: 22,
        user: "jump",
        password: "secret",
        keyPassphrase: "phrase",
        keyPath: "/k",
      },
    });
    const out = sanitizeSessions([s])[0];
    expect(out.proxy).toEqual({
      kind: "jump",
      host: "bastion",
      port: 22,
      user: "jump",
      keyPath: "/k",
    });
  });

  it("剥掉跳板链每一跳里的密码与私钥口令", () => {
    const s = host({
      proxy: {
        kind: "chain",
        hops: [
          { host: "bastion-1", port: 22, user: "ops", password: "p1", keyPath: "/k1" },
          { host: "bastion-2", port: 2222, user: "root", keyPassphrase: "phrase" },
        ],
      },
    });
    const out = sanitizeSessions([s])[0];
    expect(out.proxy).toEqual({
      kind: "chain",
      hops: [
        { host: "bastion-1", port: 22, user: "ops", keyPath: "/k1" },
        { host: "bastion-2", port: 2222, user: "root" },
      ],
    });
  });

  it("不改动原对象", () => {
    const s = host();
    sanitizeSessions([s]);
    expect(s.name).toBe("web-01");
  });
});

describe("加密往返", () => {
  it("同口令能解回原样，头部可读", async () => {
    const payload = buildPayload(
      [host()],
      [{ host: "10.0.0.1", port: 22, user: "root", password: "p" }]
    );
    const text = await encryptBundle(payload, "  hunter2  ");
    const env = JSON.parse(text);
    expect(env.format).toBe(BUNDLE_FORMAT);
    expect(env.kdf.iter).toBe(KDF_ITERATIONS);
    expect(peekBundle(text)).toMatchObject({ version: 1, iter: KDF_ITERATIONS });
    // 明文不能出现在文件里
    expect(text.includes("web-01")).toBe(false);
    expect(text.includes("hunter2")).toBe(false);

    const back = await decryptBundle(text, "  hunter2  ");
    expect(back.sessions[0].name).toBe("web-01");
    expect(back.credentials?.[0].password).toBe("p");
  });

  it("口令错与文件坏要能分别说清", async () => {
    const text = await encryptBundle(buildPayload([host()]), "right");
    await expect(decryptBundle(text, "wrong")).rejects.toThrow("口令不对");
    await expect(decryptBundle("{}", "x")).rejects.toThrow("不是 CoreTerm 的会话包");
    await expect(decryptBundle('{"format":"coreterm.bundle"}', "x")).rejects.toThrow("版本");
    await expect(decryptBundle("not json", "x")).rejects.toThrow("不是合法 JSON");
  });

  it("空口令直接拒绝", async () => {
    await expect(encryptBundle(buildPayload([host()]), "   ")).rejects.toThrow("口令不能为空");
  });

  it("同一份内容两次加密结果不同（盐与 IV 是随机的）", async () => {
    const p = buildPayload([host()]);
    const a = await encryptBundle(p, "x");
    const b = await encryptBundle(p, "x");
    expect(a).not.toBe(b);
  });
});

describe("mergeSessions", () => {
  let n = 0;
  const makeId = () => `new-${(n += 1)}`;

  it("按 user@host:port 去重，新记录换 id", () => {
    const existing = [host()];
    const incoming = [
      host(),
      host({ id: "x", name: "db-01", host: "10.0.0.2", group: "生产/华北" }),
    ];
    const { fresh, skipped } = mergeSessions(existing, incoming, makeId);
    expect(skipped).toBe(1);
    expect(fresh).toHaveLength(1);
    expect(fresh[0].name).toBe("db-01");
    expect(fresh[0].id).toBe("new-1");
  });

  it("同主机不同端口算两台", () => {
    const { fresh } = mergeSessions([host()], [host({ id: "y", port: 2222 })], makeId);
    expect(fresh).toHaveLength(1);
  });

  it("缺主机名或名字的条目跳过，端口为空回退 22", () => {
    const broken = [{ ...host(), host: "" }] as SessionMeta[];
    expect(mergeSessions([], broken, makeId).skipped).toBe(1);
    const { fresh } = mergeSessions([], [host({ id: "z", port: 0 as number })], makeId);
    expect(fresh[0].port).toBe(22);
  });
});
