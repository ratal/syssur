import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";

import { bumpVersions, checkVersions, isValidSemVer } from "./bump-version.mjs";

function makeTempFixture(cargoVer = "0.1.0", vscodeVer = "0.1.0") {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "syssur-ver-"));
  fs.mkdirSync(path.join(dir, "vscode-syssur"), { recursive: true });
  fs.writeFileSync(
    path.join(dir, "Cargo.toml"),
    `[workspace]\nmembers = []\n\n[workspace.package]\nversion = "${cargoVer}"\nedition = "2021"\n`,
    "utf8"
  );
  fs.writeFileSync(
    path.join(dir, "vscode-syssur", "package.json"),
    JSON.stringify({ name: "syssur", version: vscodeVer }, null, 2) + "\n",
    "utf8"
  );
  fs.writeFileSync(
    path.join(dir, "CHANGELOG.md"),
    "# Changelog\n\n## [Unreleased]\n\n### Added\n- Initial feature.\n",
    "utf8"
  );
  return dir;
}

test("SemVer validation accepts X.Y.Z and rejects malformed strings", () => {
  assert.equal(isValidSemVer("0.1.0"), true);
  assert.equal(isValidSemVer("1.12.3"), true);
  assert.equal(isValidSemVer("v0.1.0"), false);
  assert.equal(isValidSemVer("0.1"), false);
  assert.equal(isValidSemVer("01.0.0"), false);
});

test("checkVersions succeeds on matching versions and catches drift or tag mismatch", () => {
  const okDir = makeTempFixture("0.1.0", "0.1.0");
  try {
    assert.deepEqual(checkVersions({ rootDir: okDir, tag: "refs/tags/v0.1.0" }), {
      version: "0.1.0",
    });
    assert.throws(
      () => checkVersions({ rootDir: okDir, tag: "v9.9.9" }),
      /does not match/i
    );
  } finally {
    fs.rmSync(okDir, { recursive: true, force: true });
  }

  const badDir = makeTempFixture("0.1.0", "0.2.0");
  try {
    assert.throws(() => checkVersions({ rootDir: badDir }), /Version mismatch/i);
  } finally {
    fs.rmSync(badDir, { recursive: true, force: true });
  }
});

test("bumpVersions updates Cargo.toml, vscode-syssur/package.json, and CHANGELOG.md in lockstep", () => {
  const dir = makeTempFixture("0.1.0", "0.1.0");
  try {
    bumpVersions({
      nextVersion: "0.2.0",
      rootDir: dir,
      updateChangelog: true,
      refreshCargoLock: false,
      releaseDate: "2026-12-10",
    });
    assert.deepEqual(checkVersions({ rootDir: dir, tag: "v0.2.0" }), {
      version: "0.2.0",
    });
    const cl = fs.readFileSync(path.join(dir, "CHANGELOG.md"), "utf8");
    assert.match(cl, /^## \[Unreleased\]\n\n## \[0\.2\.0\] - 2026-12-10/m);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
