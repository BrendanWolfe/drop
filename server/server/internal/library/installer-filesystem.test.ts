import assert from "node:assert/strict";
import { mkdir, mkdtemp, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { resolveFilesystemCompanion } from "./installer-filesystem.ts";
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
