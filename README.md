# Office Preview for Tern on Windows x64

**English** | [简体中文](README.zh-CN.md)

Open local Word documents and Excel workbooks directly in Tern. Edit `.docx` paragraphs and `.xlsx` cells without installing Office, converting the file, or running a separate service. **PDF files open in Tern's built-in viewer**.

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

Click a spreadsheet cell to select it, use the arrow keys to move or `Ctrl+C` to copy. Unchanged documents reuse the renderer's disk cache.

## Editing a Word document (`.docx`)

Double-click the text you want to change, or select its paragraph and press `F2`. Body text, headings and ordinary text in table cells are editable. `Enter` accepts the change; `Shift+Enter` inserts a line break **inside the same paragraph**. `Esc` cancels the current input.

Use the review control to compare the original and edited text. `Ctrl+Z` / `Ctrl+Y` undo or redo pending edits. `Ctrl+S` saves the original; `Ctrl+Shift+S` or `F12` writes a new `.docx`. The writer edits text in place in the document XML, not by rebuilding the document from its preview. Images, headers, footers and unrelated parts are retained. A failed save or a newer version of the original is not silently overwritten.

This is text correction, not a page-layout editor: inserting tables, changing styles, editing headers/footers or editing fields and tracked content is outside its scope. Protected documents, macro-enabled files and templates are previews only.

## Editing an `.xlsx` workbook

Select an ordinary cell and type to replace it, or double-click / press `F2` to edit its raw value. `Enter` accepts and moves down; `Tab` accepts and moves right; `Shift` reverses the direction. `Esc` cancels the current input. `Delete` clears a cell. `Ctrl+Z` / `Ctrl+Y` undo or redo pending changes.

Edits stay in the pane until you save. Review changes by sheet and address, with before/after values. `Ctrl+S` saves the original; `Ctrl+Shift+S` writes a new `.xlsx` without overwriting another file. A changed source is not overwritten. The plugin neither runs macros nor calculates formulas; reopen in WPS or Excel to recalculate dependent results.

Light editing covers text and numeric values in the existing grid, not row/column insertion. Leading zeros are preserved; new formula input such as `=1+2` is rejected. Formula cells, protected content and constructs that cannot be safely rewritten are read-only. Legacy `.xls` and macro workbooks remain previews.

The draft review interaction is inspired by [DSH × Univer Office](https://github.com/dream-num/dsh-univer-office). This native Tern implementation does not ship its code, Pro SDKs, license keys or services.

## Keys

With an editable `.xlsx` cell selected, printable keys enter text. Use the pane controls to switch sheets or zoom; single-letter shortcuts below apply to previews.

| Key | Action |
| --- | --- |
| `]` / `[` | Next / previous section |
| `Tab` / `Shift+Tab` | Read-only previews: switch sheets; editing: move right / left |
| `+` / `-` / `0` | Zoom in / out / reset (50%–200%) |
| `o` | docx: toggle table of contents |
| `h` | xlsx: toggle crosshair highlight |
| `Ctrl+C` | Copy selected cell |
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
python tests/check_edit.py
python tests/check_word_edit.py
```

To compare builds: `python tests/bench_renderer.py old.exe bin/windows/office-preview.exe`. It checks that the rendered output matches, then reports median native process times with an empty and a populated preview cache. These times do not include Tern drawing the pane.

## License

MIT. Maintained independently by hal666; derived from `zerx-lab/tern-office-preview`. Copyright (c) 2026 zerx-lab. See the [license](LICENSE) and [third-party notices for the renderer](bin/THIRD-PARTY-NOTICES.txt).
