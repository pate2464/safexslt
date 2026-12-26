// Builds web/sxsltproc.wasm: `node web/build.mjs`. Needs `rustup target add wasm32-wasip1`.
import { execFileSync } from "node:child_process";
import { copyFileSync, statSync } from "node:fs";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
execFileSync("cargo", ["build", "--release", "-p", "sxsltproc", "--target", "wasm32-wasip1", "--target-dir", "target/web"], {
  cwd: root,
  stdio: "inherit",
  env: {
    ...process.env,
    CARGO_PROFILE_RELEASE_DEBUG: "false",
    CARGO_PROFILE_RELEASE_STRIP: "true",
    CARGO_PROFILE_RELEASE_PANIC: "abort",
    // Enough that a browser's own limit for nested calls is always reached first: that one can be reported.
    RUSTFLAGS: "-C link-arg=-zstack-size=16777216",
  },
});
const wasm = root + "web/sxsltproc.wasm";
copyFileSync(root + "target/web/wasm32-wasip1/release/sxsltproc.wasm", wasm);
console.log(`web/sxsltproc.wasm: ${(statSync(wasm).size / 1e6).toFixed(1)} MB`);
