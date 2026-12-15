import { defineConfig } from "vite-plus";

export default defineConfig({
  fmt: {
    // Only the JS workspace is formatted; the Rust crates keep their own style.
    ignorePatterns: [
      ".github/**",
      "assets/**",
      "packages/**",
      "apps/server/**",
      "demos/**",
      "docs/**",
      "scripts/**",
      "target/**",
      "*.md",
      "*.yml",
      "*.toml",
    ],
  },
  lint: {
    ignorePatterns: [
      "packages/**",
      "apps/server/**",
      "target/**",
      "demos/**",
      "assets/**",
      "scripts/**",
    ],
    jsPlugins: [{ name: "vite-plus", specifier: "vite-plus/oxlint-plugin" }],
    rules: { "vite-plus/prefer-vite-plus-imports": "error" },
    options: { typeAware: true, typeCheck: true },
  },
  run: {
    cache: true,
  },
});
