import { defineConfig } from "cf/config";

export default defineConfig({
	worker: {
		name: "recon",
		compatibilityDate: "2026-09-26",
		observability: {
			enabled: true,
		},
		domains: [
			"recon.vozen.io",
		],
	},
});
