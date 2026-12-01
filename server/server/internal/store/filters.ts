import { type } from "arktype";
import type { Prisma } from "~/prisma/client/client";
import {
  installerVersionWhere,
  recompVersionWhere,
} from "../library/installer-classification.ts";

export const emulationFilterSchema = type(
  "'true' | 'false' | 'true,false' | 'false,true'",
);

const gameTypeOption = type("'emulated' | 'native' | 'installer' | 'recomp'");
export const gameTypeFilterSchema = type("0 < string <= 32").narrow((value) => {
  const types = value.split(",");
  return (
    new Set(types).size === types.length &&
    types.every((option) => gameTypeOption.allows(option))
  );
});

export const nameSearchSchema = type("string <= 200");
const consoleIdSchema = type("string.uuid");
export const consoleFilterSchema = type("0 < string <= 3699").narrow(
  (value) => {
    const ids = value.split(",");
    return ids.length <= 100 && ids.every((id) => consoleIdSchema.allows(id));
  },
);

export function combineStoreFilters(
  ...filters: Array<Prisma.GameWhereInput | undefined>
): Prisma.GameWhereInput {
  // Keep each restriction separate: platform, company and console filters use OR,
  // while age restrictions use AND. Spreading them would overwrite restrictions.
  return {
    type: "Game",
    AND: filters.filter((filter) => filter !== undefined),
  };
}

export function getNameFilter(
  value: string | undefined,
): Prisma.GameWhereInput {
  const name = value?.trim();
  if (!name) return {};
  // Prisma's contains uses LIKE: treat wildcard characters as literal title text.
  return {
    mName: {
      contains: name.replace(/[\\%_]/g, "\\$&"),
      mode: "insensitive",
    },
  };
}

export function getEmulationFilter(
  value: typeof emulationFilterSchema.infer | undefined,
  consoles?: string,
): Prisma.GameWhereInput {
  if (value === "false") return { isEmulated: false };
  const ids = [...new Set(consoles?.split(",").filter(Boolean))];
  if (ids.length) {
    const emulated = { isEmulated: true, consoleTypeId: { in: ids } };
    return value?.includes("false")
      ? { OR: [{ isEmulated: false }, emulated] }
      : emulated;
  }
  if (value === "true") return { isEmulated: true };
  return {};
}

export function getGameTypeFilter(
  value: string,
  consoles?: string,
  recompConsoles?: string,
): Prisma.GameWhereInput {
  const selected = new Set(value.split(","));
  const installer = selected.has("installer");
  const recomp = selected.has("recomp");
  if (selected.size === 4 && !consoles && !recompConsoles) return {};

  // A title can mix ordinary builds and setup versions. Match each selected
  // type independently, without making a recomp count as a regular installer.
  const ordinary = {
    OR: [
      { versions: { none: {} } },
      { versions: { some: { NOT: installerVersionWhere } } },
    ],
  } satisfies Prisma.GameWhereInput;
  const filters: Prisma.GameWhereInput[] = [];
  if (selected.has("emulated"))
    filters.push({ ...ordinary, ...getEmulationFilter("true", consoles) });
  if (selected.has("native")) filters.push({ ...ordinary, isEmulated: false });
  if (installer)
    filters.push({
      versions: {
        some: { ...installerVersionWhere, installerKind: "Installer" },
      },
    });
  if (recomp) {
    const ids = [...new Set(recompConsoles?.split(",").filter(Boolean))];
    filters.push({
      versions: {
        some: {
          ...recompVersionWhere,
          ...(ids.length && { recompConsoleTypeId: { in: ids } }),
        },
      },
    });
  }

  return filters.length > 1 ? { OR: filters } : (filters[0] ?? {});
}
