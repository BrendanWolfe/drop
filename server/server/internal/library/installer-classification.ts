import { type } from "arktype";
import type { Prisma } from "~/prisma/client/client";
import { consoleTypeIdSchema } from "./console-types.ts";

export const InstallerClassification = type({
  installerKind: "'Installer' | 'Recomp'",
  recompConsoleTypeId: consoleTypeIdSchema.optional(),
}).narrow(
  ({ installerKind, recompConsoleTypeId }, ctx) =>
    installerKind === "Recomp" ||
    !recompConsoleTypeId ||
    ctx.reject({ expected: "an original console only for a game recomp" }),
);

// Older packages used a bundle ID without setting locateAfterSetup.
export const installerVersionWhere = {
  OR: [{ locateAfterSetup: true }, { installerBundleId: { not: null } }],
} satisfies Prisma.GameVersionWhereInput;

export const recompVersionWhere = {
  ...installerVersionWhere,
  installerKind: "Recomp",
} satisfies Prisma.GameVersionWhereInput;
