import aclManager from "~/server/internal/acls";
import prisma from "~/server/internal/db/database";
import {
  featuredGameSelect,
  featuredGamesOrder,
  featuredGamesWhere,
} from "~/server/internal/store/featured";

export default defineEventHandler(async (event) => {
  if (!(await aclManager.allowSystemACL(event, ["library:read"])))
    throw createError({ statusCode: 403 });

  return prisma.game.findMany({
    where: featuredGamesWhere,
    orderBy: featuredGamesOrder,
    select: featuredGameSelect,
  });
});
