import { defineConfig } from "cf/config";

export default defineConfig({
  worker: {
    name: "mosswood-walk",
    compatibilityDate: "2026-12-01",
    workersDev: false,
    domains: ["mosswood.yadokani389.net"],
    previewUrls: false,
  },
});
