CREATE TYPE "InstallerKind" AS ENUM ('Installer', 'Recomp');

ALTER TABLE "GameVersion"
  ADD COLUMN "installerKind" "InstallerKind" NOT NULL DEFAULT 'Installer',
  ADD COLUMN "recompConsoleTypeId" TEXT,
  ADD CONSTRAINT "GameVersion_recomp_classification_check" CHECK (
    CASE WHEN "installerKind" = 'Recomp'
      THEN "locateAfterSetup" OR "installerBundleId" IS NOT NULL
      ELSE "recompConsoleTypeId" IS NULL
    END
  ),
  ADD CONSTRAINT "GameVersion_recompConsoleTypeId_fkey"
    FOREIGN KEY ("recompConsoleTypeId") REFERENCES "ConsoleType"("id") ON DELETE SET NULL ON UPDATE CASCADE;

CREATE INDEX "GameVersion_recompConsoleTypeId_idx" ON "GameVersion"("recompConsoleTypeId");
