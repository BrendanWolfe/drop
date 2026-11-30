import assert from "node:assert/strict";
import { mkdir, mkdtemp, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import {
  resolveFilesystemCompanion,
  resolveFilesystemCompanions,
} from "./installer-filesystem.ts";
import {
  companionFileLimit,
  installerAssetDownload,
  validateAssetTargets,
} from "./installer-assets.ts";
import { filesystemCompanionSelection } from "../../../utils/installer-companion.ts";

test("server-folder companions are confined, link-free and deterministic", async (t) => {
  const temp = await mkdtemp(path.join(tmpdir(), "drop-filesystem-"));
  t.after(() => rm(temp, { recursive: true, force: true }));
  const candidate = path.join(temp, "folder");
  await mkdir(candidate);
  const file = path.join(candidate, "game.bin");
  await writeFile(file, "test");
  const input = { path: candidate, kind: "folder", name: "My game" } as const;
  const noZip = async () => {
    throw new Error("Unexpected ZIP");
  };
  const first = await resolveFilesystemCompanion(input, [temp], [], noZip);
  assert.deepEqual(first.targets, ["game.bin"]);
  assert.equal(
    (
      await resolveFilesystemCompanion(
        { ...input, name: "Renamed" },
        [temp],
        [],
        noZip,
      )
    ).key,
    first.key,
  );
  await writeFile(file, "changed");
  assert.notEqual(
    (await resolveFilesystemCompanion(input, [temp], [], noZip)).key,
    first.key,
  );
  await assert.rejects(
    resolveFilesystemCompanion(input, [], [], noZip),
    /under DROP_INSTALLER/,
  );
  await assert.rejects(
    resolveFilesystemCompanion(input, [temp], [candidate], noZip),
    /inside a game library/,
  );
  await symlink(file, path.join(candidate, ".hidden"));
  await assert.rejects(
    resolveFilesystemCompanion(input, [temp], [], noZip),
    /symbolic links/,
  );
});

test("ZIP companions keep original depot names and unpack under the chosen player folder", async (t) => {
  const temp = await mkdtemp(path.join(tmpdir(), "drop-zip-"));
  t.after(() => rm(temp, { recursive: true, force: true }));
  const archive = path.join(temp, "game.zip");
  await writeFile(archive, "list via depot fixture");
  const input = { path: archive, kind: "folder", name: "Game" } as const;
  const { targets, backend } = await resolveFilesystemCompanion(
    input,
    [temp],
    [],
    async () => ["./data/eboot.bin"],
  );
  assert.equal(backend, archive);
  const entry = {
    filename: targets[0]!,
    start: 0,
    length: 4,
    permissions: 0o644,
  };
  const manifest = {
    version: "2" as const,
    size: 4,
    key: [],
    chunks: { chunk: { checksum: "hash", iv: [], files: [entry] } },
  };
  const client = installerAssetDownload("companion", manifest, {
    kind: "folder",
    target: "Game",
  });
  assert.deepEqual(client.fileList, { "Game/data/eboot.bin": "companion" });
  assert.equal(entry.filename, "./data/eboot.bin");
  await assert.rejects(
    resolveFilesystemCompanion(input, [temp], [], async () => ["../escaped"]),
    /Invalid companion path/,
  );
  await assert.rejects(
    resolveFilesystemCompanion(input, [temp], [], async () => [
      "Game.bin",
      "game.bin",
    ]),
    /duplicate/,
  );
  assert.throws(
    () => validateAssetTargets(["Data/first.bin", "data/second.bin"]),
    /differ only by case/,
  );
  assert.throws(
    () => validateAssetTargets(["Data/first.bin", "DATA"]),
    /file and folder share a name/,
  );
});

test("wrapped and root ZIP layouts give the player the same folder tree", async (t) => {
  const temp = await mkdtemp(path.join(tmpdir(), "drop-zip-layout-"));
  t.after(() => rm(temp, { recursive: true, force: true }));
  const expected = ["CUSA03173/eboot.bin", "CUSA03173/sub/data.bin"];
  for (const wrapped of [true, false]) {
    const archive = path.join(
      temp,
      wrapped ? "Bloodborne.zip" : "CUSA03173.zip",
    );
    await writeFile(archive, "list via depot fixture");
    const list = async () =>
      wrapped ? [...expected, "unrelated.bin"] : ["eboot.bin", "sub/data.bin"];
    const draft = {
      path: archive,
      kind: "folder",
      name: "",
      archiveEntry: wrapped ? "CUSA03173/" : "",
      zipMode: "folder",
    } as const;
    for (const single of [false, true]) {
      const input = filesystemCompanionSelection(
        single
          ? {
              ...draft,
              archiveEntry: wrapped ? expected[0]! : "eboot.bin",
              zipMode: "file",
            }
          : draft,
      );
      const { targets, name, kind, archiveEntry } =
        await resolveFilesystemCompanion(input, [temp], [], list);
      const client = installerAssetDownload(
        "asset",
        {
          version: "2",
          size: targets.length,
          key: [],
          chunks: {
            chunk: {
              checksum: "hash",
              iv: [],
              files: targets.map((filename) => ({
                filename,
                start: 0,
                length: 1,
                permissions: 0o644,
              })),
            },
          },
        },
        { kind, target: name, archiveEntry },
      );
      assert.deepEqual(
        Object.keys(client.fileList),
        single ? ["eboot.bin"] : expected,
      );
    }
  }
});

test("keep ZIP downloads the original file and ignores a previously selected entry", async (t) => {
  const temp = await mkdtemp(path.join(tmpdir(), "drop-zip-unchanged-"));
  t.after(() => rm(temp, { recursive: true, force: true }));
  const archive = path.join(temp, "Original.ZIP");
  await writeFile(archive, "opaque to the server");
  const draft = {
    path: archive,
    kind: "folder",
    name: "",
    archiveEntry: "game/data.bin",
    zipMode: "keep",
  } as const;
  const input = filesystemCompanionSelection(draft);
  assert.deepEqual(input, {
    path: archive,
    kind: "file",
    name: "Original.ZIP",
    archiveEntry: undefined,
  });
  assert.equal(
    filesystemCompanionSelection({ ...draft, name: "Installer data" }).name,
    "Installer data.zip",
  );
  const { targets, backend, kind } = await resolveFilesystemCompanion(
    input,
    [temp],
    [],
    async () => {
      assert.fail("the original ZIP must not be opened to list entries");
    },
  );
  assert.deepEqual(targets, ["Original.ZIP"]);
  assert.equal(backend, temp);
  assert.equal(kind, "file");

  const file = filesystemCompanionSelection({ ...draft, zipMode: "file" });
  assert.equal(file.archiveEntry, "game/data.bin");
  assert.equal(file.name, "data.bin");
  const folder = filesystemCompanionSelection({
    ...draft,
    zipMode: "folder",
    archiveEntry: "",
  });
  assert.equal(folder.kind, "folder");
  assert.equal(folder.archiveEntry, undefined);
  assert.equal(folder.name, "Original");
});

test("a 29,149-file companion fits the default limit and reports a configured lower limit", () => {
  const files = Array.from(
    { length: 29_149 },
    (_, i) => `CUSA03173/data/${i}.bin`,
  );
  validateAssetTargets(files, companionFileLimit(""));
  assert.throws(
    () => validateAssetTargets(files, companionFileLimit("20000")),
    /29149 files; the server limit is 20000/,
  );
  assert.throws(() => companionFileLimit("0"), /positive integer/);
});

test("adding individual copy paths to an extracted folder preserves its payload and reuse key", async (t) => {
  const temp = await mkdtemp(path.join(tmpdir(), "drop-zip-copy-paths-"));
  t.after(() => rm(temp, { recursive: true, force: true }));
  const archive = path.join(temp, "Game.zip");
  await writeFile(archive, "ZIP handled by depot fixture");
  const files = [
    "./game/code/data.bin",
    "game/meta/info.bin",
    "game/unrelated.bin",
    "outside.bin",
  ];
  const folder = {
    path: archive,
    name: "Game",
    kind: "folder",
    archiveEntry: "game",
  } as const;
  const list = async () => files;
  const [legacy] = await resolveFilesystemCompanions(
    [folder],
    [temp],
    [],
    list,
  );
  assert.deepEqual(legacy?.copyPaths, []);
  const [aliased] = await resolveFilesystemCompanions(
    [
      {
        ...folder,
        copyPaths: [
          { name: "Game data", path: "game/code/data.bin" },
          { name: "Game metadata", path: "game/meta/info.bin" },
        ],
      },
    ],
    [temp],
    [],
    list,
  );
  assert.equal(aliased?.key, legacy?.key);
  assert.deepEqual(aliased?.targets, legacy?.targets);
  assert.equal(aliased?.name, legacy?.name);
  assert.deepEqual(aliased?.copyPaths, [
    { name: "Game data", path: "code/data.bin", kind: "file" },
    { name: "Game metadata", path: "meta/info.bin", kind: "file" },
  ]);
  for (const candidate of [
    "outside.bin",
    "../escape",
    "game/meta",
    "game/missing.bin",
  ]) {
    await assert.rejects(
      resolveFilesystemCompanions(
        [{ ...folder, copyPaths: [{ name: "Invalid path", path: candidate }] }],
        [temp],
        [],
        list,
      ),
      /not a file in the selected ZIP folder/,
    );
  }
});

test("same ZIP selections produce one manifest input and keep unchanged ZIP delivery independent", async (t) => {
  const temp = await mkdtemp(path.join(tmpdir(), "drop-zip-group-"));
  t.after(() => rm(temp, { recursive: true, force: true }));
  const archive = path.join(temp, "Game.zip");
  await writeFile(archive, "ZIP handled by depot fixture");
  let listings = 0;
  const list = async (source: string) => {
    assert.equal(source, archive);
    listings++;
    return ["game/data.bin", "game/info.bin", "unrelated.bin"];
  };
  const first = {
    path: archive,
    name: "Game data",
    kind: "file",
    archiveEntry: "game/data.bin",
  } as const;
  const second = { ...first, name: "Game info", archiveEntry: "game/info.bin" };
  const unchanged = {
    path: archive,
    name: "Original.zip",
    kind: "file",
  } as const;
  const assets = await resolveFilesystemCompanions(
    [first, second, unchanged],
    [temp],
    [],
    list,
  );
  assert.equal(listings, 1);
  assert.equal(assets.length, 2);
  const [group, raw] = assets;
  assert.equal(group!.backend, archive);
  assert.deepEqual(group!.targets, ["game/data.bin", "game/info.bin"]);
  assert.deepEqual(
    group!.copyPaths.map(({ path }) => path),
    group!.targets,
  );
  assert.equal(raw!.backend, temp);
  assert.deepEqual(raw!.targets, ["Game.zip"]);
  const [reordered] = await resolveFilesystemCompanions(
    [second, { ...first, name: "New label" }],
    [temp],
    [],
    list,
  );
  assert.equal(reordered?.key, group!.key);

  const folder = {
    path: archive,
    name: "Folder",
    kind: "folder",
    archiveEntry: "game",
  } as const;
  const [base] = await resolveFilesystemCompanions([folder], [temp], [], list);
  const [overlap] = await resolveFilesystemCompanions(
    [first, folder, second],
    [temp],
    [],
    list,
  );
  assert.equal(overlap?.key, base?.key);
  assert.deepEqual(overlap?.targets, base?.targets);
  assert.deepEqual(overlap?.copyPaths, [
    { path: "data.bin", name: "Game data", kind: "file" },
    { path: "", name: "Folder", kind: "folder" },
    { path: "info.bin", name: "Game info", kind: "file" },
  ]);
});

test("the admin form sends file labels only for opt-in ZIP folder copy paths", () => {
  const draft = {
    path: "/companions/Game.zip",
    kind: "folder",
    name: "",
    archiveEntry: "game",
    zipMode: "folder",
    copyPaths: [{ path: " game/data.bin ", name: " " }],
  } as const;
  const input = filesystemCompanionSelection({
    ...draft,
    copyPaths: [...draft.copyPaths],
  });
  assert.deepEqual(input.copyPaths, [
    { path: "game/data.bin", name: "data.bin" },
  ]);
  assert.equal(
    filesystemCompanionSelection({
      ...draft,
      copyPaths: [...draft.copyPaths],
      zipMode: "keep",
    }).copyPaths,
    undefined,
  );
});
