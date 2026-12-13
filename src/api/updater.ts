/**
 * 自动更新。
 *
 * 检查地址与签名公钥在 `tauri.conf.json` 的 `plugins.updater` 里：清单来自
 * GitHub Releases 的 `latest.json`，安装包用内置公钥验签后才安装。
 * 发布时由 CI 产出 `.sig` 与 `latest.json`（见 README「自动更新」）。
 */

import { check, type Update } from "@tauri-apps/plugin-updater";

export interface UpdateCheck {
  /** 为空表示已经是最新版本 */
  update: Update | null;
}

export interface UpdateProgress {
  downloaded: number;
  /** 服务端没给 Content-Length 时为 null，进度条改为不确定态 */
  total: number | null;
}

export async function checkForUpdate(): Promise<UpdateCheck> {
  const update = await check();
  return { update };
}

/** 下载并安装；安装完成后需要重启应用才会运行新版本 */
export async function installUpdate(
  update: Update,
  onProgress: (p: UpdateProgress) => void
): Promise<void> {
  let downloaded = 0;
  let total: number | null = null;
  await update.downloadAndInstall((event) => {
    if (event.event === "Started") {
      total = event.data.contentLength ?? null;
      onProgress({ downloaded, total });
      return;
    }
    if (event.event === "Progress") {
      downloaded += event.data.chunkLength;
    }
    onProgress({ downloaded, total });
  });
}

/** 不放安装时的检查结果要显式释放，否则 Rust 侧会一直占着这份更新资源 */
export async function discardUpdate(update: Update): Promise<void> {
  await update.close().catch(() => {});
}
