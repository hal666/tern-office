# Tern Office for Windows x64

**English** | [简体中文](README.zh-CN.md)

Drop a Word or Excel document into Tern for native preview and light editing. For more editing tools, open the current file directly in the local Univer editor. No DeepSeek Harness, workspace or review step. Tern itself handles PDFs.

![Excel preview in Tern: merged title, number formats, red negatives, cell selection with crosshair highlight](assets/xlsx.png)

![Word preview in Tern: headings, rich text, styled table, image, clickable outline](assets/docx.png)

## Install

Run this command in Tern on **Windows x64**:

```powershell
tern plugin install github.com/hal666/tern-office
```

The package ID is `tern-office`; the GitHub install URL above names the repository. Upgrading from `office-preview` 0.6? Save pending edits and close its panes before disabling the old plugin in Settings → Plugins. `--force` replaces the same ID only. Do not remove a plugin to migrate unsaved drafts.

## Edit the current document

- **Quick edits:** double-click a Word paragraph or Excel cell; press `Enter` to confirm and `Ctrl+S` to save. Legacy formats that cannot be safely rewritten prompt for a new modern-format copy.
- **Legacy files:** edit binary Word 97–2003 `.doc` text and save a new `.docx`; simple HTML-exported `.doc` supports in-place text corrections. Editable BIFF workbooks can keep the `.xls` format when their original records are supported; otherwise save a new `.xlsx` data copy.
- **Advanced edits:** save pending native edits and click **在 Tern 中编辑** to open the current file in a new Tern browser tab without changing the preview. Choose **在默认浏览器中编辑** to use the same editor in the system default browser instead.
- **First use:** if prompted, choose **安装并打开** (install and open). Building the optional component requires Python 3.12+ and network access; running it requires Node.js 22.19+. Neither is needed for the native pane. Office exchange is subject to the SDK's own [license and evaluation limits](https://docs.univer.ai/server/license); the plugin does not supply production credentials.
- **Updating the Word editor:** if prompted, choose **安装并打开**. Word can now lay out long documents in the background on supported browsers and documents. Open tabs are not refreshed: save or download your edits before reopening. Existing Excel installations do not need this Word update.
- **Saving:** only source files that can safely round-trip may be overwritten. For legacy documents or rich packages with unrepresented features, download an edited `.docx` or `.xlsx` copy; it may omit unsupported objects and formatting.
- The SDK evaluation mode may watermark an exported Office document. If a save would add that watermark, the editor refuses to overwrite the original; downloading a copy remains available.
- **Upgrading from 0.7:** `.univer` workspaces are no longer opened. Existing files are not modified. If you have edits in an old workspace, export an Office document with [version 0.7](https://github.com/hal666/tern-office/tree/255e9bc) before upgrading.

## Open a document

Click a file in Tern's Files panel, drop it onto a pane's split target, choose Tern in Windows Explorer's **Open with**, or run `tern open "C:\Documents\report.xls"`.

| Format | Extensions | What you can preview |
| --- | --- | --- |
| Word | `.docx`, `.docm`, `.dotx`, `.dotm` | Headings and outline, styled text, numbered lists, tables, images, footnotes, and equations |
| Excel | `.xlsx`, `.xlsm`, `.xltx`, `.xltm` | Multiple sheets, merged cells, number and date formats, frozen header rows, and images |
| Word / Excel 97–2003 | `.doc`, `.xls` | Read supported legacy text and cell records, including HTML-exported `.doc`; no macros or web scripts execute |

Click a spreadsheet cell to select it, use the arrow keys to move or `Ctrl+C` to copy. Unchanged documents reuse the renderer's disk cache.

In the native spreadsheet preview, drag the **right edge of a column letter** or the **bottom edge of a row number** to resize it. Click the middle of the header to select as before. Sizes follow their sheet across pages and tab switches in this pane; they are not written to the workbook.

Long text can extend into empty cells on its right without merging them. If A2’s text extends into B2, double-clicking B2 still edits B2. Entering a value in B2 clips A2’s text at the column edge.

## Editing a Word document (`.docx`)

Double-click the text you want to change, or select its paragraph and press `F2`. Body text, headings and ordinary text in table cells are editable. `Enter` accepts the change; `Shift+Enter` inserts a line break **inside the same paragraph**. `Esc` cancels the current input.

Use the review control to compare the original and edited text. `Ctrl+Z` / `Ctrl+Y` undo or redo pending edits. `Ctrl+S` saves the original; `Ctrl+Shift+S` or `F12` writes a new `.docx`. The writer edits text in place in the document XML, not by rebuilding the document from its preview. Images, headers, footers and unrelated parts are retained. A failed save or a newer version of the original is not silently overwritten.

This is text correction, not a page-layout editor: inserting tables, changing styles, editing headers/footers or editing fields and tracked content is outside its scope. Protected documents, macro-enabled files and templates are previews only.

## Editing an `.xlsx` workbook

Select an ordinary cell and type to replace it, or double-click / press `F2` to edit its raw value. `Enter` accepts and moves down; `Tab` accepts and moves right; `Shift` reverses the direction. `Esc` cancels the current input. `Delete` clears a cell. `Ctrl+Z` / `Ctrl+Y` undo or redo pending changes.

Edits stay in the pane until you save. Review changes by sheet and address, with before/after values. `Ctrl+S` saves the original; `Ctrl+Shift+S` writes a new `.xlsx` without overwriting another file. A changed source is not overwritten. The plugin neither runs macros nor calculates formulas; reopen in WPS or Excel to recalculate dependent results.

Light editing changes ordinary values in the existing grid, not its row/column structure. Leading zeros are preserved; enter new formulas in the advanced editor. Formula cells and protected features remain read-only in the native pane. Legacy `.xls` editing and in-place save depend on its records, not its extension alone.

## Keys

With an editable `.xlsx` cell selected, printable keys enter text. Use the pane controls to switch sheets or zoom; single-letter shortcuts below apply to previews.

| Key | Action |
| --- | --- |
| `]` / `[` | Next / previous section |
| `Tab` / `Shift+Tab` | Read-only previews: switch sheets; editing: move right / left |
| `+` / `-` / `0` | Zoom in / out / reset (50%–200%) |
| `o` | Word: show or hide the outline. Click a heading to jump to its position in the text, including in read-only previews. |
| `h` | xlsx: toggle crosshair highlight |
| `Ctrl+C` | Copy selected cell |
| `r` | Reload. In Word previews, this also resets zoom to 100%. |

## Native renderer limitations

Encrypted and PowerPoint files are not supported. Legacy formats prioritize readable text and cell data; conversion does not promise to preserve styles, formulas or objects. Not every format named `.doc` is a supported binary Word document. The native pane does not render charts, SmartArt, EMF/WMF, or spreadsheet conditional formatting.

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

To measure **keystroke to visible glyph** in the advanced Word editor, run `node tests/bench_typing.mjs "$env:LOCALAPPDATA\Tern\plugin-data\tern-office\engine" --browser edge --groups 1,18 --pixels` in PowerShell. It uses disposable documents and a separate browser profile. Keep the browser and options the same when comparing builds.

## License

The native editor is an independently maintained MIT fork of `zerx-lab/tern-office-preview` (Copyright © 2026 zerx-lab). The Univer integration adapts Apache-2.0 sources from DreamNum. See [attribution and license boundaries](NOTICE), the [MIT license](LICENSE), [Apache-2.0](licenses/Apache-2.0), and [native renderer dependencies](bin/THIRD-PARTY-NOTICES.txt).
