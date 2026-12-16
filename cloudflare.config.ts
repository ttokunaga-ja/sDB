import { defineConfig, triggers } from "cf/config";

export default defineConfig({
  worker: {
    name: "sdb",
    compatibilityDate: "2026-12-17",
    workersDev: false,
    previewUrls: false,
    triggers: [triggers.fetch({ pattern: "sdb.takumi-tokunaga.com/*" })],
    assets: { notFoundHandling: "single-page-application" },
  },
});
