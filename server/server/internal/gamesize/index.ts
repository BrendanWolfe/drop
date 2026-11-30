import cacheHandler from "../cache/index.ts";
import prisma from "../db/database.ts";
import { sum } from "../../../utils/array.ts";
import { createDownloadManifestDetails } from "../library/manifest/index.ts";
import { castManifest } from "../library/manifest/utils.ts";
import type { LibraryInput } from "../library/installer-input-paths.ts";
import { archiveCompanionSize, pinnedCompanionSize } from "./companion-size.ts";

export type GameVersionSize = {
  versionId: string;
  installSize: number;
  downloadSize: number;
};

export type GameSizeBreakdown = {
  diskSize: number;
  versions: Array<GameVersionSize & { diskSize: number; name: string }>;
};

class GameSizeManager {
  private gameVersionsSizesCache =
    cacheHandler.createCache<GameVersionSize>("versionSizes");
  private gameBreakdownCache =
    cacheHandler.createCache<GameSizeBreakdown>("gameBreakdown");
  private storeVersionSizesCache =
    cacheHandler.createCache<GameVersionSize>("storeVersionSizes");

  private gameVersionSizeCacheKey(versionId: string, previousId?: string) {
    return `${versionId}${previousId ? `-from-${previousId}` : ""}`;
  }

  /***
   * Gets the size of the game to the user:
   * - installSize: size on disk after install
   * - downloadSize: how many bytes are downloaded (but not necessarily stored)
   */
  async getVersionSize(
    versionId: string,
    previousId?: string,
  ): Promise<GameVersionSize | null> {
    const key = this.gameVersionSizeCacheKey(versionId, previousId);
    if (await this.gameVersionsSizesCache.has(key))
      return await this.gameVersionsSizesCache.get(key);
    try {
      // Full versions contain every file exactly once, so both sizes are already
      // stored in the manifest. Avoid constructing/caching a per-file download
      // manifest just to display sizes, especially for very large versions.
      if (!previousId) {
        const version = await prisma.gameVersion.findUnique({
          where: { versionId },
          select: { delta: true, dropletManifest: true },
        });
        if (!version) return null;
        if (!version.delta) {
          const manifest = castManifest(version.dropletManifest);
          const size = manifest.size;
          const result = {
            versionId,
            installSize: manifest.archive?.install_size ?? size,
            downloadSize: size,
          };
          await this.gameVersionsSizesCache.set(key, result);
          return result;
        }
      }

      const { downloadSize, installSize } = await createDownloadManifestDetails(
        versionId,
        previousId,
      );
      const result = {
        downloadSize,
        installSize,
        versionId,
      } satisfies GameVersionSize;
      await this.gameVersionsSizesCache.set(key, result);
      return result;
    } catch {
      return null;
    }
  }

  /** Fresh-install estimate for the store; do not change Desktop's per-payload size. */
  async getStoreVersionSize(
    versionId: string,
    installer: boolean,
  ): Promise<GameVersionSize | null> {
    if (!installer) return this.getVersionSize(versionId);
    const key = `store-${versionId}`;
    const cached = await this.storeVersionSizesCache.get(key);
    if (cached) return cached;
    try {
      const [base, version] = await Promise.all([
        this.getVersionSize(versionId),
        prisma.gameVersion.findUnique({
          where: { versionId },
          select: {
            installerLibraryInputs: true,
            installerAssets: {
              select: {
                id: true,
                filesystemKey: true,
                targetPath: true,
                manifest: true,
              },
            },
          },
        }),
      ]);
      if (!base || !version) return null;
      const result = { ...base };
      const assets = new Set<string>();
      for (const asset of version.installerAssets) {
        const key = asset.filesystemKey
          ? JSON.stringify([asset.filesystemKey, asset.targetPath])
          : asset.id;
        if (assets.has(key)) continue;
        assets.add(key);
        const manifest = castManifest(asset.manifest);
        result.installSize += manifest.archive?.install_size ?? manifest.size;
        result.downloadSize += manifest.size;
      }

      const bySource = new Map<string, LibraryInput[]>();
      const inputs = (version.installerLibraryInputs ?? []) as LibraryInput[];
      for (const input of inputs) {
        const group = bySource.get(input.versionId) ?? [];
        group.push(input);
        bySource.set(input.versionId, group);
      }
      const sizes = await Promise.all(
        [...bySource].map(async ([pinnedId, inputs]) => {
          const source = await prisma.gameVersion.findUnique({
            where: {
              versionId: pinnedId,
              gameId: inputs[0]!.gameId,
              onlySetup: false,
            },
            select: { companionArchiveManifest: true, fileList: true },
          });
          if (!source) return null;
          if (source.companionArchiveManifest)
            return archiveCompanionSize(
              castManifest(source.companionArchiveManifest),
              inputs,
            );
          // A store request must not trigger an archive scan. The import normally
          // prepares this index before publishing the installer version.
          if (
            source.fileList.length === 1 &&
            source.fileList[0] === ".drop-archive"
          )
            return null;
          const detail = await createDownloadManifestDetails(pinnedId);
          return pinnedCompanionSize(
            detail.manifests,
            (name) =>
              Object.hasOwn(detail.fileList, name)
                ? detail.fileList[name]
                : undefined,
            inputs,
          );
        }),
      );
      for (const size of sizes) {
        if (!size) return null;
        result.installSize += size.installSize;
        result.downloadSize += size.downloadSize;
      }
      await this.storeVersionSizesCache.set(key, result);
      return result;
    } catch {
      return null;
    }
  }

  /***
   * Get the size of the game on disk
   */
  async getVersionDiskSize(versionId: string): Promise<number | null> {
    const version = await prisma.gameVersion.findUnique({
      where: {
        versionId,
      },
      select: {
        dropletManifest: true,
      },
    });
    if (!version) return null;
    return castManifest(version.dropletManifest).size;
  }

  /**
   * Calculate the total disk usage of a game
   * @param gameId Game ID to calculate
   * @returns Total **disk** size of the game
   */
  async getGameDiskSize(gameId: string): Promise<number> {
    const versions = await prisma.gameVersion.findMany({
      where: { gameId },
      select: {
        versionId: true,
      },
    });
    const sizes = await Promise.all(
      versions.map((version) => this.getVersionDiskSize(version.versionId)),
    );
    return sum(sizes.filter((v) => v !== null));
  }

  async getGameBreakdown(gameId: string): Promise<GameSizeBreakdown | null> {
    const versions = await prisma.gameVersion.findMany({
      where: { gameId },
      orderBy: { versionIndex: "desc" },
      select: { versionId: true, displayName: true, versionPath: true },
    });
    if (!versions) return null;

    const breakdownKey = `${gameId} ${versions.map((v) => v.versionId).join(" ")}`;

    if (await this.gameBreakdownCache.has(breakdownKey))
      return (await this.gameBreakdownCache.get(breakdownKey))!;

    let diskSize = 0;
    const versionInformation = [];
    for (const version of versions) {
      const size = (await this.getVersionSize(version.versionId))!;
      const vDiskSize = (await this.getVersionDiskSize(version.versionId))!;
      diskSize += vDiskSize;
      versionInformation.push({
        ...size,
        diskSize: vDiskSize,
        name: (version.displayName ?? version.versionPath)!,
      });
    }
    const result = {
      diskSize,
      versions: versionInformation,
    };
    await this.gameBreakdownCache.set(breakdownKey, result);
    return result;
  }
}

export const gameSizeManager = new GameSizeManager();
export default gameSizeManager;
