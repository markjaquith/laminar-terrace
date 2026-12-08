import { defineConfig } from "astro/config"

export default defineConfig({
	site: "https://markjaquith.github.io",
	base: "/laminar-terrace",
	output: "static",
	trailingSlash: "always",
	vite: { build: { chunkSizeWarningLimit: 700 } },
})
