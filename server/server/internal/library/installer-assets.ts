import { readdir } from "node:fs/promises";
import path from "node:path";
import { installerFileNames, libraryEntry } from "./installer-files.ts";
import {
  listInputDirectory,
  validLibraryInputPath,
} from "./installer-input-paths.ts";
import { castManifest, type DropletManifest } from "./manifest/utils.ts";
import type { DownloadManifestDetails } from "./manifest";

export type InstallerAssetSelection = {
  source: string;
  kind: "file" | "folder";
  archiveEntry?: string;
};
export { installerAssetPrefix } from "./installer-asset-id.ts";
const defaultMaxFiles = 100_000;

export function companionFileLimit(
  value = process.env.DROP_INSTALLER_ASSET_MAX_FILES,
) {
  if (value === undefined || value === "") return defaultMaxFiles;
  const count = Number(value);
  if (!/^\d+$/u.test(value) || !Number.isSafeInteger(count) || count < 1)
    throw new Error(
      "DROP_INSTALLER_ASSET_MAX_FILES must be a positive integer.",
    );
  return count;
}

export function checkCompanionFileLimit(count: number, limit: number) {
  if (count > limit)
    throw new Error(
      `Companion contains at least ${count} files; the server limit is ${limit} (DROP_INSTALLER_ASSET_MAX_FILES).`,
    );
}

function safePath(name: string) {
  if (!validLibraryInputPath(name)) throw new Error("Invalid companion path.");
  for (const part of name.split("/")) installerFileNames([part]);
  return name;
}

function zipPath(name: string) {
  return name.replace(/^\.\//u, "");
}

export async function browseInstallerZip(
  base: string,
  archive: string,
  directory: string,
  list: (source: string) => Promise<string[]>,
) {
  const { resolved, stat } = await libraryEntry(base, archive);
  if (!stat.isFile() || !/\.zip$/iu.test(archive))
    throw new Error("Choose a ZIP file.");
  if (directory) safePath(directory);
  const names = (await list(resolved)).map(zipPath).filter((name) => {
    try {
      safePath(name);
      return true;
    } catch {
      return false;
    }
  });
  return listInputDirectory(new Set(names), directory).map(
    ({ name, kind }) => ({ name, directory: kind === "folder", zip: false }),
  );
}

export async function resolveInstallerAsset(
  base: string,
  selection: InstallerAssetSelection,
  list: (source: string) => Promise<string[]>,
) {
  const maxFiles = companionFileLimit();
  const { resolved, stat } = await libraryEntry(base, selection.source);
  const isFolder = selection.kind === "folder";
  let sourcePath: string;
  let source: string;
  let targets: string[];
  let targetPath: string;
  if (selection.archiveEntry !== undefined) {
    if (!stat.isFile() || !/\.zip$/iu.test(selection.source))
      throw new Error("Choose a ZIP file.");
    targetPath = safePath(selection.archiveEntry);
    source = resolved;
    sourcePath = selection.source;
    targets = (await list(source)).filter((raw) => {
      const name = zipPath(raw);
      return isFolder ? name.startsWith(`${targetPath}/`) : name === targetPath;
    });
  } else {
    if (isFolder ? !stat.isDirectory() : !stat.isFile())
      throw new Error("Choose a regular companion file or folder.");
    targetPath = safePath(path.posix.basename(selection.source));
    source = path.dirname(resolved);
    sourcePath = path.posix.dirname(selection.source);
    if (sourcePath === ".") sourcePath = "";
    targets = [];
    async function walk(directory: string) {
      for (const file of await readdir(path.join(source, directory), {
        withFileTypes: true,
      })) {
        if (file.name.startsWith(".")) continue;
        const relative = `${directory}/${file.name}`;
        safePath(relative);
        if (file.isDirectory()) await walk(relative);
        else if (file.isFile()) targets.push(relative);
        else
          throw new Error(
            "Companion folders cannot contain symbolic links or special files.",
          );
        checkCompanionFileLimit(targets.length, maxFiles);
      }
    }
    if (isFolder) await walk(targetPath);
    else targets.push(targetPath);
  }
  validateAssetTargets(targets, maxFiles);
  return {
    source,
    sourcePath,
    targetPath,
    targets,
    name: path.posix.basename(targetPath),
  };
}

export function validateAssetTargets(
  targets: string[],
  maxFiles = companionFileLimit(),
) {
  if (!targets.length)
    throw new Error("No files found in the selected companion.");
  checkCompanionFileLimit(targets.length, maxFiles);
  const seen = new Map<string, { name: string; directory: boolean }>();
  for (const raw of targets) {
    const name = safePath(zipPath(raw));
    const parts = name.split("/");
    let prefix = "";
    for (const [index, part] of parts.entries()) {
      prefix = prefix ? `${prefix}/${part}` : part;
      const key = prefix.toLowerCase();
      const directory = index < parts.length - 1;
      const existing = seen.get(key);
      if (existing) {
        if (existing.directory !== directory)
          throw new Error("A companion file and folder share a name.");
        if (!directory)
          throw new Error("The companion contains duplicate file names.");
        if (existing.name !== prefix)
          throw new Error("Companion folder names differ only by case.");
      } else {
        seen.set(key, { name: prefix, directory });
      }
    }
  }
}

export function validateAssetManifest(
  raw: Parameters<typeof castManifest>[0],
  targets: string[],
) {
  const manifest = castManifest(raw);
  const indexed = new Set(
    Object.values(manifest.chunks).flatMap((chunk) =>
      chunk.files.map((file) => file.filename),
    ),
  );
  if (
    manifest.version !== "2" ||
    indexed.size !== targets.length ||
    targets.some((name) => !indexed.has(name))
  )
    throw new Error(
      "The depot did not index exactly the selected files. Update Torrential and retry.",
    );
  return manifest;
}

export function installerAssetDownload(
  id: string,
  manifest: DropletManifest,
  destination?: { kind: string; target: string; archiveEntry?: string | null },
): DownloadManifestDetails {
  const files: Array<[string, string]> = [];
  const chunks = Object.fromEntries(
    Object.entries(manifest.chunks).map(([idKey, chunk]) => [
      idKey,
      {
        ...chunk,
        files: chunk.files.map((file) => {
          const raw = zipPath(file.filename);
          const filename = destination
            ? destination.kind === "file"
              ? destination.target
              : `${destination.target}/${destination.archiveEntry ? raw.slice(destination.archiveEntry.length + 1) : raw}`
            : raw;
          files.push([filename, id]);
          return { ...file, filename };
        }),
      },
    ]),
  );
  return {
    manifests: { [id]: { ...manifest, chunks } },
    fileList: Object.fromEntries(files),
    installSize: manifest.size,
    downloadSize: manifest.size,
  };
}
