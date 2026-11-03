import { cp, mkdir, rm } from "node:fs/promises";
import config from "./cloudflare.config";

// This site has no server code: prepare the Worker assets directly with Bun.
const root = new URL("./", import.meta.url);
const output = new URL(".cloudflare/output/v0/", root);
const worker = new URL("workers/default/", output);
await rm(output, { recursive: true, force: true });
await mkdir(worker, { recursive: true });
await cp(new URL("public/", root), new URL("assets/", worker), {
    recursive: true,
});
await Bun.write(new URL("config.json", output), JSON.stringify({
    buildContext: { isPreview: false },
}));
await Bun.write(new URL("worker.config.json", worker), JSON.stringify(config.worker));
