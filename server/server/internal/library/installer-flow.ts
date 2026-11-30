import { type } from "arktype";

export const InstallerFlow = type({
  "launchPath?": "string <= 1024 | null",
  "autoDeleteCompanions?": "boolean",
  libraryInputs: type({
    gameId: "string.uuid",
    versionId: "string.uuid",
    kind: "'file' | 'folder'",
    path: "string <= 1024",
    name: "string <= 240",
  })
    .array()
    .atMostLength(24)
    .default(() => []),
  filesystemInputs: type({
    path: "string <= 4096",
    kind: "'file' | 'folder'",
    name: "string <= 240",
    "archiveEntry?": "string <= 1024",
    "copyPaths?": type({
      path: "0 < string <= 1024",
      name: "0 < string <= 240",
    })
      .array()
      .atMostLength(24),
  })
    .array()
    .atMostLength(24)
    .default(() => []),
});
