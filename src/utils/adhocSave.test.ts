import { describe, expect, it } from "vitest";

import { adhocSaveDefaults } from "./adhocSave";

describe("adhocSaveDefaults", () => {
  const base = { name: "deploy@10.0.0.8", host: "10.0.0.8", port: 2222, user: "deploy" };

  it("正常临时会话照原样预填，缺失的端口与用户名兜底", () => {
    expect(adhocSaveDefaults(base, false, false)).toEqual({
      name: "deploy@10.0.0.8",
      group: "",
      host: "10.0.0.8",
      port: 2222,
      user: "deploy",
      savePassword: false,
      authType: "password",
      keyPath: "",
      autoLog: false,
      forwardAgent: false,
    });
  });

  it("端口为 0 时回到 22，用户名为空时回到 root", () => {
    const d = adhocSaveDefaults({ name: "", host: "example.com", port: 0, user: " " }, false, true);
    expect(d.port).toBe(22);
    expect(d.user).toBe("root");
    // 名称为空时用 user@host 补一个可读的默认名
    expect(d.name).toBe("root@example.com");
    expect(d.autoLog).toBe(true);
  });

  it("只有凭据库里已有密码时才默认勾选记住密码", () => {
    expect(adhocSaveDefaults(base, true, false).savePassword).toBe(true);
    expect(adhocSaveDefaults(base, false, false).savePassword).toBe(false);
  });
});
