# Tern Office for Windows x64

**English** | [简体中文](README.zh-CN.md)

Open Word and Excel files in a native Tern pane on **Windows x64**. You can fix a paragraph or a cell value without starting a browser or installing Python or Node.js. For formulas, formatting, or page layout, open the same file in the optional [Univer editor](#optional-univer-editor).

## Install and open a file

In a Tern terminal, run:

```powershell
tern plugin install github.com/hal666/tern-office
tern open "C:\Documents\report.xlsx"
```

You can also click a document in Tern’s Files panel, drop it on a pane’s split target, or choose **Open with → Tern** in Windows Explorer. PDFs open in Tern’s own viewer.

Update to the version in the GitHub repository, from any directory:

```powershell
tern plugin install github.com/hal666/tern-office --force
```

For **local development**, install your local changes from the plugin's root directory (the folder containing `plugin.toml`):

```powershell
tern plugin install . --force
```

`tern` can run from any directory when it is on `PATH`, but `.` means the **current directory**, not the plugin name. Outside the source directory, replace `.` with your own local plugin path. The GitHub command installs the repository version, not unpublished local changes.

`--force` replaces the installed plugin with the same ID; it is not a global-install option. Reopen the document after updating.

## What opens in the native pane?

| Format | Extensions | What you can preview |
| --- | --- | --- |
| Word | `.docx`, `.docm`, `.dotx`, `.dotm` | Headings and outline, styled text, numbered lists, tables, images, footnotes, and equations |
| Excel | `.xlsx`, `.xlsm`, `.xltx`, `.xltm` | Multiple sheets, merged cells, number and date formats, frozen header rows, and images |
| Word / Excel 97–2003 | `.doc`, `.xls` | Read supported legacy text and cell records, including HTML-exported `.doc`; no macros or web scripts execute |

Use **−** and **+** at the bottom of the pane to zoom from 50% to 200%. Click the percentage to return to 100%. Zoom changes the view, not the file.

The toolbar above the document shows read-only status and unsaved changes. Use it to edit, copy, review or save; **编辑说明** lists shortcuts, editing limits and the reason a selection is read-only. Right-click a paragraph or cell for actions on that target. Sheet tabs, navigation and zoom stay below the document.

## Excel preview and editing

![Native Excel preview of a fictional workshop schedule: the course column has been widened, G9 is selected, and its row and column are highlighted.](assets/xlsx.png)

| To… | In the native pane |
| --- | --- |
| Widen a column or change a row’s height | Drag the **right edge of the column letter** or the **bottom edge of the row number**. Clicking the middle selects the column or row instead. |
| Inspect a value | Click the cell. Its address and displayed value appear below the sheet. Use the arrow keys to move and `Ctrl+C` to copy. |
| Edit an ordinary `.xlsx` cell | Double-click it or press `F2` to edit its raw value. Typing on a selected cell replaces the value instead. |

Column widths and row heights are remembered per sheet in the current pane, even when you switch sheets or move between sections of a large workbook. **Resizing does not modify the workbook.**

Long text can **display across** blank cells without merging them. If A2’s text extends into B2, clicking B2 still selects B2; entering a value there stops A2’s text at the column edge. Actual merged cells still select their top-left address.

`Enter` accepts a cell edit and moves down; `Tab` accepts and moves right. Hold `Shift` to reverse direction. `Esc` cancels input, `Delete` clears the cell, and `Ctrl+Z` / `Ctrl+Y` undo or redo pending changes. Review changes by sheet and address, then use `Ctrl+S` to save or `Ctrl+Shift+S` to write a new `.xlsx` without overwriting an existing file.

Light editing changes values in the existing grid; it does not insert rows or columns. Leading zeros are preserved. Formula cells and protected features remain read-only. The native pane does not run macros or recalculate formulas; open the saved workbook in Excel or WPS to recalculate results. Supported `.xls` records can be saved in place; otherwise, save a new `.xlsx` data copy.

## Word preview and editing

![Native Word preview of the sample workshop handbook, with its three-section outline beside the day's timetable.](assets/docx.png)

Click **目录** at the bottom to open the outline, then click a heading to jump to it. The outline also works in read-only documents.

Double-click the text you want to change, or select its paragraph and press `F2`. Body text, headings and ordinary text in table cells are editable. `Enter` accepts the change; `Shift+Enter` inserts a line break **inside the same paragraph**. `Esc` cancels the current input.

Use the review control to compare the original and edited text. `Ctrl+Z` / `Ctrl+Y` undo or redo pending edits. `Ctrl+S` saves the original; `Ctrl+Shift+S` or `F12` writes a new `.docx`. The writer edits text in place in the document XML, not by rebuilding the document from its preview. Images, headers, footers and unrelated parts are retained. A failed save or a newer version of the original is not silently overwritten.

This is text correction, not a page-layout editor: inserting tables, changing styles, editing headers/footers or editing fields and tracked content is outside its scope. Protected documents, macro-enabled files and templates are previews only.

Binary Word 97–2003 `.doc` text can be edited and saved as a new `.docx`. Simple HTML-exported `.doc` files support in-place text corrections.

## Optional Univer editor

Save any pending native edits first. Choose **在 Tern 中编辑** to open the current file in a new Tern browser tab, or **在默认浏览器中编辑** to use the system browser. The original preview stays open.

- **Setup:** Choose **安装并打开** if prompted. Installation needs Python 3.12+ and network access; running the editor needs Node.js 22.19+. The native pane needs none of these.
- **Updates:** Save or download changes before reopening an editor tab; existing tabs are not refreshed. Supported browsers can lay out long Word documents in the background.
- **Saving:** Only files that can safely round-trip may overwrite the original. Otherwise, download a `.docx` or `.xlsx` copy, which may omit unsupported formatting or objects. The plugin does not supply production credentials. If the SDK’s [evaluation mode](https://docs.univer.ai/server/license) would add a watermark, the editor offers a copy rather than overwriting the original.

## Keys

With an editable `.xlsx` cell selected, printable keys enter text. Use the pane controls to switch sheets or zoom; single-letter shortcuts below apply to previews.

| Key | Action |
| --- | --- |
| `]` / `[` | Next / previous section |
| `Tab` / `Shift+Tab` | Read-only previews: switch sheets; editing: move right / left |
| `+` / `-` / `0` | Zoom in / out / reset (50%–200%) |
| `o` | Word: show or hide the outline. Click a heading to jump to its position in the text, including in read-only previews. |
| `h` | xlsx: toggle crosshair highlight |
| `Ctrl+C` | Copy the selected paragraph or cell |
| `r` | Reload. In Word previews, this also resets zoom to 100%. |

## Native renderer limitations

Encrypted and PowerPoint files are not supported. Legacy formats prioritize readable text and cell data; conversion does not promise to preserve styles, formulas or objects. Not every format named `.doc` is a supported binary Word document. The native pane does not render charts, SmartArt, EMF/WMF, or spreadsheet conditional formatting.

## Upgrading from older releases

- **`office-preview` 0.6:** Save pending edits and close its panes before disabling the old plugin in **Settings → Plugins**. The new package ID is `tern-office`; `--force` replaces only the same ID and does not migrate unsaved drafts.
- **0.7 workspaces:** The plugin no longer opens `.univer` workspaces. Existing files are untouched. Use [version 0.7](https://github.com/hal666/tern-office/tree/255e9bc) to export any pending workspace changes to an Office document before upgrading.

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
python tests/check_legacy.py
```

To compare builds: `python tests/bench_renderer.py old.exe bin/windows/office-preview.exe`. It checks that the rendered output matches, then reports median native process times with an empty and a populated preview cache. These times do not include Tern drawing the pane.

To measure when a workbook is **ready to use**, run `python tests/bench_sheet_open.py --rounds 5` on Windows with `tern.exe` on `PATH`. It opens a 1,200-row × 24-column sheet in isolated Tern windows and times the open request through a verified click on B2. It reports separate medians with and without a populated renderer disk cache; Tern startup is excluded.

To measure **keystroke to visible glyph** in the advanced Word editor, run `node tests/bench_typing.mjs "$env:LOCALAPPDATA\Tern\plugin-data\tern-office\engine" --browser edge --groups 1,18 --pixels` in PowerShell. It uses disposable documents and a separate browser profile. Keep the browser and options the same when comparing builds.

## License

The native renderer is licensed under [MIT](LICENSE); the Apache-derived parts of the Univer integration are licensed under [Apache-2.0](licenses/Apache-2.0). See [NOTICE](NOTICE) for source credits and license scope, and the [third-party notices](bin/THIRD-PARTY-NOTICES.txt) for the renderer’s dependencies.
