# PacketKite M0 through M2f third-party notices

PacketKite is licensed under [GPL-3.0-only](LICENSE). The following direct
dependencies retain their upstream licenses. Versions come from [Cargo.lock](Cargo.lock).
Each link opens the corresponding crate's published source and license information.

| Dependency | Declared license options |
|---|---|
| [time 0.3.55](https://docs.rs/crate/time/0.3.55/source/) | MIT OR Apache-2.0 |
| [minicbor 2.3.1](https://docs.rs/crate/minicbor/2.3.1/source/) | BlueOak-1.0.0 |
| [async-stream 0.3.6](https://docs.rs/crate/async-stream/0.3.6/source/) | MIT |
| [brotli 8.0.4](https://docs.rs/crate/brotli/8.0.4/source/) | BSD-3-Clause AND MIT |
| [image 0.25.10](https://docs.rs/crate/image/0.25.10/source/) | MIT OR Apache-2.0 |
| [flate2 1.1.11](https://docs.rs/crate/flate2/1.1.11/source/) | MIT OR Apache-2.0 |
| [memchr 2.8.4](https://docs.rs/crate/memchr/2.8.4/source/) | Unlicense OR MIT |
| [xml-rs 0.8.29](https://docs.rs/crate/xml-rs/0.8.29/source/) | MIT |
| [aws-lc-rs 1.20.0](https://docs.rs/crate/aws-lc-rs/1.20.0/source/) | ISC AND (Apache-2.0 OR ISC) |
| [base64 0.22.1](https://docs.rs/crate/base64/0.22.1/source/) | MIT OR Apache-2.0 |
| [cookie_store 0.22.1](https://docs.rs/crate/cookie_store/0.22.1/source/) | MIT OR Apache-2.0 |
| [digest_auth 0.3.1](https://docs.rs/crate/digest_auth/0.3.1/source/) | MIT |
| [keyring 3.6.3](https://docs.rs/crate/keyring/3.6.3/source/) | MIT OR Apache-2.0 |
| [psl 2.1.282](https://docs.rs/crate/psl/2.1.282/source/) | MIT OR Apache-2.0 |
| [url 2.5.9](https://docs.rs/crate/url/2.5.9/source/) | MIT OR Apache-2.0 |
| [bytemuck 1.25.2](https://docs.rs/crate/bytemuck/1.25.2/source/) (software) | Zlib OR Apache-2.0 OR MIT |
| [egui 0.38.1](https://docs.rs/crate/egui/0.38.1/source/) | MIT OR Apache-2.0 |
| [egui-winit 0.38.1](https://docs.rs/crate/egui-winit/0.38.1/source/) (software) | MIT OR Apache-2.0 |
| [egui_software_backend 0.0.3, modified](vendor/egui_software_backend/README.md) (software) | [MIT](vendor/egui_software_backend/LICENSE-MIT) OR [Apache-2.0](vendor/egui_software_backend/LICENSE-APACHE) |
| [softbuffer 0.4.8](https://docs.rs/crate/softbuffer/0.4.8/source/) (software) | MIT OR Apache-2.0 |
| [winit 0.30.13](https://docs.rs/crate/winit/0.30.13/source/) (software) | Apache-2.0 |
| [eframe 0.38.1](https://docs.rs/crate/eframe/0.38.1/source/) | MIT OR Apache-2.0 |
| [http-body-util 0.1.5](https://docs.rs/crate/http-body-util/0.1.5/source/) | MIT |
| [hyper 1.13.1](https://docs.rs/crate/hyper/1.13.1/source/) | MIT |
| [hyper-util 0.1.22](https://docs.rs/crate/hyper-util/0.1.22/source/) | MIT |
| [png 0.18.1](https://docs.rs/crate/png/0.18.1/source/) (review feature) | MIT OR Apache-2.0 |
| [notify 8.2.2](https://docs.rs/crate/notify/8.2.2/source/) | CC0-1.0 |
| [pkcs8 0.10.2](https://docs.rs/crate/pkcs8/0.10.2/source/) | MIT OR Apache-2.0 |
| [x509-parser 0.18.1](https://docs.rs/crate/x509-parser/0.18.1/source/) | MIT OR Apache-2.0 |
| [zeroize 1.9.2](https://docs.rs/crate/zeroize/1.9.2/source/) | MIT OR Apache-2.0 |
| [rcgen 0.14.12](https://docs.rs/crate/rcgen/0.14.12/source/) (tests and opt-in review only) | MIT OR Apache-2.0 |
| [rfd 0.18.0](https://docs.rs/crate/rfd/0.18.0/source/) | MIT |
| [rustls 0.23.49](https://docs.rs/crate/rustls/0.23.49/source/) | Apache-2.0 OR ISC OR MIT |
| [serde 1.0.230](https://docs.rs/crate/serde/1.0.230/source/) | MIT OR Apache-2.0 |
| [serde_json 1.0.157](https://docs.rs/crate/serde_json/1.0.157/source/) | MIT OR Apache-2.0 |
| [serde_yaml_ng 0.10.0](https://docs.rs/crate/serde_yaml_ng/0.10.0/source/) | MIT |
| [tempfile 3.27.0](https://docs.rs/crate/tempfile/3.27.0/source/) | MIT OR Apache-2.0 |
| [tokio 1.54.2](https://docs.rs/crate/tokio/1.54.2/source/) | MIT |
| [tokio-rustls 0.26.6](https://docs.rs/crate/tokio-rustls/0.26.6/source/) | MIT OR Apache-2.0 |
| [webpki-roots 1.0.12](https://docs.rs/crate/webpki-roots/1.0.12/source/) | CDLA-Permissive-2.0 |
| [windows-sys 0.61.2](https://docs.rs/crate/windows-sys/0.61.2/source/) | MIT OR Apache-2.0 |

The adapted rasterizer also uses constify 0.0.1 and strength_reduce 0.2.4,
each MIT OR Apache-2.0. The Windows UI reads Segoe UI from the operating system. No copy of that
font is included in this repository. Before distribution, collect full license
texts and notices for the shipped dependency tree, including embedded fonts
and native libraries, as described in [ARCHITECTURE.md](ARCHITECTURE.md).
