import assert from "node:assert/strict";
import test from "node:test";
import { ArkErrors } from "arktype";
import { featuredLineupBody, sameLineup } from "./featured.ts";

test("lineup saves accept an empty carousel and preserve submitted order", () => {
  for (const body of [
    { ids: [], previousIds: ["old-title"] },
    { ids: ["second", "first"], previousIds: ["first", "second"] },
  ]) {
    assert.deepEqual(featuredLineupBody(body), body);
  }
});

test("lineup saves require unique, nonempty IDs in both lineups", () => {
  for (const body of [
    { ids: ["same", "same"], previousIds: [] },
    { ids: [], previousIds: ["same", "same"] },
    { ids: [""], previousIds: [] },
    { ids: [], previousIds: [42] },
    { ids: "first", previousIds: [] },
    { ids: [] },
    null,
  ]) {
    assert.ok(featuredLineupBody(body) instanceof ArkErrors);
  }
});

test("a stale lineup is detected when games are added, removed, or reordered", () => {
  const original = ["first", "second"];
  assert.equal(sameLineup(original, [...original]), true);
  assert.equal(sameLineup(original, ["second", "first"]), false);
  assert.equal(sameLineup(original, ["first"]), false);
  assert.equal(sameLineup(original, ["first", "second", "third"]), false);
  assert.equal(sameLineup([], []), true);
});
