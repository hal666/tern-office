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

Click a file in Tern's Files panel, drop it onto a pane's split target, choose Tern in Windows Explorer's **Open with**, or run `tern open "C:\Documents\report.xls"`.

| Format | Extensions | What you can preview |
| --- | --- | --- |
| Word | `.docx`, `.docm`, `.dotx`, `.dotm` | Headings and outline, styled text, numbered lists, tables, images, footnotes, and equations |
| Excel | `.xlsx`, `.xlsm`, `.xltx`, `.xltm` | Multiple sheets, merged cells, number and date formats, frozen header rows, and images |
| Excel 97–2003 | `.xls` (binary workbook) | Read worksheet cells without converting the file or running macros |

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

Legacy Word `.doc`, encrypted documents, and PowerPoint files are not supported. Legacy Excel preview focuses on cell data rather than the original styling. Renaming an HTML page or CSV to `.xls` does not make it a binary workbook. Charts, SmartArt, EMF/WMF images, and spreadsheet conditional formatting are not rendered.

## Build the renderer (maintainers only)

With [rustup](https://rustup.rs/) installed, run this from the repository root in PowerShell on Windows x64:

```powershell
.\scripts\build.ps1
```

The script uses the `stable-x86_64-pc-windows-gnu` toolchain to run `cargo build --locked --release` against `native/Cargo.toml` and `native/Cargo.lock`. It copies the executable to `bin/windows/office-preview.exe`. Visual Studio is not required. Commit the updated executable alongside renderer changes so a direct install includes them.

The [Windows workflow](.github/workflows/renderers.yml) checks Word, modern Excel, and binary Excel samples against both the bundled executable and a build from source. To run the same output check locally with Python 3.9 or later:

```powershell
python tests/check_output.py tests/fixtures/sample.docx tests/fixtures/sample.xlsx tests/fixtures/sample.xls
```

To compare builds: `python tests/bench_renderer.py old.exe bin/windows/office-preview.exe`. It checks that the rendered output matches, then reports median native process times with an empty and a populated preview cache. These times do not include Tern drawing the pane.

## License

MIT. Maintained independently by hal666; derived from `zerx-lab/tern-office-preview`. Copyright (c) 2026 zerx-lab. See the [license](LICENSE) and [third-party notices for the renderer](bin/THIRD-PARTY-NOTICES.txt).
