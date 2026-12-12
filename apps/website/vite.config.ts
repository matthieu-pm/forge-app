import { resolve } from "node:path"
import { defineConfig } from "vite"
import react from "@vitejs/plugin-react"
import tailwindcss from "@tailwindcss/vite"

const appSource = resolve(import.meta.dirname, "../forge/src")

// The website renders the app's own components, so `@/` points at the app source.
export default defineConfig({
  resolve: {
    alias: { "@": appSource },
    dedupe: ["react", "react-dom", "@base-ui/react", "@hugeicons/react"],
  },
  server: {
    fs: { allow: [resolve(import.meta.dirname, "../..")] },
  },
  plugins: [tailwindcss(), react()],
})
