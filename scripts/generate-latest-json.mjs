#!/usr/bin/env node
/**
 * Generates Tauri v2 `latest.json` from signed release assets in a directory.
 *
 * Usage:
 *   node scripts/generate-latest-json.mjs <assets_dir> <repo_slug> <tag_name>
 *
 * Example:
 *   node scripts/generate-latest-json.mjs release-assets MeyoVieira/switch2nup v0.3.0
 */
import fs from "node:fs";
import path from "node:path";

const [assetsDir, repoSlug, tagName] = process.argv.slice(2);
if (!assetsDir || !repoSlug || !tagName) {
  console.error(
    "Usage: node scripts/generate-latest-json.mjs <assets_dir> <repo_slug> <tag_name>",
  );
  process.exit(1);
}

const version = tagName.replace(/^v/, "");
const files = fs.readdirSync(assetsDir);
const baseUrl = `https://github.com/${repoSlug}/releases/download/${tagName}`;

function findSigned(predicate) {
  const asset = files.find((f) => !f.endsWith(".sig") && predicate(f));
  if (!asset) return null;
  const sigFile = `${asset}.sig`;
  if (!files.includes(sigFile)) return null;
  const signature = fs.readFileSync(path.join(assetsDir, sigFile), "utf8").trim();
  if (!signature) return null;
  return {
    signature,
    url: `${baseUrl}/${encodeURIComponent(asset)}`,
  };
}

const platforms = {};

const linuxAppImage = findSigned((f) => f.endsWith(".AppImage"));
if (linuxAppImage) {
  platforms["linux-x86_64"] = linuxAppImage;
}

const windowsExe =
  findSigned((f) => f.endsWith("-setup.exe")) ??
  findSigned((f) => f.endsWith(".msi"));
if (windowsExe) {
  platforms["windows-x86_64"] = windowsExe;
}

const macArm64 = findSigned((f) => f.endsWith("_aarch64.app.tar.gz"));
if (macArm64) {
  platforms["darwin-aarch64"] = macArm64;
}

const macX64 = findSigned((f) => f.endsWith("_x64.app.tar.gz"));
if (macX64) {
  platforms["darwin-x86_64"] = macX64;
}

const platformKeys = Object.keys(platforms);
if (platformKeys.length === 0) {
  console.log(
    "No signed updater artifacts (.sig) found — skipping latest.json generation.",
  );
  process.exit(0);
}

const latest = {
  version,
  notes: `Switch2NUP v${version}`,
  pub_date: new Date().toISOString(),
  platforms,
};

const outPath = path.join(assetsDir, "latest.json");
fs.writeFileSync(outPath, `${JSON.stringify(latest, null, 2)}\n`, "utf8");
console.log(
  `Generated ${outPath} with platforms: ${platformKeys.join(", ")}`,
);
