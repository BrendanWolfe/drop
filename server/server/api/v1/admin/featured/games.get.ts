import { ArkErrors, type } from "arktype";
import aclManager from "~/server/internal/acls";
import prisma from "~/server/internal/db/database";
import { featuredGameSelect } from "~/server/internal/store/featured";
import {
  getNameFilter,
  nameSearchSchema,
} from "~/server/internal/store/filters";

const querySchema = type({
  q: nameSearchSchema.optional(),
  skip: type("string.integer.parse").to("0 <= number <= 2147483647").optional(),
});
const pageSize = 8;

export default defineEventHandler(async (event) => {
  if (!(await aclManager.allowSystemACL(event, ["library:read"])))
    throw createError({ statusCode: 403 });

  const query = querySchema(getQuery(event));
  if (query instanceof ArkErrors)
    throw createError({ statusCode: 400, message: query.summary });

  const skip = query.skip ?? 0;
  const games = await prisma.game.findMany({
    where: { type: "Game", ...getNameFilter(query.q) },
    select: featuredGameSelect,
    orderBy: [{ mName: "asc" }, { id: "asc" }],
    skip,
    take: pageSize + 1,
  });

  return {
    games: games.slice(0, pageSize),
    page: Math.floor(skip / pageSize) + 1,
    previousSkip: skip > 0 ? Math.max(0, skip - pageSize) : null,
    nextSkip: games.length > pageSize ? skip + pageSize : null,
  };
});
