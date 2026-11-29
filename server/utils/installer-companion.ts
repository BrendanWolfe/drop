export type FilesystemCompanionDraft = {
  path: string;
  kind: "file" | "folder";
  name: string;
  archiveEntry: string;
  zipMode: "keep" | "file" | "folder";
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
  return { path, kind, name, archiveEntry: archiveEntry || undefined };
}
