export type FilesystemCompanionDraft = {
  path: string;
  kind: "file" | "folder";
  name: string;
  archiveEntry: string;
  zipMode: "keep" | "file" | "folder";
  copyPaths?: { path: string; name: string }[];
};

export function isCompanionZip(path: string) {
  return /\.zip\/*$/iu.test(path.trim());
}

function withoutTrailingSlash(path: string) {
  return path.replace(/\/+$/u, "") || path;
}

export function filesystemCompanionSelection(draft: FilesystemCompanionDraft) {
  const path = withoutTrailingSlash(draft.path.trim());
  const zip = isCompanionZip(path);
  const keepZip = zip && draft.zipMode === "keep";
  const kind = zip
    ? draft.zipMode === "folder"
      ? "folder"
      : "file"
    : draft.kind;
  const entry = zip && !keepZip ? draft.archiveEntry.trim() : "";
  const archiveEntry =
    draft.zipMode === "folder" && kind === "folder"
      ? withoutTrailingSlash(entry)
      : entry;
  const filename = (archiveEntry || path).split("/").at(-1) ?? "";
  let name =
    draft.name.trim() ||
    (zip && !keepZip && !archiveEntry
      ? filename.replace(/\.zip$/iu, "")
      : filename);
  if (keepZip && name && !/\.zip$/iu.test(name)) name += ".zip";
  const copyPaths =
    zip && draft.zipMode === "folder"
      ? draft.copyPaths?.map((entry) => {
          const path = entry.path.trim();
          return {
            path,
            name: entry.name.trim() || path.split("/").at(-1) || "",
          };
        })
      : undefined;
  return {
    path,
    kind,
    name,
    archiveEntry: archiveEntry || undefined,
    ...(copyPaths?.length ? { copyPaths } : {}),
  };
}
