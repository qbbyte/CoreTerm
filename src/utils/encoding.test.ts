import { describe, expect, it } from "vitest";

import { encodingLabel, normalizeEncoding } from "./encoding";

describe("normalizeEncoding", () => {
  it("没配就是 UTF-8", () => {
    expect(normalizeEncoding(undefined)).toBe("utf-8");
    expect(normalizeEncoding("")).toBe("utf-8");
  });

  it("别名归一到 WHATWG 规范标签", () => {
    // 手改过 sessions.json 的人可能写大写或 GB2312 这类旧名
    expect(normalizeEncoding("GB2312")).toBe("gbk");
    expect(normalizeEncoding("BIG5")).toBe("big5");
  });

  it("不认识的标签退回 UTF-8，不让终端整屏挂掉", () => {
    expect(normalizeEncoding("gb2312-charset-x")).toBe("utf-8");
  });
});

describe("encodingLabel", () => {
  it("候选里有的用写好的名字", () => {
    expect(encodingLabel("utf-8")).toBe("UTF-8");
    expect(encodingLabel(undefined)).toBe("UTF-8");
  });

  it("候选外的按原值大写，至少别显示成空白", () => {
    expect(encodingLabel("koi8-r")).toBe("KOI8-R");
  });
});
