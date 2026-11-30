import { createHash } from "node:crypto";
import { lstat, readdir } from "node:fs/promises";
import path from "node:path";
import { installerFileNames } from "./installer-files.ts";
import {
  checkCompanionFileLimit,
  companionFileLimit,
  validateAssetTargets,
} from "./installer-assets.ts";
import { validLibraryInputPath } from "./installer-input-paths.ts";

export function companionName(name: string) {
  if (!name || name.includes("/") || name.trim() !== name)
    throw new Error("Enter one file or folder name for the companion.");
  return installerFileNames([name])[0]!;
}

function within(root: string, candidate: string) {
  const relative = path.relative(root, candidate);
  return (
    relative === "" ||
    (!path.isAbsolute(relative) &&
      relative !== ".." &&
      !relative.startsWith(`..${path.sep}`))
  );
}

async function statWithoutLinks(value: string) {
  if (
    !path.isAbsolute(value) ||
    path.resolve(value) !== value ||
    /[\\\p{Cc}]/u.test(value)
  )
    throw new Error("Use a normalized absolute server path.");
  const { root } = path.parse(value);
  let current = root;
  let info = await lstat(root, { bigint: true });
  for (const part of value.slice(root.length).split(path.sep).filter(Boolean)) {
    current = path.join(current, part);
    info = await lstat(current, { bigint: true });
    if (info.isSymbolicLink() || (!info.isFile() && !info.isDirectory()))
      throw new Error(
        "Companion paths cannot contain symbolic links or special files.",
      );
  }
  return info;
}

export function configuredCompanionRoots() {
  return (process.env.DROP_INSTALLER_COMPANION_ROOTS ?? "")
    .split(path.delimiter)
    .filter(Boolean);
}

export async function filesystemCompanionSource(
  source: string,
  kind: string,
  roots: string[],
  libraryRoots: string[],
  archiveEntry?: string | null,
) {
  if (!path.isAbsolute(source) || path.resolve(source) !== source)
    throw new Error("Use a normalized absolute server path.");
  if (
    libraryRoots.some(
      (root) =>
        within(root, source) || (kind === "folder" && within(source, root)),
    )
  )
    throw new Error(
      "Choose a library companion for content inside a game library.",
    );
  if (
    !roots.some(
      (root) =>
        path.isAbsolute(root) &&
        path.resolve(root) === root &&
        within(root, source),
    )
  )
    throw new Error("Choose a path under DROP_INSTALLER_COMPANION_ROOTS.");
  const info = await statWithoutLinks(source);
  const zip =
    (archiveEntry || kind === "folder") &&
    info.isFile() &&
    /\.zip$/iu.test(source);
  if (
    (archiveEntry && (!zip || !validLibraryInputPath(archiveEntry))) ||
    (kind === "file"
      ? !info.isFile()
      : kind !== "folder" || (!zip && !info.isDirectory()))
  )
    throw new Error("Choose a regular file, directory, or ZIP folder.");
  return {
    info,
    zip,
    backend: !zip && kind === "file" ? path.dirname(source) : source,
  };
}

export async function resolveFilesystemCompanion(
  selection: FilesystemCompanionSelection,
  roots: string[],
  libraryRoots: string[],
  listZip: (source: string) => Promise<string[]>,
) {
  const { path: source, kind, archiveEntry } = selection;
  const maxFiles = companionFileLimit();
  const name = companionName(selection.name);
  const { zip, backend, info } = await filesystemCompanionSource(
    source,
    kind,
    roots,
    libraryRoots,
    archiveEntry,
  );
  if (selection.copyPaths?.length && (!zip || kind !== "folder"))
    throw new Error("Copy paths require an extracted ZIP folder.");
  const hash = createHash("sha256");
  function stamp(relative: string, stat: typeof info) {
    hash.update(
      JSON.stringify([
        relative,
        `${stat.dev}`,
        `${stat.ino}`,
        `${stat.size}`,
        `${stat.mtimeNs}`,
        `${stat.ctimeNs}`,
      ]),
    );
  }
  hash.update(JSON.stringify([source, kind, archiveEntry || null]));
  stamp("", info);
  const targets: string[] = [];
  if (zip) {
    for (const entry of await listZip(source)) {
      const name = entry.replace(/^\.\//u, "");
      if (
        !archiveEntry ||
        (kind === "file"
          ? name === archiveEntry
          : name.startsWith(`${archiveEntry}/`))
      )
        targets.push(entry);
    }
  } else if (kind === "file") targets.push(path.basename(source));
  else {
    async function walk(directory: string) {
      const entries = await readdir(path.join(source, directory));
      for (const entry of entries.sort()) {
        const relative = directory ? `${directory}/${entry}` : entry;
        const stat = await lstat(path.join(source, relative), { bigint: true });
        if (stat.isDirectory()) await walk(relative);
        else if (stat.isFile()) {
          stamp(relative, stat);
          targets.push(relative);
        } else
          throw new Error(
            "Companion folders cannot contain symbolic links or special files.",
          );
        checkCompanionFileLimit(targets.length, maxFiles);
      }
    }
    await walk("");
  }
  validateAssetTargets(targets, maxFiles);
  const copyPaths: CopyPath[] = [];
  if (selection.copyPaths?.length) {
    const entries = new Set(targets.map(zipEntryName));
    const seen = new Set<string>();
    for (const { path, name } of selection.copyPaths) {
      const label = companionName(name);
      if (!validLibraryInputPath(path) || !entries.has(path))
        throw new Error(
          `Copy path is not a file in the selected ZIP folder: ${path}`,
        );
      if (seen.has(path))
        throw new Error("Choose each ZIP copy path only once.");
      seen.add(path);
      copyPaths.push({
        path: trimZipRoot(path, archiveEntry),
        name: label,
        kind: "file",
      });
    }
  }
  return {
    source,
    backend,
    kind,
    name,
    targets,
    archiveEntry: archiveEntry || undefined,
    key: hash.digest("hex"),
    zip: Boolean(zip),
    copyPaths,
  };
}

type FilesystemCompanionSelection = {
  path: string;
  kind: "file" | "folder";
  name: string;
  archiveEntry?: string;
  copyPaths?: { path: string; name: string }[];
};

type CopyPath = { path: string; name: string; kind: "file" | "folder" };
type Resolved = Awaited<ReturnType<typeof resolveFilesystemCompanion>>;

function zipEntryName(raw: string) {
  return raw.replace(/^\.\//u, "");
}

function trimZipRoot(entry: string, root?: string) {
  return root ? (entry === root ? "" : entry.slice(root.length + 1)) : entry;
}

/** Group extracted ZIP selections before a manifest is generated. Labels do not affect payload identity. */
export async function resolveFilesystemCompanions(
  selections: FilesystemCompanionSelection[],
  roots: string[],
  libraryRoots: string[],
  listZip: (source: string) => Promise<string[]>,
  libraryNames: string[] = [],
) {
  const listings = new Map<string, Promise<string[]>>();
  const resolved = await Promise.all(
    selections.map((selection) =>
      resolveFilesystemCompanion(selection, roots, libraryRoots, (source) => {
        const listing = listings.get(source) ?? listZip(source);
        listings.set(source, listing);
        return listing;
      }),
    ),
  );
  const seen = new Set<string>();
  const groups = new Map<string, Resolved[]>();
  for (const [index, item] of resolved.entries()) {
    const identity = JSON.stringify([
      item.source,
      item.kind,
      item.archiveEntry,
    ]);
    if (seen.has(identity))
      throw new Error("Choose distinct companion selections.");
    seen.add(identity);
    const groupKey = item.zip ? `ZIP:${item.source}` : `item:${index}`;
    const group = groups.get(groupKey) ?? [];
    group.push(item);
    groups.set(groupKey, group);
  }
  const assets = [...groups.values()].map((group) => {
    const primary = group[0]!;
    if (group.length === 1) return primary;
    const targets = [...new Set(group.flatMap((item) => item.targets))].sort();
    validateAssetTargets(targets);
    // Keep existing storage identity when a selected folder already contains
    // the other selections. Otherwise retain the selected paths under one root.
    const coveringFolder = group.find(
      (item) =>
        item.kind === "folder" &&
        item.targets.length === targets.length &&
        group.every(
          (other) =>
            !item.archiveEntry ||
            other.archiveEntry === item.archiveEntry ||
            other.archiveEntry?.startsWith(`${item.archiveEntry}/`),
        ),
    );
    const root = coveringFolder?.archiveEntry;
    const name =
      coveringFolder?.name ??
      companionName(path.basename(primary.source).replace(/\.zip$/iu, ""));
    const key =
      coveringFolder?.key ??
      createHash("sha256")
        .update(
          JSON.stringify([
            "zip-selection-union-v1",
            group.map((item) => item.key).sort(),
          ]),
        )
        .digest("hex");

    const copyPaths = group.flatMap((item): CopyPath[] =>
      item.copyPaths.length
        ? item.copyPaths.map((copy) => ({
            ...copy,
            path: trimZipRoot(
              [item.archiveEntry, copy.path].filter(Boolean).join("/"),
              root,
            ),
          }))
        : [
            {
              path: trimZipRoot(item.archiveEntry ?? "", root),
              name: item.name,
              kind: item.kind,
            },
          ],
    );
    return {
      ...primary,
      name,
      kind: "folder" as const,
      archiveEntry: root,
      key,
      targets,
      copyPaths,
    };
  });
  const names = [
    ...assets.flatMap((item) =>
      item.copyPaths.length
        ? item.copyPaths.map(({ name }) => name)
        : [item.name],
    ),
    ...libraryNames,
  ];
  if (new Set(names.map((name) => name.toLowerCase())).size !== names.length)
    throw new Error("Choose distinct companion names.");
  if (names.length > 24)
    throw new Error("Choose at most 24 companion files or folders.");
  return assets;
}
