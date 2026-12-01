import { readDropValidatedBody, throwingArktype } from "~/server/arktype";
import aclManager from "~/server/internal/acls";
import prisma from "~/server/internal/db/database";
import {
  InstallerClassification,
  installerVersionWhere,
} from "~/server/internal/library/installer-classification";

const Body = InstallerClassification.configure(throwingArktype);

export default defineEventHandler(async (event) => {
  if (!(await aclManager.allowSystemACL(event, ["game:update"])))
    throw createError({ statusCode: 403 });
  const { installerKind, recompConsoleTypeId = null } =
    await readDropValidatedBody(event, Body);
  const recompConsoleType = recompConsoleTypeId
    ? await prisma.consoleType.findUnique({
        where: { id: recompConsoleTypeId },
        select: { id: true, name: true },
      })
    : null;
  if (recompConsoleTypeId && !recompConsoleType)
    throw createError({
      statusCode: 400,
      message: "Original console not found.",
    });

  const { count } = await prisma.gameVersion.updateMany({
    where: {
      gameId: getRouterParam(event, "id")!,
      versionId: getRouterParam(event, "versionid")!,
      game: { type: "Game" },
      ...installerVersionWhere,
    },
    data: { installerKind, recompConsoleTypeId },
  });
  if (!count)
    throw createError({
      statusCode: 404,
      message: "Installer version not found.",
    });
  return { installerKind, recompConsoleTypeId, recompConsoleType };
});
