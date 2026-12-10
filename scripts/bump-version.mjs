#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import process from "node:process";
import { pathToFileURL } from "node:url";

const SEMVER_RE = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;

export function isValidSemVer(v) {
  return SEMVER_RE.test(v);
}

export function readCargoWorkspaceVersion(cargoTomlText) {
  const sectionMatch = cargoTomlText.match(/\[workspace\.package\]([\s\S]*?)(?:\r?\n\[|$)/);
  if (!sectionMatch) {
    throw new Error("Could not find [workspace.package] section in Cargo.toml");
  }
  const verMatch = sectionMatch[1].match(/^\s*version\s*=\s*"([^"]+)"/m);
  if (!verMatch) {
    throw new Error("Could not find version = \"...\" inside [workspace.package] in Cargo.toml");
  }
  return verMatch[1].trim();
}

export function writeCargoWorkspaceVersion(cargoTomlText, nextVersion) {
  let replaced = false;
  const updated = cargoTomlText.replace(
    /(\[workspace\.package\][\s\S]*?^\s*version\s*=\s*")([^"]+)(")/m,
    (_full, prefix, _oldVer, suffix) => {
      replaced = true;
      return `${prefix}${nextVersion}${suffix}`;
    }
  );
  if (!replaced) {
    throw new Error("Failed to update version inside [workspace.package] in Cargo.toml");
  }
  return updated;
}

export function readVscodePackageVersion(packageJsonText) {
  const pkg = JSON.parse(packageJsonText);
  if (typeof pkg.version !== "string") {
    throw new Error("Missing string \"version\" in vscode-syssur/package.json");
  }
  return pkg.version.trim();
}

export function writeVscodePackageVersion(packageJsonText, nextVersion) {
  const replaced = packageJsonText.replace(
    /^(\s*"version"\s*:\s*")([^"]+)(")/m,
    `$1${nextVersion}$3`
  );
  if (readVscodePackageVersion(replaced) !== nextVersion) {
    throw new Error("Failed to update \"version\" in vscode-syssur/package.json");
  }
  return replaced;
}

export function promoteChangelog(changelogText, nextVersion, releaseDate) {
  const unreleasedHeadingRe = /^## \[Unreleased\]\s*$/m;
  if (!unreleasedHeadingRe.test(changelogText)) {
    throw new Error("CHANGELOG.md does not contain a `## [Unreleased]` heading");
  }
  return changelogText.replace(
    unreleasedHeadingRe,
    `## [Unreleased]\n\n## [${nextVersion}] - ${releaseDate}`
  );
}

export function checkVersions({ rootDir = process.cwd(), tag = undefined } = {}) {
  const cargoPath = path.join(rootDir, "Cargo.toml");
  const vscodePkgPath = path.join(rootDir, "vscode-syssur", "package.json");

  const cargoVer = readCargoWorkspaceVersion(fs.readFileSync(cargoPath, "utf8"));
  const vscodeVer = readVscodePackageVersion(fs.readFileSync(vscodePkgPath, "utf8"));

  if (!isValidSemVer(cargoVer)) {
    throw new Error(`Invalid SemVer in Cargo.toml: '${cargoVer}' (expected X.Y.Z)`);
  }
  if (!isValidSemVer(vscodeVer)) {
    throw new Error(`Invalid SemVer in vscode-syssur/package.json: '${vscodeVer}' (expected X.Y.Z)`);
  }
  if (cargoVer !== vscodeVer) {
    throw new Error(
      `Version mismatch: Cargo.toml has '${cargoVer}' while vscode-syssur/package.json has '${vscodeVer}'`
    );
  }
  if (tag !== undefined) {
    const cleanTag = tag.replace(/^refs\/tags\//, "");
    const expectedTag = `v${cargoVer}`;
    if (cleanTag !== expectedTag) {
      throw new Error(`Tag '${cleanTag}' does not match workspace version '${expectedTag}'`);
    }
  }
  return { version: cargoVer };
}

export function bumpVersions({
  nextVersion,
  rootDir = process.cwd(),
  updateChangelog = true,
  refreshCargoLock = true,
  releaseDate = new Date().toISOString().slice(0, 10),
} = {}) {
  if (!isValidSemVer(nextVersion)) {
    throw new Error(`Invalid SemVer '${nextVersion}'. Expected strict X.Y.Z (e.g. 0.2.0).`);
  }

  const cargoPath = path.join(rootDir, "Cargo.toml");
  const vscodePkgPath = path.join(rootDir, "vscode-syssur", "package.json");
  const changelogPath = path.join(rootDir, "CHANGELOG.md");

  const nextCargo = writeCargoWorkspaceVersion(fs.readFileSync(cargoPath, "utf8"), nextVersion);
  fs.writeFileSync(cargoPath, nextCargo, "utf8");

  const nextVscodePkg = writeVscodePackageVersion(fs.readFileSync(vscodePkgPath, "utf8"), nextVersion);
  fs.writeFileSync(vscodePkgPath, nextVscodePkg, "utf8");

  if (updateChangelog && fs.existsSync(changelogPath)) {
    const nextChangelog = promoteChangelog(
      fs.readFileSync(changelogPath, "utf8"),
      nextVersion,
      releaseDate
    );
    fs.writeFileSync(changelogPath, nextChangelog, "utf8");
  }

  if (refreshCargoLock) {
    execFileSync("cargo", ["metadata", "--format-version", "1"], {
      cwd: rootDir,
      stdio: "ignore",
    });
  }

  return { version: nextVersion, releaseDate };
}

function parseArgs(argv) {
  const args = { check: false, noChangelog: false, noLock: false, rootDir: process.cwd() };
  for (let i = 0; i < argv.length; i += 1) {
    const token = argv[i];
    if (token === "--check") {
      args.check = true;
    } else if (token === "--tag") {
      args.tag = argv[++i];
      if (!args.tag) {
        throw new Error("--tag requires a value (e.g. --tag v0.1.0)");
      }
    } else if (token === "--root") {
      args.rootDir = path.resolve(argv[++i]);
    } else if (token === "--no-changelog") {
      args.noChangelog = true;
    } else if (token === "--no-lock") {
      args.noLock = true;
    } else if (token === "--help" || token === "-h") {
      args.help = true;
    } else if (!token.startsWith("-") && !args.version) {
      args.version = token;
    } else {
      throw new Error(`Unknown argument: ${token}`);
    }
  }
  return args;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const parsed = parseArgs(process.argv.slice(2));
    if (parsed.help || (!parsed.check && !parsed.version)) {
      console.log(
        "Usage:\n" +
          "  node scripts/bump-version.mjs --check [--tag vX.Y.Z] [--root <dir>]\n" +
          "  node scripts/bump-version.mjs <X.Y.Z> [--no-changelog] [--no-lock] [--root <dir>]"
      );
      process.exit(parsed.help ? 0 : 1);
    }
    if (parsed.check) {
      const res = checkVersions({ rootDir: parsed.rootDir, tag: parsed.tag });
      console.log(`Version check OK: v${res.version}`);
    } else {
      const res = bumpVersions({
        nextVersion: parsed.version,
        rootDir: parsed.rootDir,
        updateChangelog: !parsed.noChangelog,
        refreshCargoLock: !parsed.noLock,
      });
      console.log(`Bumped Cargo.toml, vscode-syssur/package.json, and CHANGELOG.md to v${res.version}.`);
      console.log("Next steps:");
      console.log(`  git add Cargo.toml Cargo.lock vscode-syssur/package.json CHANGELOG.md`);
      console.log(`  git commit -m "chore(release): prepare v${res.version}"`);
      console.log(`  git tag -a v${res.version} -m "Release v${res.version}"`);
    }
  } catch (err) {
    console.error(`Error: ${err instanceof Error ? err.message : String(err)}`);
    process.exit(1);
  }
}
