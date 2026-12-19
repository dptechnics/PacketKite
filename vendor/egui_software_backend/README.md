# PacketKite software rasterizer fork

Local adaptation of [egui_software_backend 0.0.3](https://github.com/DGriffin91/egui_software_backend/tree/0df1a177abe795b5973d89db2b5901fc2c672dae)
from the crates.io source package. Upstream offers [MIT](LICENSE-MIT) or
[Apache-2.0](LICENSE-APACHE). Both license files are retained unchanged.
PacketKite modifications were made on 19 December 2026 for M1a.

* Replaced the manifest with a private path dependency for stable Rust, std,
  egui 0.38.1, constify and strength_reduce. Excluded upstream examples,
  assets, tests, statistics, parallel rendering and window management.
* Reduced src/lib.rs to the direct renderer, buffer views and texture handling.
  Removed the canvas, cache, tiling, hash module and obsolete mesh size skip.
  Use the upstream optimized rectangle and triangle paths. Transform vertices,
  swap channels and normalize winding in place on disposable tessellation
  output. The caller must supply valid egui meshes and a correctly sized buffer.
* Switched map imports in src/lib.rs and src/render.rs to std. Adapted image
  resolution, pixel access and batched texture deltas to egui 0.38. The host
  clears applied deltas after rendering. The opaque M1 surface is cleared by
  the host. Arbitrary Clear and custom paint callbacks are skipped.
* Retained the upstream color, texture, math and raster algorithms, including
  runtime-selected SIMD and associated unsafe code. Allow unused cache-only
  color routines to keep those implementations intact. Applied Rust formatting.

This reduced fork is specific to PacketKite. Validate clipping, alpha blending,
texture uploads, text, high DPI and SIMD safety before updating egui or the fork.
