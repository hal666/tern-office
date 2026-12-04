# Tern Office：适用于 Windows x64 的 Tern 插件

[English](README.md) | **简体中文**

拖入 Word 或 Excel，Tern 先用原生窗格打开，查看和轻编辑不启动网页。需要公式、格式或排版工具时，从当前文档直接打开本机 Univer 编辑器。PDF 仍由 Tern 自带的查看器打开。

![Excel 预览：合并单元格、数字格式、负数红字、选中格与十字高亮](assets/xlsx.png)

![Word 预览：标题、富文本、表格样式、图片、目录](assets/docx.png)

## 安装

在 **Windows x64** 上的 Tern 终端中运行：

```powershell
tern plugin install github.com/hal666/tern-office
```

插件 ID 是 `tern-office`，上面命令使用的是 GitHub 仓库地址。如果从旧 `office-preview` 0.6 升级，先保存草稿、关闭旧窗格，再到「设置 → 插件」停用旧插件，否则两个插件都可能接管 Word 和 Excel。`--force` 只替换同 ID 的插件，不迁移未保存内容。

## 在哪里编辑

- **简单修改**：Word 双击段落；Excel 双击单元格。`Enter` 确认、`Ctrl+S` 保存。不能安全回写的旧格式会提示另存为现代格式。
- **旧文件**：二进制 Word 97–2003 `.doc` 可改正文并另存 `.docx`；简单的 HTML 型 `.doc` 可以保留原格式修改文字。二进制 `.xls` 能安全保留原格式时原样保存，否则导出 `.xlsx` 数据副本。
- **复杂修改**：先保存原生窗格里的修改，再点底部 **在 Tern 中编辑**。当前文件会在新的 Tern 内置浏览器标签页打开，原预览保留。也可以点 **在默认浏览器中编辑**，在系统浏览器中打开同一编辑器。
- **首次使用高级编辑器**：若提示缺少组件，点 **安装并打开**。仅安装时需要联网和 Python 3.12+；运行高级编辑器需要 Node.js 22.19+。不需要 DSH 或 Office 服务。Word、Excel 的原生预览和轻编辑不需要这些组件。插件不附带生产授权，Office 转换受 [Univer SDK 的授权与评估限制](https://docs.univer.ai/server/license)约束。
- **更新 Word 编辑器**：如果打开 Word 时提示更新，点 **安装并打开**。新版可在后台为长文档排版；不支持后台排版时仍使用原方式。已打开的编辑页不会自动刷新：先保存或下载副本，再重新打开。Excel 不需要为这次 Word 更新重装。
- **原件和副本**：高级编辑器能安全回写时才允许保存原件；旧格式、含嵌入对象或不能保证原样往返的文档，请下载编辑后的 `.docx` / `.xlsx` 副本。高级编辑器并不能完整保留每一种 WPS/Office 特性。
- 未配置正式授权时，SDK 评估版可能给导出的 Office 文件加水印。此时不会用它替换无水印原件；可选择下载副本。
- **从 0.7 升级**：新版不再打开 `.univer` 工作区；已有文件不会被删除或转换。如果旧工作区中有待保留的修改，请先用 [0.7 版](https://github.com/hal666/tern-office/tree/255e9bc)导出 Office 文件。

## 打开文档

在 Tern 的 Files 面板点击文件，将文件拖到窗格的分屏提示区，在资源管理器中选择**打开方式 → Tern**，或运行 `tern open "C:\文档\报表.xls"`。

| 格式 | 支持的扩展名 | 预览内容 |
| --- | --- | --- |
| Word | `.docx`、`.docm`、`.dotx`、`.dotm` | 标题和目录、富文本、编号列表、表格、图片、脚注和公式 |
| Excel | `.xlsx`、`.xlsm`、`.xltx`、`.xltm` | 多工作表、合并单元格、数字与日期格式、冻结的标题行和图片 |
| Word / Excel 97–2003 | `.doc`、`.xls` | 读取可支持的旧格式正文或单元格；也识别 HTML 导出的 `.doc`。原生处理不运行宏和网页脚本。 |

点击单元格后，可用方向键移动，按 `Ctrl+C` 复制。再次打开未修改的文档时，渲染器会复用磁盘缓存。

在原生表格预览中，拖动**列字母右边界**调列宽，拖动**行号下边界**调行高。点表头中间仍是选中整行或整列。尺寸按工作表记在当前窗格里，翻页、切表后仍保留；不修改原文件。

长文字可以借用右侧空格显示，但不会合并单元格。例如 A2 的文字延伸到 B2 时，双击 B2 编辑的仍是 B2；给 B2 输入值后，A2 的文字止于列边界。

## 编辑 Word 文档（`.docx`）

双击想改的文字，或单击选中段落后按 `F2`。正文、标题、表格单元格中的普通文字都可以改。`Enter` 确认，`Shift+Enter` 在**同一段内**换行，`Esc` 取消本次输入。

点击「审阅」看修改前后的文字。`Ctrl+Z` / `Ctrl+Y` 撤销或重做草稿；`Ctrl+S` 保存原件，`Ctrl+Shift+S` 或 `F12` 另存为新的 `.docx`。插件直接修改文档中的文字，不会按预览画面重建文件。图片、页眉、页脚和其他未修改的部件会保留。原文件版本变化时拒绝覆盖。

适合改错字、改标题、改表格里的说明，不是排版编辑器：不能插入表格、调整样式或编辑页眉页脚、域和修订内容。受保护文档、含宏文件和模板只读。

## 编辑 `.xlsx` 工作簿

单击选中普通单元格。**直接输入**会替换内容；**双击或按 `F2`** 则从原值开始编辑。`Enter` 确认并下移，`Tab` 确认并右移，配合 `Shift` 反向移动。`Esc` 取消本次输入；`Delete` 清空；`Ctrl+Z` / `Ctrl+Y` 撤销或重做尚未保存的修改。

修改先留在窗格中。审阅时可查看工作表、地址和修改前后的值。`Ctrl+S` 保存原文件；`Ctrl+Shift+S` 另存为新的 `.xlsx`，不会覆盖已有的同名文件。原文件在其他程序中被修改后，插件会拒绝过期写入。不会运行宏或重新计算公式；相关公式的结果以 WPS / Excel 重新计算后为准。

原生轻编辑用于改值，不插入行列。`00123` 保留前导零，输入新公式要用高级编辑器。公式单元格、受保护内容和不能安全回写的对象只读。旧 `.xls` 的编辑和保存能力取决于文件记录；无需改扩展名。

## 预览快捷键

在可编辑 `.xlsx` 中选中单元格后，可打印字符用于输入；切工作表和调整缩放可使用窗格按钮。以下单字母快捷键用于预览。

| 按键 | 作用 |
| --- | --- |
| `]` / `[` | 下一部分 / 上一部分 |
| `Tab` / `Shift+Tab` | 只读预览时切换工作表；轻编辑时左右移动 |
| `+` / `-` / `0` | 放大 / 缩小 / 恢复到 100%（范围为 50%–200%） |
| `o` | 显示或隐藏 Word 目录。点击标题可跳到对应正文，只读预览也支持。 |
| `h` | 开关 Excel 选中单元格所在行列的十字高亮 |
| `Ctrl+C` | 复制选中单元格的文本 |
| `r` | 重新加载；Word 预览同时恢复 100% 缩放。 |

## 原生渲染器的限制

不解密口令保护文件，不处理 PowerPoint。旧格式优先保留可读取的文字和数据；转为现代格式不等于完整还原原来的样式、公式和对象。旧 Word 的支持取决于文件实际格式，不能仅凭 `.doc` 后缀判断。原生窗格不显示图表、SmartArt、EMF/WMF 和电子表格条件格式。

## 从源码构建渲染器（仅供维护者使用）

在 Windows x64 上安装 [rustup](https://rustup.rs/) 后，在仓库根目录打开 PowerShell，运行：

```powershell
.\scripts\build.ps1
```

脚本使用 `stable-x86_64-pc-windows-gnu` 工具链，按 `native/Cargo.lock` 锁定的依赖版本对 `native/Cargo.toml` 执行 `cargo build --locked --release`，并将生成的程序复制到 `bin/windows/office-preview.exe`。不需要 Visual Studio。修改渲染器后，请将源码和重新构建的可执行文件一起提交，用户直接安装时即可获得新版本。

[Windows 工作流](.github/workflows/renderers.yml)使用仓库附带的程序和从源码构建的程序分别验证 Word、新版 Excel 和旧版 Excel 样例。在本地使用 Python 3.9 或更高版本可以运行同样的检查：

```powershell
python tests/check_output.py tests/fixtures/sample.docx tests/fixtures/sample.xlsx tests/fixtures/sample.xls
python tests/check_edit.py
python tests/check_word_edit.py
python tests/check_legacy.py
```

对比两个版本：`python tests/bench_renderer.py old.exe bin/windows/office-preview.exe`。脚本先检查渲染内容一致，再分别测量无预览缓存和有预览缓存时的渲染器进程耗时中位数，不含 Tern 绘制窗格的时间。

测量高级 Word 编辑器的**按键到字形可见**延迟：`node tests/bench_typing.mjs "$env:LOCALAPPDATA\Tern\plugin-data\tern-office\engine" --browser edge --groups 1,18 --pixels`。基准仅使用临时文档和独立浏览器配置，不会操作当前标签页。比较版本时使用相同浏览器和参数。

## 许可与来源

原生编辑器由 hal666 维护，派生自 `zerx-lab/tern-office-preview`（Copyright © 2026 zerx-lab，MIT）；Univer 适配部分使用 DreamNum 的 Apache-2.0 源码。详见[借鉴来源与许可边界](NOTICE)、[MIT 许可证](LICENSE)、[Apache-2.0 许可证](licenses/Apache-2.0)及[原生渲染器的第三方许可](bin/THIRD-PARTY-NOTICES.txt)。
