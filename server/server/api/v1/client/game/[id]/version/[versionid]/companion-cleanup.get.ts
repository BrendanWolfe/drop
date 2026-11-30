import { defineClientEventHandler } from "~/server/internal/clients/event-handler";
import prisma from "~/server/internal/db/database";

export default defineClientEventHandler(async (event) => {
  const version = await prisma.gameVersion.findUnique({
    where: {
      gameId: getRouterParam(event, "id")!,
      versionId: getRouterParam(event, "versionid")!,
    },
    select: {
      locateAfterSetup: true,
      installerBundleId: true,
      autoDeleteInstallerCompanions: true,
    },
  });
  setHeader(event, "Cache-Control", "no-store");
  return {
    enabled:
      !!version?.autoDeleteInstallerCompanions &&
      (version.locateAfterSetup || !!version.installerBundleId),
  };
});
