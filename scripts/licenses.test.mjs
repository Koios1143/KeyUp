// node --test scripts/licenses.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { choose } from "./licenses.mjs";
test("picks an allowed licence", () => {
  const eq = (a, b) => assert.deepEqual(choose(a), b, a);
  eq("MIT", ["MIT"]);
  eq("Apache-2.0 OR MIT", ["MIT"]);
  eq("MIT/Apache-2.0", ["MIT"]);
  eq("GPL-3.0 OR MIT", ["MIT"]);
  eq("(MIT OR Apache-2.0) AND Unicode-3.0", ["MIT", "Unicode-3.0"]);
  eq("Apache-2.0 WITH LLVM-exception OR Apache-2.0", ["Apache-2.0"]);
});
test("refuses the rest", () => {
  for (const x of [
    "GPL-3.0",
    "MIT AND GPL-3.0-only",
    "AGPL-3.0 OR SSPL-1.0",
    "(MIT OR Zlib) AND LGPL-2.1",
    "",
    "LicenseRef-x",
  ])
    assert.equal(choose(x), null, x);
});
