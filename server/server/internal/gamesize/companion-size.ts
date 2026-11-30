import type { LibraryInput } from "../library/installer-input-paths.ts";
import type { DownloadManifestDetails } from "../library/manifest/index.ts";
import type { DropletManifest } from "../library/manifest/utils.ts";

/** Count the same file ranges and required chunks as a fresh Desktop download. */
export function pinnedCompanionSize(
  manifests: DownloadManifestDetails["manifests"],
  ownerOf: (file: string) => string | undefined,
  inputs: LibraryInput[],
) {
  const matched = new Set<LibraryInput>();
  let installSize = 0;
  let downloadSize = 0;
  for (const [version, manifest] of Object.entries(manifests)) {
    for (const chunk of Object.values(manifest.chunks)) {
      let needed = false;
      let bytes = 0;
      for (const file of chunk.files) {
        bytes += file.length;
        if (ownerOf(file.filename) !== version) continue;
        const name = file.filename.replace(/^\.\//u, "");
        let selected = false;
        for (const input of inputs) {
          if (
            input.kind === "file"
              ? name === input.path
              : !input.path || name.startsWith(`${input.path}/`)
          ) {
            matched.add(input);
            selected = true;
          }
        }
        if (selected) {
          needed = true;
          installSize += file.length;
        }
      }
      if (needed) downloadSize += bytes;
    }
  }
  return matched.size === inputs.length ? { installSize, downloadSize } : null;
}

export function archiveCompanionSize(
  manifest: DropletManifest,
  inputs: LibraryInput[],
) {
  return manifest.version === "2"
    ? pinnedCompanionSize({ source: manifest }, () => "source", inputs)
    : null;
}
