import ui from "@nuxt/ui/vite";
import vue from "@vitejs/plugin-vue";
import { defineConfig, lazyPlugins } from "vite-plus";

const api = process.env.BTB_API_ORIGIN ?? "http://127.0.0.1:7860";

export default defineConfig({
  plugins: lazyPlugins(() => [
    vue(),
    ui({
      // Tab navigation is driven by vue-router directly; keep Nuxt UI's link
      // overrides off so external `to` links keep rendering as plain anchors.
      router: false,
      colorMode: false,
      components: false,
      autoImport: false,
      icon: {
        clientBundle: {
          // Tab icon names live in router.ts, so include TypeScript files in the bundle scan.
          scan: { globInclude: ["**/*.{vue,ts,jsx,tsx,md,mdc,mdx,yml,yaml}"] },
        },
      },
      ui: {
        colors: {
          primary: "pink",
          secondary: "blue",
          neutral: "slate",
        },
      },
    }),
  ]),
  server: { host: "127.0.0.1", proxy: { "/api": { target: api, changeOrigin: false } } },
  test: {
    environment: "happy-dom",
    include: ["src/**/*.test.ts"],
  },
  lint: { options: { typeAware: true, typeCheck: true } },
  fmt: {},
});
