import { type } from "arktype";
import aclManager from "~/server/internal/acls";
import { readDropValidatedBody, throwingArktype } from "~/server/arktype";
import prisma from "~/server/internal/db/database";

const Body = type({ enabled: "boolean" }).configure(throwingArktype);

export default defineEventHandler(async (event) => {
  if (!(await aclManager.allowSystemACL(event, ["game:update"])))
    throw createError({ statusCode: 403 });
  const { enabled } = await readDropValidatedBody(event, Body);
  const { count } = await prisma.gameVersion.updateMany({
    where: {
      gameId: getRouterParam(event, "id")!,
      versionId: getRouterParam(event, "versionid")!,
      OR: [{ locateAfterSetup: true }, { installerBundleId: { not: null } }],
    },
    data: { autoDeleteInstallerCompanions: enabled },
  });
  if (!count)
    throw createError({
      statusCode: 404,
      message: "Installer version not found.",
    });
  return { enabled };
});
