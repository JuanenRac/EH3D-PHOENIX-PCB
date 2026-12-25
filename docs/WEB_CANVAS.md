# EH3D-PHOENIX-PCB: the canvas of the graphics card in a browser

**State: test page.** The crate `eh3d-phoenix-webcanvas` draws a made-up board with the canvas of the suite (`eh3d-gpucanvas` of EH3D-COMMON) in a browser, through WebAssembly, with WebGPU where it works and WebGL2 elsewhere. It is behind the feature `web`, it is not part of any program or release and it changes no default. It draws no board of a project: the viewer of the program is not built for the browser.

## Build and open

```
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version <the version of wasm-bindgen in Cargo.lock> --locked
cargo build --release -p eh3d-phoenix-webcanvas --features web --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir crates/eh3d-phoenix-webcanvas/web/pkg target/wasm32-unknown-unknown/release/eh3d_phoenix_webcanvas.wasm
python crates/eh3d-phoenix-webcanvas/web/serve.py
```

Then open `http://127.0.0.1:8000/?report&items=20000&frames=120`. `serve.py` listens on this computer only. The continuous integration builds the page, opens it once in a browser with no screen and keeps the folder `web-canvas-page` for a few days, so it can be served and opened without building it.

## The measure

The page draws `items` things (tracks, pads and vias in rows) on a canvas of 1280 x 720 while the view moves and zooms, and after `frames` frames shows one line, which `serve.py` prints too when the address has `report`:

```
OK items=N frames=N median_ms=N p95_ms=N fps=N adapter=BACKEND NAME left_out=N
```

The times are those between two frames of `requestAnimationFrame`, so the rate is at most the one of the screen and a value at that rate only says that the card keeps up. The drawing is sent to the card once; each frame changes only the view. `left_out` counts what did not fit in the largest buffer of the card.

## What has been measured

The run of the continuous integration uses the software card of the browser (SwiftShader) with 4000 things and 30 frames: it shows that the page draws, and its times say nothing about a graphics card.

One measure on an integrated card (AMD Radeon 610M, Windows 11, Microsoft Edge with no window, WebGPU, 240 frames):

| things | median ms | 95th percentile ms | frames per second |
|---:|---:|---:|---:|
| 20000 | 16.70 | 17.30 | 59.9 |
| 100000 | 16.70 | 17.40 | 59.9 |

Both are at the rate of the frames of the browser (60 per second), so they say that the card keeps up, not how much faster it could draw. It has not been measured in a window on a screen, with WebGL2 on a real card or on another card.
