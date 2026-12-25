import { isTauri } from "@tauri-apps/api/core";

export type UpdateState =
  | { status: "idle" }
  | { status: "checking" }
  | { status: "up-to-date" }
  | { status: "available"; version: string; body: string | null }
  | { status: "installing"; version: string }
  | { status: "error"; message: string };

export async function checkForUpdate(): Promise<UpdateState> {
  if (!isTauri())
    return {
      status: "error",
      message: "Atualização disponível apenas no app desktop.",
    };
  try {
    const { check } = await import("@tauri-apps/plugin-updater");
    const update = await check();
    if (!update) return { status: "up-to-date" };
    return {
      status: "available",
      version: update.version,
      body: update.body ?? null,
    };
  } catch (e) {
    return {
      status: "error",
      message: String(e instanceof Error ? e.message : e),
    };
  }
}

export async function installUpdate(
  onProgress?: (downloaded: number, total: number | null) => void,
): Promise<UpdateState> {
  if (!isTauri())
    return {
      status: "error",
      message: "Atualização disponível apenas no app desktop.",
    };
  try {
    const { check } = await import("@tauri-apps/plugin-updater");
    const { relaunch } = await import("@tauri-apps/plugin-process");
    const update = await check();
    if (!update) return { status: "up-to-date" };
    let downloaded = 0;
    let total: number | null = null;
    await update.downloadAndInstall((event) => {
      if (event.event === "Started") {
        total = event.data.contentLength ?? null;
        onProgress?.(downloaded, total);
      } else if (event.event === "Progress") {
        downloaded += event.data.chunkLength;
        onProgress?.(downloaded, total);
      } else if (event.event === "Finished") {
        onProgress?.(downloaded, total);
      }
    });
    await relaunch();
    return { status: "installing", version: update.version };
  } catch (e) {
    return {
      status: "error",
      message: String(e instanceof Error ? e.message : e),
    };
  }
}
