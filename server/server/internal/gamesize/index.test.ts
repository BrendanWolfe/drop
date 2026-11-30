import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { mock, test } from "node:test";
import type { LibraryInput } from "../library/installer-input-paths.ts";
import type { DropletManifest } from "../library/manifest/utils.ts";

const moduleMock = (
  mock as unknown as {
    module: (
      specifier: string,
      options: {
        defaultExport?: unknown;
        namedExports?: Record<string, unknown>;
      },
    ) => void;
  }
).module.bind(mock);

const cache = new Map<string, unknown>();
moduleMock(new URL("../cache/index.ts", import.meta.url).href, {
  defaultExport: {
    createCache: () => ({
      has: async (key: string) => cache.has(key),
      get: async (key: string) => cache.get(key),
      set: async (key: string, value: unknown) => cache.set(key, value),
    }),
  },
});

type Version = {
  delta: boolean;
  dropletManifest: string;
  installerLibraryInputs?: LibraryInput[];
  installerAssets?: {
    id: string;
    filesystemKey: string | null;
    targetPath: string;
    manifest: string;
  }[];
  fileList?: string[];
  companionArchiveManifest?: string;
};
let version: Version | null;
const sources = new Map<string, Version>();
const findUnique = mock.fn(
  async (query: { where: { versionId: string; gameId?: string } }) =>
    query.where.gameId ? (sources.get(query.where.versionId) ?? null) : version,
);
moduleMock(new URL("../db/database.ts", import.meta.url).href, {
  defaultExport: { gameVersion: { findUnique } },
});

let manifestDetails: {
  installSize: number;
  downloadSize: number;
  manifests?: Record<string, DropletManifest>;
  fileList?: Record<string, string>;
} = { installSize: 150, downloadSize: 200 };
const createDownloadManifestDetails = mock.fn(
  async (_versionId: string, _previousId?: string) => manifestDetails,
);
moduleMock(new URL("../library/manifest/index.ts", import.meta.url).href, {
  namedExports: { createDownloadManifestDetails },
});

const { default: gameSizeManager } = await import("./index.ts");

function reset(size = 123) {
  cache.clear();
  findUnique.mock.resetCalls();
  sources.clear();
  createDownloadManifestDetails.mock.resetCalls();
  // No chunks are needed: size reads must not enumerate the manifest's files.
  version = { delta: false, dropletManifest: JSON.stringify({ size }) };
  manifestDetails = { installSize: 150, downloadSize: 200 };
}

test("full version sizes use the stored total without constructing a download manifest", async () => {
  reset(5_000_000_000);
  assert.deepEqual(await gameSizeManager.getVersionSize("full"), {
    versionId: "full",
    installSize: 5_000_000_000,
    downloadSize: 5_000_000_000,
  });
  assert.deepEqual(findUnique.mock.calls[0]?.arguments[0], {
    where: { versionId: "full" },
    select: { delta: true, dropletManifest: true },
  });
  assert.equal(createDownloadManifestDetails.mock.callCount(), 0);

  await gameSizeManager.getVersionSize("full");
  assert.equal(findUnique.mock.callCount(), 1, "the size result is cached");
});

test("empty full versions retain zero sizes", async () => {
  reset(0);
  assert.deepEqual(await gameSizeManager.getVersionSize("empty"), {
    versionId: "empty",
    installSize: 0,
    downloadSize: 0,
  });
  assert.equal(createDownloadManifestDetails.mock.callCount(), 0);
});

test("archive version sizes distinguish compressed download bytes from extracted files", async () => {
  reset();
  version!.dropletManifest = JSON.stringify({
    version: "archive-v1",
    size: 100,
    archive: { install_size: 500 },
  });
  assert.deepEqual(await gameSizeManager.getVersionSize("archive"), {
    versionId: "archive",
    installSize: 500,
    downloadSize: 100,
  });
  assert.equal(createDownloadManifestDetails.mock.callCount(), 0);
  assert.equal(await gameSizeManager.getVersionDiskSize("archive"), 100);
});

test("delta versions still calculate sizes across their base versions", async () => {
  reset();
  version!.delta = true;
  assert.deepEqual(await gameSizeManager.getVersionSize("delta"), {
    versionId: "delta",
    ...manifestDetails,
  });
  assert.deepEqual(createDownloadManifestDetails.mock.calls[0]?.arguments, [
    "delta",
    undefined,
  ]);
});

test("update downloads retain their separate calculations and cache keys", async () => {
  reset();
  await gameSizeManager.getVersionSize("full");
  assert.deepEqual(await gameSizeManager.getVersionSize("full", "previous"), {
    versionId: "full",
    ...manifestDetails,
  });
  assert.deepEqual(createDownloadManifestDetails.mock.calls[0]?.arguments, [
    "full",
    "previous",
  ]);
  assert.equal(findUnique.mock.callCount(), 1);

  await gameSizeManager.getVersionSize("full", "previous");
  assert.equal(createDownloadManifestDetails.mock.callCount(), 1);
});

test("missing versions return null without constructing a manifest", async () => {
  reset();
  version = null;
  assert.equal(await gameSizeManager.getVersionSize("missing"), null);
  assert.equal(createDownloadManifestDetails.mock.callCount(), 0);
});

test("invalid manifests retain the null-on-failure behavior", async () => {
  reset();
  version!.dropletManifest = "invalid json";
  assert.equal(await gameSizeManager.getVersionSize("invalid"), null);
});

test("game detail queries omit the unused per-file data", () => {
  const source = readFileSync(
    new URL("../../api/v1/games/[id]/index.get.ts", import.meta.url),
    "utf8",
  );
  assert.match(
    source,
    /omit:\s*\{\s*dropletManifest: true,\s*fileList: true,\s*negativeFileList: true,\s*\}/,
  );
});

function fixtureManifest(): DropletManifest {
  const file = (filename: string, length: number) => ({
    filename,
    length,
    start: 0,
    permissions: 0,
  });
  return {
    version: "2",
    key: [],
    size: 400,
    chunks: {
      shared: {
        iv: [],
        checksum: "",
        files: [
          file("./game/main.bin", 100),
          file("game/metadata.bin", 20),
          file("unselected.bin", 80),
        ],
      },
      unused: { iv: [], checksum: "", files: [file("unrelated.bin", 200)] },
    },
  };
}

test("store totals count the installer, a shared asset once, and only pinned files and required chunks", async () => {
  reset();
  version!.dropletManifest = JSON.stringify({
    version: "archive-v1",
    size: 40,
    archive: { install_size: 60 },
  });
  const asset = {
    id: "asset-1",
    filesystemKey: "group",
    targetPath: "Game",
    manifest: JSON.stringify({ size: 500 }),
  };
  version!.installerAssets = [asset, { ...asset, id: "asset-2" }];
  version!.installerLibraryInputs = [
    { gameId: "game", versionId: "pin", kind: "folder", path: "game" },
    {
      gameId: "game",
      versionId: "pin",
      kind: "file",
      path: "game/metadata.bin",
    },
  ];
  sources.set("pin", {
    delta: false,
    dropletManifest: "unused",
    fileList: [".drop-archive"],
    companionArchiveManifest: JSON.stringify(fixtureManifest()),
  });
  assert.deepEqual(
    await gameSizeManager.getStoreVersionSize("installer", true),
    {
      versionId: "installer",
      installSize: 680,
      downloadSize: 740,
    },
  );
  assert.deepEqual(await gameSizeManager.getVersionSize("installer"), {
    versionId: "installer",
    installSize: 60,
    downloadSize: 40,
  });
  assert.equal(createDownloadManifestDetails.mock.callCount(), 0);
});

test("store sizes use the pinned manifest's effective files and don't index missing archives", async () => {
  reset();
  version!.installerAssets = [];
  version!.installerLibraryInputs = [
    {
      gameId: "game",
      versionId: "pin",
      kind: "file",
      path: "game/metadata.bin",
    },
  ];
  sources.set("pin", {
    delta: true,
    dropletManifest: "unused",
    fileList: ["game/metadata.bin"],
  });
  manifestDetails = {
    ...manifestDetails,
    manifests: { pin: fixtureManifest() },
    fileList: { "game/metadata.bin": "pin" },
  };
  assert.deepEqual(
    await gameSizeManager.getStoreVersionSize("delta-companion", true),
    {
      versionId: "delta-companion",
      installSize: 143,
      downloadSize: 323,
    },
  );
  sources.set("pin", {
    delta: false,
    dropletManifest: "unused",
    fileList: [".drop-archive"],
  });
  assert.equal(
    await gameSizeManager.getStoreVersionSize("missing-index", true),
    null,
  );
  assert.equal(createDownloadManifestDetails.mock.callCount(), 1);
});
