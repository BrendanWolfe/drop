import assert from "node:assert/strict";
import test from "node:test";
import type { QueueState } from "../composables/downloads.ts";
import type { DownloadableType } from "../types.ts";
import { companionTransfer } from "../utils/installer-companion-progress.ts";

const asset = {
  id: "installer",
  version: "asset-1",
  downloadType: "InstallerAsset" as DownloadableType.InstallerAsset,
} as const;
const sourceGame = {
  id: "library-game",
  version: "pinned-version",
  downloadType: "Game" as DownloadableType.Game,
} as const;
const active = {
  meta: asset,
  status: "Downloading",
  dl_progress: 0.29,
  dl_current: 290_000_000,
  dl_max: 1_000_000_000,
  dl_eta_seconds: 137,
  disk_progress: 0.27,
  disk_current: 270_000_000,
  disk_max: 1_000_000_000,
};
const snapshot = (...queue: QueueState["queue"]): QueueState => ({
  queue,
  status: "Downloading",
});

test("only the active companion shows percentage and its transfer's ETA", () => {
  const waiting = { ...asset, version: "asset-2" };
  const queue = snapshot(active, { ...active, meta: waiting });
  assert.deepEqual(companionTransfer(queue, asset), {
    status: "Downloading",
    progress: { percent: 29, eta: "2m 17s left" },
  });
  assert.deepEqual(companionTransfer(queue, waiting), {
    status: "In the download queue",
  });
  assert.equal(
    companionTransfer(queue, { ...asset, id: "other-installer" }),
    undefined,
  );
});

test("pinned library rows match the exact source export, not another version or emulator", () => {
  assert.deepEqual(
    companionTransfer(snapshot({ ...active, meta: sourceGame }), sourceGame)
      ?.progress,
    {
      percent: 29,
      eta: "2m 17s left",
    },
  );
  for (const meta of [
    { ...sourceGame, version: "another-version" },
    { ...sourceGame, downloadType: "Emulator" as DownloadableType.Emulator },
  ]) {
    assert.equal(
      companionTransfer(snapshot({ ...active, meta }), sourceGame),
      undefined,
    );
  }
});

test("paused, waiting, and verifying transfers do not display an old ETA", () => {
  assert.deepEqual(
    companionTransfer({ ...snapshot(active), status: "Paused" }, asset),
    { status: "Paused" },
  );
  assert.deepEqual(
    companionTransfer(snapshot({ ...active, status: "Queued" }), asset),
    { status: "In the download queue" },
  );
  assert.deepEqual(
    companionTransfer(snapshot({ ...active, status: "Validating" }), asset),
    { status: "Verifying files…" },
  );
  assert.equal(companionTransfer(snapshot(), asset), undefined);
});

test("unknown totals or speed don't produce a bogus percent or time estimate", () => {
  const starting = { ...active, dl_current: 0, dl_max: 0, dl_eta_seconds: 0 };
  assert.deepEqual(companionTransfer(snapshot(starting), asset)?.progress, {
    percent: undefined,
    eta: "Estimating time left…",
  });
  assert.deepEqual(
    companionTransfer(
      snapshot({ ...starting, dl_current: 101, dl_max: 100 }),
      asset,
    )?.progress,
    {
      percent: 100,
      eta: undefined,
    },
  );
});
