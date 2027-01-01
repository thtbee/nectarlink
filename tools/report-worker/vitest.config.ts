// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import { cloudflareTest, readD1Migrations } from "@cloudflare/vitest-plugin";
import { defineConfig } from "vitest/config";

export default defineConfig(async () => ({
  plugins: [
    cloudflareTest({
      wrangler: { configPath: "./wrangler.toml" },
      miniflare: {
        bindings: { TEST_MIGRATIONS: await readD1Migrations("./migrations"), POW_BITS: "8", STATS_KEY: "test-stats-key", COUNT_KEY: "test-count-key" },
      },
    }),
  ],
  // Some send 55 pings one after the other, which takes seconds on a busy machine.
  test: { setupFiles: ["./test/setup.ts"], testTimeout: 30_000 },
}));
