import { defineConfig } from "astro/config"

export default defineConfig({
	site: "https://laminar-terrace.markjaquith.com",
	output: "static",
	// Keep Astro's content hashes; bump the directory to invalidate cached responses across the bundle.
	build: { assets: "assets/v2" },
	trailingSlash: "always",
	vite: { build: { chunkSizeWarningLimit: 700 } },
})
