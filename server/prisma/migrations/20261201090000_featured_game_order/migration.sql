ALTER TABLE "Game" ADD COLUMN "featuredPosition" INTEGER;

-- Start with the same newest-first lineup the store already showed.
WITH lineup AS (
    SELECT "id", ROW_NUMBER() OVER (ORDER BY "created" DESC, "id" ASC) - 1 AS position
    FROM "Game"
    WHERE "featured" = true AND "type" = 'Game'
)
UPDATE "Game"
SET "featuredPosition" = lineup.position
FROM lineup
WHERE "Game"."id" = lineup."id";
