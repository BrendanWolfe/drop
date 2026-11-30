import type { QueueState } from "../composables/downloads.ts";
import type { DownloadableType } from "../types.ts";

type Target = {
  id: string;
  version: string;
  downloadType: DownloadableType.Game | DownloadableType.InstallerAsset;
};

function formatEta(seconds: number) {
  if (seconds < 60) return `${seconds}s left`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m ${seconds % 60}s left`;
  return `${Math.floor(minutes / 60)}h ${minutes % 60}m left`;
}

export function companionTransfer(queue: QueueState, target: Target) {
  const index = queue.queue.findIndex(
    ({ meta }) =>
      meta.id === target.id &&
      meta.version === target.version &&
      meta.downloadType === target.downloadType,
  );
  const item = queue.queue[index];
  if (!item) return;
  if (index !== 0) return { status: "In the download queue" };
  if (queue.status === "Paused") return { status: "Paused" };
  if (queue.status !== "Downloading")
    return { status: "In the download queue" };

  switch (item.status) {
    case "Preparing":
      return { status: "Preparing files…" };
    case "Validating":
      return { status: "Verifying files…" };
    case "Extracting":
      return { status: "Extracting files…" };
    case "Downloading": {
      const percent =
        item.dl_max > 0 && Number.isFinite(item.dl_current / item.dl_max)
          ? Math.floor(
              Math.max(0, Math.min(100, (item.dl_current * 100) / item.dl_max)),
            )
          : undefined;
      const seconds = item.dl_eta_seconds;
      return {
        status: "Downloading",
        progress: {
          percent,
          eta:
            seconds && Number.isSafeInteger(seconds) && seconds > 0
              ? formatEta(seconds)
              : percent === 100
                ? undefined
                : "Estimating time left…",
        },
      };
    }
    default:
      return { status: "In the download queue" };
  }
}
