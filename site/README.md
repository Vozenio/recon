# recon.vozen.io

The download landing page, served as a Cloudflare Worker (static assets) on the `recon.vozen.io` custom domain. Deployed with Cloudflare's `cf` CLI; dependencies managed with `bun`.

Public screenshots must use synthetic data and reserved example domains such as `example.com`. Review all exported images with OCR and a visual check before deploying. When removing sensitive content, use a new image filename and remove the old asset so browser caches and GitHub image proxies cannot keep showing the old screenshot.

## Files

- `public/` — everything that ships: `index.html` (the whole page, inline CSS), `icon.svg`, and the `app-*.png` screenshots. Refresh the macOS screenshots with the snapshot harness (`RECON_SNAPSHOT=… cargo run --features snapshot`), downscaled to 1760px wide. The `app-windows-*.png` screenshots came from the former Windows CI artifact and retain their original resolution; the gallery links to the full images. There is no CI any more, so refresh them from a local Windows snapshot run.
- `cloudflare.config.ts` — the worker (name `recon`, the `recon.vozen.io` custom domain).
- `wrangler.config.ts` — points the asset bundler at `public/`.
- `package.json` / `bun.lock` — the `cf` and `wrangler` dev dependencies (the `cf` bundler delegates to a local wrangler).
- `build-static.ts` — prepares the static Worker assets with Bun, without invoking Wrangler's TypeScript config loader.

## Deploy

Once, globally: `bun add -g cf` (or `npm i -g cf`), then `cf auth login`.

From this directory:

```sh
bun install
bun build-static.ts
CLOUDFLARE_ACCOUNT_ID=<account-id> bun run --bun cf deploy --prebuilt
```

The account id is not checked in — read it from the Cloudflare dashboard or `cf auth whoami`. Update the version and release summary in `public/index.html` whenever a new release ships. Source is maintained in the private `0xfelixli/recon` repository; the public `Vozenio/recon` repository contains the download README and release assets only. Preserve that separation when publishing.

Use `--dry-run` with the deploy command to validate the prepared assets before uploading. The site runs entirely as static assets; the prebuilt output preserves the domain and Worker settings from `cloudflare.config.ts`.
