# Tern Office for Windows x64

**English** | [简体中文](README.zh-CN.md)

Two file paths, no DeepSeek Harness process: use the native block to edit Word and Excel quickly, or open a `.univer` workspace for the [DSH × Univer Office](https://github.com/dream-num/dsh-univer-office/tree/98966af4524c0dda55e44b45a8efec173a10ee52) workflow. **Installing the plugin does not install a licensed Univer engine.** Tern itself handles PDFs.

![Excel preview in Tern: merged title, number formats, red negatives, cell selection with crosshair highlight](assets/xlsx.png)

![Word preview in Tern: headings, rich text, styled table, image, clickable outline](assets/docx.png)

## Install

Run this command in Tern on **Windows x64**:

```powershell
tern plugin install github.com/hal666/tern-office
```

The package ID is `tern-office`; the GitHub install URL above names the repository. Upgrading from `office-preview` 0.6? Save pending edits and close its panes before disabling the old plugin in Settings → Plugins. `--force` replaces the same ID only. Do not remove a plugin to migrate unsaved drafts.

## Univer workspaces

- A dropped `.docx` or `.xlsx` opens in the native pane. To use Univer, save pending edits and choose **导入为 Univer 草稿**. This creates `original-filename.univer` beside the source; it never overwrites an existing workspace or the Office document. Alternatively open a `.univer` file directly or choose **Open Univer workspace…** in the palette.
- **The full Univer editor is a local web application inside a Tern browser block, not a native Tern widget.** Use **Install engine…** in the workspace and confirm the network build. It requires Node.js 22.19+, Python 3.12+ and network access, not DSH or a separate pnpm installation. Viewer, Gateway and workers subsequently run locally. The offline v3 overview needs only Node; native Word/Excel previews do not require Node.
- On Windows the SDK evaluation path was exercised for Word and Excel import/edit/export and reopening in WPS, and creating all five unit kinds. This does not establish parity for every editor feature. The public plugin does not bundle or grant redistribution rights to Pro SDKs or upstream keys. The SDK enforces its own [evaluation limits and watermarks](https://docs.univer.ai/server/license).
- To connect an agent, add a **stdio** server in **Settings → Agents → MCP servers**: command `node`, first argument the absolute path to `<installed plugin>/runtime/mcp.mjs`, second argument the absolute directory you choose to share. No model-supplied workspace override. The agent can submit a draft for review; the user decides whether to merge or discard. Arbitrary Facade JavaScript is **off** unless the operator explicitly trusts code (`TERN_OFFICE_TRUSTED_CODE=1`); it is not sandboxed.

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

Native Word/Excel review is separate from Univer worktrees: saving a native `.xlsx` edits that workbook, not a `.univer` document.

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

## Native renderer limitations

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

The native editor is an independently maintained MIT fork of `zerx-lab/tern-office-preview` (Copyright © 2026 zerx-lab). The Univer integration adapts Apache-2.0 sources from DreamNum. See [attribution and license boundaries](NOTICE), the [MIT license](LICENSE), [Apache-2.0](licenses/Apache-2.0), and [native renderer dependencies](bin/THIRD-PARTY-NOTICES.txt).
