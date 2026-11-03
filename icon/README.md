# Recon icons

The app mark is an anime operator: a dark-haired young woman wearing a headset with a glowing cyan ring, drawn in a flat style on a blue gradient. The supplied raster illustration is preserved unchanged in `artwork.png` (1254×1254). The generator removes the exterior white presentation background, the rim and the drop shadow, keeps the portrait, and produces `recon.png` (1024×1024, an 824px rounded tile centred on a transparent canvas); avoid adding text or extra framing around it.

## Verify macOS packaging

Run `./icon/bundle.sh`, then `python3 icon/test-macos-install.py` in a logged-in macOS graphical session with Python 3.11 or newer. The test verifies ZIP checksums, the extracted bundle and its ad-hoc signature, then launches it with isolated settings, state and projects. It exercises Repeater, local HTTP/HTTPS proxy traffic, request/response interception, MCP, findings, restart recovery and replacement by the real update helper. Its certificate is trusted only by the test client; system trust and installed app data are untouched. Logs and a JSON report are retained in the temporary directory printed by the test. Gatekeeper handling of a browser-quarantined download still needs a manual installation check.

## Regenerate application assets

`artwork.png` is the source. On macOS, install Pillow in your Python environment (`python3 -m pip install Pillow`), then run `python3 icon/generate.py` from the repository root. It regenerates the normalized `recon.png`, every iconset PNG, the macOS `Recon.icns` and the Windows `Recon.ico`; Linux packages ship `recon.png` directly. The generator requires macOS `iconutil` and does not change the application bundle or publish a release.

Frames of 32px and below use a face close-up cropped from the master and re-masked to the same tile, without the bezel, because the full portrait blurs into hair at those sizes. Larger sizes downscale the full portrait. Detail is selected by physical output size, so Retina assets preserve the detail their pixels can support. Windows receives directly rendered 16, 24, 32, 48, 64, 128 and 256px frames rather than resized copies of one large image.

The checked-in ICNS/ICO pipeline uses a flattened, pre-shaped tile for desktop compatibility. It does not supply Icon Composer layers or claim system-generated Liquid Glass effects. If that packaging path is added later, supply the portrait as an opaque, unmasked background layer.

## Interface icons

The custom vector family lives in [src/assets.rs](../src/assets.rs), with a 16×16 viewBox, rounded caps and joins, and a normal 1.5-unit stroke. Judge optical weight at the actual 11px and 13px control sizes before approving a shape; filled dots and the Stop square are intentional exceptions to outline rendering. Keep shapes within the canvas with clearance for their strokes.

Proxy uses a route through an intermediary; Repeater uses a repeat loop; Logger uses recorded rows; Comparer uses paired minus/plus differences; MCP uses a connector. The paper plane means sending a network request, the clock means time/history, and the double arrows mean a request/response exchange. Use the same destination glyph in navigation, settings, empty states and commands that open that destination. Existing labels, tooltips, focus rings and category-color tokens continue to identify controls and their states.
