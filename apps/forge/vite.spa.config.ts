import { resolve } from "node:path"
import { defineConfig, loadEnv } from "vite"
import { devtools } from "@tanstack/devtools-vite"
import { tanstackRouter } from "@tanstack/router-plugin/vite"
import viteReact from "@vitejs/plugin-react"
import tailwindcss from "@tailwindcss/vite"
import { appearanceBootstrapScript } from "./src/lib/appearance"
import { serverBoundary } from "./spa/server-boundary"

const appRoot = import.meta.dirname
const repositoryRoot = resolve(appRoot, "../..")

/**
 * The retained React app delivered as a standalone SPA against the Rust
 * service. It shares the route files, components and styles with the TanStack
 * Start reference app, but none of Start, Nitro, workflow or server functions:
 * every server call takes the Rust transport and `/api` is proxied to Rust.
 */
export default defineConfig(({ mode }) => {
  const environment = loadEnv(mode, repositoryRoot, "")
  const rust = `http://${
    process.env.FORGE_RUST_BIND ??
    environment.FORGE_RUST_BIND ??
    "127.0.0.1:3100"
  }`
  const port = Number(process.env.FORGE_SPA_PORT ?? 3200)
  // Preserve the browser's Host and Origin, so Rust sees the SPA origin it
  // trusts and sets host-only cookies for it.
  const proxy = { "/api": { target: rust, changeOrigin: false, ws: true } }

  return {
    root: resolve(appRoot, "spa"),
    publicDir: resolve(appRoot, "public"),
    envDir: repositoryRoot,
    appType: "spa",
    define: {
      "import.meta.env.VITE_FORGE_SERVER_TRANSPORT": JSON.stringify("rust"),
    },
    resolve: {
      alias: { "@": resolve(appRoot, "src") },
    },
    server: {
      port,
      strictPort: true,
      proxy,
      fs: { allow: [repositoryRoot] },
    },
    preview: { port, strictPort: true, proxy },
    build: {
      outDir: resolve(appRoot, "dist/spa"),
      emptyOutDir: true,
    },
    plugins: [
      tanstackRouter({
        target: "react",
        autoCodeSplitting: true,
        routesDirectory: resolve(appRoot, "src/routes"),
        generatedRouteTree: resolve(appRoot, "spa/routeTree.gen.ts"),
        // API routes are Start server routes; Rust serves /api.
        routeFileIgnorePattern: "^api$",
      }),
      devtools(),
      tailwindcss(),
      viteReact(),
      {
        name: "forge-spa-appearance-bootstrap",
        transformIndexHtml: (html) =>
          html.replace(
            "<!-- forge:appearance-bootstrap -->",
            `<script>${appearanceBootstrapScript}</script>`
          ),
      },
      serverBoundary(),
    ],
  }
})
