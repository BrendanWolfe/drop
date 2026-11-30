import { test } from "node:test";
import assert from "node:assert/strict";
import { DownloadRegistry, type ActiveDownload } from "./registry.ts";
import { displayDownloadVersion, downloadTitleLookup } from "./titles.ts";

const entry: Omit<ActiveDownload, "startedAt" | "updatedAt" | "stale"> = {
  sessionId: "session",
  gameId: "game",
  versionId: "version",
  state: "Downloading",
  bytesDownloaded: 50,
  bytesTotal: 100,
  bytesPerSecond: 25,
  clientId: "client",
  userId: "user",
  userName: "Player",
  deviceName: "Desktop",
  gameTitle: "Game",
};

test("separate devices downloading the same game get separate cards", () => {
  const registry = new DownloadRegistry();
  registry.replace("one", "boot", 1, [{ ...entry, clientId: "one" }], 0);
  registry.replace("two", "boot", 1, [{ ...entry, clientId: "two" }], 0);
  assert.equal(registry.snapshot(0).length, 2);
});

test("emulator downloads appear alongside game downloads", () => {
  const registry = new DownloadRegistry();
  registry.replace(
    "client",
    "boot",
    1,
    [
      entry,
      {
        ...entry,
        sessionId: "emulator-session",
        gameId: "emulator",
        versionId: "pinned-emulator-version",
        gameTitle: "Example emulator",
      },
    ],
    0,
  );
  assert.deepEqual(
    registry
      .snapshot(0)
      .map((download) => download.gameId)
      .sort(),
    ["emulator", "game"],
  );
});

test("live reporting resolves separate companions for the same game and hides asset IDs", async () => {
  const registry = new DownloadRegistry();
  const game = { id: entry.gameId, mName: "Installer game" };
  const asset = (name: string) => ({
    id: `installer-asset-${name}`,
    name,
    version: { game },
  });
  const reports = [
    entry,
    ...["Game data", "Extra files"].map((name) => ({
      ...entry,
      sessionId: name,
      versionId: asset(name).id,
    })),
  ];
  const titleFor = await downloadTitleLookup(
    [
      ...reports,
      { ...reports[1]!, gameId: "unrelated" },
      { ...entry, versionId: "installer-asset-missing" },
    ],
    async (ids) => {
      assert.deepEqual(ids, [game.id]);
      return [game];
    },
    async (ids) => {
      assert.deepEqual(ids, [
        asset("Game data").id,
        asset("Extra files").id,
        "installer-asset-missing",
      ]);
      return [asset("Game data"), asset("Extra files")];
    },
  );
  assert.equal(titleFor({ ...reports[1]!, gameId: "unrelated" }), undefined);
  assert.equal(
    titleFor({ ...entry, versionId: "installer-asset-missing" }),
    undefined,
  );
  registry.replace(
    "client",
    "boot",
    1,
    reports.map((report) => ({
      ...report,
      gameTitle: titleFor(report)!,
      versionId: displayDownloadVersion(report.versionId),
    })),
    0,
  );
  assert.deepEqual(
    registry.snapshot(0).map((report) => [report.gameTitle, report.versionId]),
    [
      ["Extra files (installer companion for Installer game)", ""],
      ["Game data (installer companion for Installer game)", ""],
      ["Installer game", "version"],
    ],
  );
});

test("stale sessions stop contributing bandwidth and expire", () => {
  const registry = new DownloadRegistry();
  registry.replace("client", "boot", 1, [entry], 0);
  assert.equal(registry.snapshot(14_999)[0]!.stale, false);
  assert.equal(registry.snapshot(15_000)[0]!.bytesPerSecond, 0);
  assert.equal(registry.snapshot(15_000)[0]!.stale, true);
  assert.deepEqual(registry.snapshot(60_000), []);
});

test("empty snapshots clear finished downloads; old snapshots cannot resurrect them", () => {
  const registry = new DownloadRegistry();
  registry.replace("client", "boot", 1, [entry], 0);
  registry.replace("client", "boot", 2, [], 100);
  registry.replace("client", "boot", 1, [entry], 200);
  assert.deepEqual(registry.snapshot(200), []);
});

test("heartbeats preserve the start time and paused downloads report zero speed", () => {
  const registry = new DownloadRegistry();
  registry.replace("client", "boot", 1, [entry], 100);
  registry.replace("client", "boot", 2, [{ ...entry, state: "Paused" }], 1000);
  assert.equal(registry.snapshot(1000)[0]!.startedAt, 100);
  assert.equal(registry.snapshot(1000)[0]!.bytesPerSecond, 0);
});
