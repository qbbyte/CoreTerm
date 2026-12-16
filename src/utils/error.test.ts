import { describe, expect, it } from "vitest";

import { errText } from "./error";

describe("errText", () => {
  it("字符串错误原样返回", () => {
    expect(errText("连接超时", "默认文案")).toBe("连接超时");
  });

  it("优先取后端 AppError 序列化后的 message", () => {
    expect(errText({ kind: "notConnected", message: "会话已断开" }, "默认文案")).toBe("会话已断开");
  });

  it("拿不到 message 时用兜底文案", () => {
    expect(errText(null, "默认文案")).toBe("默认文案");
    expect(errText(undefined, "默认文案")).toBe("默认文案");
    expect(errText({ message: "" }, "默认文案")).toBe("默认文案");
    expect(errText({ message: 42 }, "默认文案")).toBe("默认文案");
  });
});
