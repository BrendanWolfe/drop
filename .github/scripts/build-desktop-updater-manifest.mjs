import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

export function buildManifest({
  release,
  tag,
  config,
  repositoryUrl,
  readSignature,
}) {
  if (
    release.tag_name !== tag ||
    release.target_commitish !== "main" ||
    release.prerelease !== false
  ) {
    throw new Error(
      "Updater metadata is only published for the expected stable release",
    );
  }
  const { productName, version } = config;
  const product = productName.replaceAll(" ", ".");
  const files = {
    "linux-x86_64-deb": `${product}_${version}_amd64.deb`,
    "linux-x86_64-rpm": `${product}-${version}-1.x86_64.rpm`,
    "linux-aarch64-deb": `${product}_${version}_arm64.deb`,
    "linux-aarch64-rpm": `${product}-${version}-1.aarch64.rpm`,
    "windows-x86_64-nsis": `${product}_${version}_x64-setup.exe`,
  };
  const assets = new Map(release.assets.map((asset) => [asset.name, asset]));
  const platforms = {};
  for (const [target, file] of Object.entries(files)) {
    const asset = assets.get(file);
    const signedAsset = assets.get(`${file}.sig`);
    if (
      !asset?.size ||
      asset.state !== "uploaded" ||
      !signedAsset?.size ||
      signedAsset.state !== "uploaded"
    ) {
      throw new Error(`Missing signed Desktop package: ${file}`);
    }
    const bytes = readSignature(signedAsset.name);
    const digest = `sha256:${createHash("sha256").update(bytes).digest("hex")}`;
    if (bytes.length !== signedAsset.size || digest !== signedAsset.digest) {
      throw new Error(
        `Downloaded signature does not match the release asset: ${file}`,
      );
    }
    const signature = bytes.toString("utf8").trim();
    const comment = Buffer.from(signature, "base64")
      .toString("utf8")
      .split(/\r?\n/)[2];
    const fields = comment?.startsWith("trusted comment: ")
      ? comment.split("\t")
      : [];
    if (
      !fields.includes(`version:${version}`) ||
      !fields.some(
        (field) =>
          field.startsWith("file:") &&
          field.slice(5).replaceAll(" ", ".") === file,
      )
    ) {
      throw new Error(`Wrong file or version in updater signature: ${file}`);
    }
    const url = `${repositoryUrl}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(file)}`;
    const entry = { signature, url };
    platforms[target] = entry;
    if (!target.endsWith("-rpm"))
      platforms[target.slice(0, target.lastIndexOf("-"))] = entry;
  }
  return {
    version,
    notes: release.body ?? "",
    pub_date: release.published_at ?? release.created_at,
    platforms,
  };
}

if (
  process.argv[1] &&
  pathToFileURL(process.argv[1]).href === import.meta.url
) {
  const [, , metadataPath, signatureDir, outputPath] = process.argv;
  const manifest = buildManifest({
    release: JSON.parse(readFileSync(metadataPath, "utf8")),
    tag: process.env.RELEASE_TAG,
    config: JSON.parse(
      readFileSync("desktop/src-tauri/tauri.conf.json", "utf8"),
    ),
    repositoryUrl: `${process.env.GITHUB_SERVER_URL}/${process.env.GH_REPO}`,
    readSignature: (name) => readFileSync(join(signatureDir, name)),
  });
  writeFileSync(outputPath, `${JSON.stringify(manifest, null, 2)}\n`);
}
