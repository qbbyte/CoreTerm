import { describe, expect, it } from "vitest";

import { b64ToBytes, humanBytes, makeDecoder } from "./bytes";

describe("b64ToBytes", () => {
  it("还原成原始字节", () => {
    expect(Array.from(b64ToBytes("aGk="))).toEqual([104, 105]);
  });

  it("中文是多字节，解码后长度按字节算", () => {
    // "终" 的 UTF-8 是 E7 BB 88
    const bytes = b64ToBytes("57uI");
    expect(Array.from(bytes)).toEqual([0xe7, 0xbb, 0x88]);
  });

  it("空串得到空数组", () => {
    expect(b64ToBytes("").length).toBe(0);
  });
});

describe("makeDecoder", () => {
  it("认识的标签直接用", () => {
    expect(makeDecoder("utf-8").encoding).toBe("utf-8");
  });

  it("非法标签退回 UTF-8，不让预览整个挂掉", () => {
    expect(makeDecoder("not-a-real-encoding").encoding).toBe("utf-8");
  });
});

describe("humanBytes", () => {
  it("零、负数与脏数据都落到 0 B", () => {
    expect(humanBytes(0)).toBe("0 B");
    expect(humanBytes(-5)).toBe("0 B");
    expect(humanBytes(Number.NaN)).toBe("0 B");
  });

  it("小于 1KB 原样显示字节", () => {
    expect(humanBytes(1023)).toBe("1023 B");
  });

  it("KB 档保留一位小数，10 以上取整", () => {
    expect(humanBytes(1536)).toBe("1.5 KB");
    expect(humanBytes(15 * 1024)).toBe("15 KB");
  });

  it("大数升到 MB / GB", () => {
    expect(humanBytes(5 * 1024 * 1024)).toBe("5.0 MB");
    expect(humanBytes(2.5 * 1024 * 1024 * 1024)).toBe("2.5 GB");
  });
});
