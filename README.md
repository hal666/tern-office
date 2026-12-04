# Office Preview for Tern on Windows x64

**English** | [简体中文](README.zh-CN.md)

Open Word documents and Excel workbooks in Tern without installing Microsoft Office. **PDF files open in Tern's built-in viewer**; this plugin handles only the Office formats listed below.

![Excel preview in Tern: merged title, number formats, red negatives, cell selection with crosshair highlight](assets/xlsx.png)

![Word preview in Tern: headings, rich text, styled table, image, clickable outline](assets/docx.png)

## Install

Run this command in Tern on **Windows x64**:

```powershell
tern plugin install github.com/hal666/tern-office-preview
```

The plugin runs `bin/windows/office-preview.exe` directly from the installed repository. No separate renderer download, Rust toolchain, or build step is needed. To update, repeat the install command with `--force` at the end.

## Open a document

Click the file in Tern's Files panel, or run `tern open "C:\Documents\report.xlsx"`.

| Format | Extensions | What you can preview |
| --- | --- | --- |
| Word | `.docx`, `.docm`, `.dotx`, `.dotm` | Headings and outline, styled text, numbered lists, tables, images, footnotes, and equations |
| Excel | `.xlsx`, `.xlsm`, `.xltx`, `.xltm` | Multiple sheets, merged cells, number and date formats, frozen header rows, and images |

Click a spreadsheet cell to select it, then use the arrow keys to move or `y` to copy its text. Unchanged documents reuse the renderer's disk cache.

## Keys

| Key | Action |
| --- | --- |
| `]` / `[` | Next / previous section |
| `Tab` / `Shift+Tab` | Next / previous sheet |
| `+` / `-` / `0` | Zoom in / out / reset (50%–200%) |
| `o` | docx: toggle table of contents |
| `h` | xlsx: toggle crosshair highlight |
| `y` | Copy selected cell |
| `r` | Reload |

## Limitations

Legacy `.doc` and `.xls` files, encrypted documents, and PowerPoint files are not supported. Charts appear as placeholders; SmartArt, EMF/WMF images, and spreadsheet conditional formatting are not rendered.

## Build the renderer (maintainers only)

With [rustup](https://rustup.rs/) installed, run this from the repository root in PowerShell on Windows x64:

```powershell
.\scripts\build.ps1
```

The script uses the `stable-x86_64-pc-windows-gnu` toolchain to run `cargo build --locked --release` against `native/Cargo.toml` and `native/Cargo.lock`. It copies the executable to `bin/windows/office-preview.exe`. Visual Studio is not required. Commit the updated executable alongside renderer changes so a direct install includes them.

The [Windows workflow](.github/workflows/renderers.yml) renders the Word and Excel fixtures with the bundled executable, then builds from source and checks both fixtures again. To run the same output check locally with Python 3.9 or later:

```powershell
python tests/check_output.py tests/fixtures/sample.docx tests/fixtures/sample.xlsx
```

## License

MIT. Maintained independently by hal666; derived from `zerx-lab/tern-office-preview`. Copyright (c) 2026 zerx-lab. See the [license](LICENSE) and [third-party notices for the renderer](bin/THIRD-PARTY-NOTICES.txt).
