#!/usr/bin/env node
/**
 * 把 release 产物整理成「绿色版」压缩包（免安装，解压即用）。
 *
 * 用法：
 *   node scripts/package-portable.mjs                       # 本机 target
 *   node scripts/package-portable.mjs universal-apple-darwin # 指定 target 三元组
 *
 * 与安装版的关系：安装版由 `tauri build` 出 msi / nsis / dmg / deb，走正常卸载流程；
 * 绿色版只是把同一个可执行文件压成 zip，不写注册表、不需要管理员权限。
 * 数据目录与安装版相同（%APPDATA%\com.qbbyte.coreterm 等），覆盖 exe 即完成升级。
 */
import { execFileSync } from "node:child_process";
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const version = JSON.parse(readFileSync("package.json", "utf8")).version;
const triple = process.argv[2] ?? "";
const releaseDir = triple
  ? join("src-tauri", "target", triple, "release")
  : join("src-tauri", "target", "release");
const outDir = resolve("out");

const usageNote = `CoreTerm ${version} 绿色版（免安装）

1. 把整个文件夹放到任意位置（例如桌面），双击 CoreTerm 启动。
2. 不需要管理权限，也不会写注册表；删除文件夹即卸载。
3. 会话、密钥与配置存在 %APPDATA%\\com.qbbyte.coreterm，升级时用新版本覆盖即可保留。
4. Windows 10 如果双击没反应，通常是缺少 WebView2 运行时：
   https://go.microsoft.com/fwlink/p/?LinkId=2124703
5. 首次运行可能被 SmartScreen 拦下（本版本未做代码签名）：
   点「更多信息」→「仍要运行」。zip 若带「来自其他计算机」标记，
   可右键 zip → 属性 → 勾选「解除锁定」后再解压。
6. 绿色版没有自动更新，新版本请直接覆盖 exe。
`;

function fail(msg) {
  console.error(`✗ ${msg}`);
  process.exit(1);
}

function zipOnWindows(dir, zip) {
  rmSync(zip, { force: true });
  execFileSync(
    "powershell",
    [
      "-NoProfile",
      "-NonInteractive",
      "-Command",
      `Compress-Archive -LiteralPath '${dir}' -DestinationPath '${zip}' -Force`,
    ],
    { stdio: "inherit" }
  );
}

function zipWithDitto(src, zip) {
  rmSync(zip, { force: true });
  // ditto 保留 .app 里的符号链接与资源分支，比 zip 命令可靠
  execFileSync("ditto", ["-c", "-k", "--sequesterRsrc", "--keepParent", src, zip], {
    stdio: "inherit",
  });
}

mkdirSync(outDir, { recursive: true });

if (process.platform === "win32") {
  const exe = join(releaseDir, "coreterm.exe");
  if (!existsSync(exe)) {
    fail(`找不到 ${exe}，先运行 npm run tauri -- build --no-bundle`);
  }
  // 暂存目录放在系统临时目录：out/ 里只留最终产物，
  // 否则 `gh release upload out/*` 会把这个文件夹也当成资产上传（Windows 上直接报 Incorrect function）
  const stage = mkdtempSync(join(tmpdir(), "coreterm-portable-"));
  const dir = join(stage, `CoreTerm_${version}_portable_x64`);
  mkdirSync(dir, { recursive: true });
  cpSync(exe, join(dir, "CoreTerm.exe"));
  writeFileSync(join(dir, "使用说明.txt"), usageNote, "utf8");
  const zip = join(outDir, `CoreTerm_${version}_portable_x64.zip`);
  zipOnWindows(dir, zip);
  rmSync(stage, { recursive: true, force: true });
  console.log(`\n✓ 绿色版：${zip}`);
} else if (process.platform === "darwin") {
  const app = join(releaseDir, "bundle", "macos", "CoreTerm.app");
  const zip = join(outDir, `CoreTerm_${version}_portable_macos.zip`);
  if (existsSync(app)) {
    zipWithDitto(app, zip);
  } else {
    // --no-bundle 时没有 .app，只能压裸二进制；仅适合临时分发
    const bin = join(releaseDir, "coreterm");
    if (!existsSync(bin)) fail(`找不到 ${app} 或 ${bin}`);
    zipWithDitto(bin, zip);
  }
  console.log(`\n✓ 绿色版：${zip}`);
} else {
  // Linux：AppImage 本身就是单文件便携格式，直接改名收进 out/
  const appimageDir = join(releaseDir, "bundle", "appimage");
  const appimage = existsSync(appimageDir)
    ? readdirSync(appimageDir).find((f) => f.endsWith(".AppImage"))
    : undefined;
  if (!appimage) {
    fail(`找不到 AppImage（${appimageDir}），先运行 npm run tauri -- build`);
  }
  const dst = join(outDir, `CoreTerm_${version}_portable_x86_64.AppImage`);
  cpSync(join(appimageDir, appimage), dst);
  console.log(`\n✓ 绿色版：${dst}`);
}
