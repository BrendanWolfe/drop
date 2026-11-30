import prisma from "~/server/internal/db/database";
import { downloadTitleLookup } from "./titles";

export function resolveDownloadTitles(
  entries: Parameters<typeof downloadTitleLookup>[0],
) {
  return downloadTitleLookup(
    entries,
    (ids) =>
      prisma.game.findMany({
        where: { id: { in: ids } },
        select: { id: true, mName: true },
      }),
    (ids) =>
      prisma.installerAsset.findMany({
        where: { id: { in: ids } },
        select: {
          id: true,
          name: true,
          version: { select: { game: { select: { id: true, mName: true } } } },
        },
      }),
  );
}
