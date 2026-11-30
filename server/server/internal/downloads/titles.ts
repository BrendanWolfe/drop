import { installerAssetPrefix } from "../library/installer-asset-id.ts";

type ReportedDownload = { gameId: string; versionId: string };
type GameTitle = { id: string; mName: string };
type AssetTitle = { id: string; name: string; version: { game: GameTitle } };

export function displayDownloadVersion(versionId: string) {
  return versionId.startsWith(installerAssetPrefix) ? "" : versionId;
}

/** Never take names or paths from the reporting client. Match each asset to its owning game. */
export async function downloadTitleLookup(
  entries: ReportedDownload[],
  loadGames: (ids: string[]) => Promise<GameTitle[]>,
  loadAssets: (ids: string[]) => Promise<AssetTitle[]>,
) {
  const gameIds = new Set<string>();
  const assetIds = new Set<string>();
  for (const entry of entries) {
    if (entry.versionId.startsWith(installerAssetPrefix)) {
      assetIds.add(entry.versionId);
    } else {
      gameIds.add(entry.gameId);
    }
  }
  const [games, assets] = await Promise.all([
    gameIds.size ? loadGames([...gameIds]) : [],
    assetIds.size ? loadAssets([...assetIds]) : [],
  ]);
  const gameTitles = new Map(games.map((game) => [game.id, game.mName]));
  const assetTitles = new Map(assets.map((asset) => [asset.id, asset]));
  return (entry: ReportedDownload) => {
    if (!entry.versionId.startsWith(installerAssetPrefix))
      return gameTitles.get(entry.gameId);
    const asset = assetTitles.get(entry.versionId);
    if (asset?.version.game.id !== entry.gameId) return undefined;
    return `${asset.name} (installer companion for ${asset.version.game.mName})`;
  };
}
