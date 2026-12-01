import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { buildManifest } from "./build-desktop-updater-manifest.mjs";

const names = [
  "Drop.Desktop.Client_0.4.23_amd64.deb",
  "Drop.Desktop.Client-0.4.23-1.x86_64.rpm",
  "Drop.Desktop.Client_0.4.23_arm64.deb",
  "Drop.Desktop.Client-0.4.23-1.aarch64.rpm",
  "Drop.Desktop.Client_0.4.23_x64-setup.exe",
];

function fixture({ signedVersion = "0.4.23" } = {}) {
  const signatures = new Map();
  const assets = names.flatMap((name) => {
    const comment = `trusted comment: timestamp:123\tfile:${name.replace("Drop.Desktop.Client", "Drop Desktop Client")}\tversion:${signedVersion}`;
    const signature = Buffer.from(
      Buffer.from(`untrusted comment: test\nsig\n${comment}\nsig\n`).toString(
        "base64",
      ),
    );
    signatures.set(`${name}.sig`, signature);
    return [
      { name, size: 100, state: "uploaded" },
      {
        name: `${name}.sig`,
        size: signature.length,
        state: "uploaded",
        digest: `sha256:${createHash("sha256").update(signature).digest("hex")}`,
      },
    ];
  });
  return {
    release: {
      tag_name: "v0.4.23",
      target_commitish: "main",
      prerelease: false,
      created_at: "2026-12-01T00:00:00Z",
      body: "Release notes",
      assets,
    },
    tag: "v0.4.23",
    config: { productName: "Drop Desktop Client", version: "0.4.23" },
    repositoryUrl: "https://github.com/BrendanWolfe/drop",
    readSignature: (name) => signatures.get(name),
  };
}

test("one stable manifest contains every package and aliases from all three runners", () => {
  const manifest = buildManifest(fixture());
  assert.equal(manifest.version, "0.4.23");
  assert.equal(manifest.notes, "Release notes");
  assert.equal(Object.keys(manifest.platforms).length, 8);
  assert.deepEqual(
    manifest.platforms["linux-x86_64"],
    manifest.platforms["linux-x86_64-deb"],
  );
  assert.deepEqual(
    manifest.platforms["linux-aarch64"],
    manifest.platforms["linux-aarch64-deb"],
  );
  assert.deepEqual(
    manifest.platforms["windows-x86_64"],
    manifest.platforms["windows-x86_64-nsis"],
  );
  assert.match(
    manifest.platforms["linux-aarch64-rpm"].url,
    /\/v0\.4\.23\/.*\.aarch64\.rpm$/,
  );
});

test("missing, wrong-version, or corrupt signatures block stable publication", () => {
  const missing = fixture();
  missing.release.assets = missing.release.assets.filter(
    (asset) => !asset.name.endsWith("amd64.deb.sig"),
  );
  assert.throws(() => buildManifest(missing), /Missing signed Desktop package/);
  assert.throws(
    () => buildManifest(fixture({ signedVersion: "0.4.22" })),
    /Wrong file or version/,
  );
  const corrupt = fixture();
  corrupt.readSignature = () => Buffer.from("garbage");
  assert.throws(
    () => buildManifest(corrupt),
    /does not match the release asset/,
  );
});

test("a develop release cannot populate the stable updater feed", () => {
  const dev = fixture();
  dev.release.prerelease = true;
  dev.release.target_commitish = "develop";
  assert.throws(
    () => buildManifest(dev),
    /only published for the expected stable release/,
  );
});
