import { defineConfig } from "vite-plus";

export default defineConfig({
  fmt: {
    // Only the JS workspace is formatted; the Rust crates and legacy Python app keep their own style.
    ignorePatterns: [
      ".github/**",
      "assets/**",
      "crates/**",
      "demos/**",
      "docs/**",
      "target/**",
      "*.md",
      "*.yml",
      "*.toml",
    ],
  },
  lint: {
    ignorePatterns: ["crates/**", "target/**", "demos/**", "assets/**", "cptoken/**"],
    jsPlugins: [{ name: "vite-plus", specifier: "vite-plus/oxlint-plugin" }],
    rules: { "vite-plus/prefer-vite-plus-imports": "error" },
    options: { typeAware: true, typeCheck: true },
  },
  run: {
    cache: true,
  },
});
