# Office Preview — a Tern plugin

**English** | [简体中文](README.zh-CN.md)

Maintained independently by [hal666](https://github.com/hal666). This is a fork of [zerx-lab/tern-office-preview](https://github.com/zerx-lab/tern-office-preview/tree/ac15a44354e47703d55212ede923891a29dffb84), not the original project. The native renderer and preview interface come from upstream. This fork reduces the work needed to display each document section and index Excel cells. Both the original code and these changes are distributed under the [MIT license](LICENSE); the original copyright notice is retained.

Preview Word (`.docx`) and Excel (`.xlsx`) files natively inside the Tern terminal. No Office, no browser, no LibreOffice — a small Rust renderer turns documents into Tern's native views, with styles, tables, merged cells, number formats, images and equations.

![Excel preview in Tern: merged title, number formats, red negatives, cell selection with crosshair highlight](assets/xlsx.png)

![Word preview in Tern: headings, rich text, styled table, image, clickable outline](assets/docx.png)

## Highlights

- **Just open it** — click in the file panel, `tern open report.docx`, click a path in the terminal, or drag from Finder.
- **Word**: style inheritance, themes, CJK font fallback, multi-level numbering, nested tables, images, text boxes, footnotes, headers/footers, tracked changes, equations (OMML → TeX), clickable table of contents.
- **Excel**: real Excel number formats (dates, currency, `[Red]`, fractions, the 1900 leap-year bug…), merged cells, text overflow, hidden rows/cols, frozen header rows, sticky row/column headers, multiple sheets.
- **Spreadsheet selection like Office** — click cells / rows / columns, arrow keys, crosshair highlight (`h`), copy cell (`y` / `⌘C`).
- **Caching** — unchanged documents reuse the renderer's disk cache. See the [upstream measurements](https://github.com/zerx-lab/tern-office-preview/blob/ac15a44354e47703d55212ede923891a29dffb84/README.zh-CN.md#性能) for renderer-only timings, not end-to-end open latency.
- **Cross-platform** — prebuilt renderers for macOS (universal), Linux x86_64/aarch64 (musl static), Windows x86_64.

Supported extensions: `docx docm dotx dotm xlsx xlsm xltx xltm`.

## Install

On **macOS or Linux** with Cargo installed, install this fork directly. The renderer builds on first use:

```sh
tern plugin install github.com/hal666/tern-office-preview
```

On **Windows x64**, this fork still uses the unmodified upstream 0.2.0 renderer. Clone this fork, extract `office-preview/bin` from the [upstream v0.2.0 package](https://github.com/zerx-lab/tern-office-preview/releases/tag/v0.2.0) into the checkout as `bin` (keep `bin/VERSION`), then run `tern plugin install .` there. Installing the upstream archive alone does **not** install this fork's changes.

The plugin ID is still `office-preview` so existing panes retain their state. If replacing an installed copy intentionally, use `--force`; unlink a linked copy first. PDF opens remain with Tern.

## Keys

| Key | Action |
| --- | --- |
| `]` / `[` | Next / previous section |
| `}` / `{` (`Tab` / `⇧Tab`) | Next / previous sheet |
| `+` / `-` / `0` | Zoom in / out / reset (50%–200%) |
| `o` | docx: toggle table of contents |
| `h` | xlsx: toggle crosshair highlight |
| `y` / `⌘C` | Copy selected cell |
| `r` | Reload |
| `b` | Rebuild renderer |

## Not supported (yet)

Charts (placeholder shown), SmartArt, EMF/WMF, conditional formatting, comments, shapes, legacy `.doc` / `.xls`, encrypted files, `.pptx`.

## How it works

```mermaid
flowchart LR
  W[window.luau<br/>route.open] --> H[host.luau<br/>block]
  H -->|process.run| N[Rust renderer]
  N -->|JSON sections + images| C[(cache)]
  H -->|view + blobs| T[Tern native view]
```

Tern plugins are Luau with no zlib and a 2s budget per call, so parsing is offloaded to a Rust CLI. Output is Tern's HTML-subset nodes; tables are emitted as CSS grid (Tern's table layout ignores `colspan`/`rowspan`), and arbitrary colors/sizes map onto a generated utility-class stylesheet since inline styles aren't supported. Full design notes: [README.zh-CN.md](README.zh-CN.md).

## Development

```sh
cd native && export CARGO_TARGET_DIR=/tmp/office-preview-target
cargo test
cd .. && python3 tests/run.py
scripts/package.sh            # build release packages for all platforms into ../dist/
luau tests/bench_grid.luau    # median index-build time for a 4,000-cell part
```

## License

MIT
