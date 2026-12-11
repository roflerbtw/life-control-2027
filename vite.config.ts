import { defineConfig } from "vite";
export default defineConfig({
  server: {
    host: "localhost",
    port: 1420,
    strictPort: true,
    watch: {
      ignored: [
        "**/src-tauri/**",
        "**/.tools/**",
        "**/.private/**",
        "**/.work/**",
      ],
    },
    fs: {
      deny: [
        ".env",
        ".env.*",
        "*.{crt,pem}",
        "**/.git/**",
        "**/.private/**",
        "**/.tools/**",
        "**/.work/**",
        "**/*.sqlite3",
        "**/*.backup",
      ],
    },
  },
  clearScreen: false,
  build: { target: "es2022" },
});
