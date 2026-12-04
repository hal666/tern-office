# Tern Office：适用于 Windows x64 的 Tern 插件

[English](README.md) | **简体中文**

两条打开路径，都不启动 DeepSeek Harness：日常改 Word、Excel 用快速原生窗格；需要多文档和草稿审阅时用 `.univer` 工作区，它移植自 [DSH × Univer Office](https://github.com/dream-num/dsh-univer-office/tree/98966af4524c0dda55e44b45a8efec173a10ee52)。**安装插件不等于已安装或已授权 Univer 引擎。** PDF 仍由 Tern 自带的查看器打开。

![Excel 预览：合并单元格、数字格式、负数红字、选中格与十字高亮](assets/xlsx.png)

![Word 预览：标题、富文本、表格样式、图片、目录](assets/docx.png)

## 安装

在 **Windows x64** 上的 Tern 终端中运行：

```powershell
tern plugin install github.com/hal666/tern-office
```

插件 ID 是 `tern-office`，上面命令使用的是 GitHub 仓库地址。如果从旧 `office-preview` 0.6 升级，先保存草稿、关闭旧窗格，再到「设置 → 插件」停用旧插件，否则两个插件都可能接管 Word 和 Excel。`--force` 只替换同 ID 的插件，不迁移未保存内容。

## Univer 工作区怎么用

- 拖入 `.docx` / `.xlsx` 后默认是原生窗格。如果要用完整编辑器，先保存正在改的内容，再点 **导入为 Univer 草稿**。插件在原文件旁创建 `原文件名.univer`，不覆盖已有工作区，也不改写 Office 原件。也可以直接拖入 `.univer`，或从命令面板选择 **打开 Univer 工作区…**。
- **Univer 编辑器是 Tern 内置浏览器中的本地 WebView，不是 Tern 原生绘制的 WPS 界面。** 初次使用在工作区点 **安装引擎… → 同意下载并构建**。需要 Node.js 22.19+、Python 3.12+ 和联网；无需安装 DSH 或单独安装 pnpm。安装后的 Viewer、Gateway、Worker 均在本机运行。仅打开 `.univer` 概览只需要 Node，直接预览 Word/Excel 连 Node 也不需要。
- 在 Windows 评估模式中验证了 Word、Excel 的导入、修改、导出和 WPS 回读，以及创建表格、文档、演示、数据库、白板五类内容。未验证每一类的全部编辑功能。公开仓库不包含上游内置密钥，不授予 Pro SDK 再分发权；[官方评估额度和水印](https://docs.univer.ai/server/license)由 SDK 执行。
- 要让 Tern 里的 Agent 使用工具：进入「设置 → Agents → MCP servers」，添加 **stdio** 服务，命令填 `node`，第一个参数是安装目录下 `runtime\mcp.mjs` 的绝对路径，第二个参数是你允许它处理的文档目录的绝对路径。Agent 可以提交待审草稿，不能代替你合并或丢弃。执行任意 Facade JavaScript 默认关闭；只有明确允许可信代码时才设置 `TERN_OFFICE_TRUSTED_CODE=1`，它不是安全沙箱。

## 打开文档

在 Tern 的 Files 面板点击文件，将文件拖到窗格的分屏提示区，在资源管理器中选择**打开方式 → Tern**，或运行 `tern open "C:\文档\报表.xls"`。

| 格式 | 支持的扩展名 | 预览内容 |
| --- | --- | --- |
| Word | `.docx`、`.docm`、`.dotx`、`.dotm` | 标题和目录、富文本、编号列表、表格、图片、脚注和公式 |
| Excel | `.xlsx`、`.xlsm`、`.xltx`、`.xltm` | 多工作表、合并单元格、数字与日期格式、冻结的标题行和图片 |
| Excel 97–2003 | `.xls`（二进制工作簿） | 直接查看工作表和单元格；无需转换文件，不运行宏 |

点击单元格后，可用方向键移动，按 `Ctrl+C` 复制。再次打开未修改的文档时，渲染器会复用磁盘缓存。

## 编辑 Word 文档（`.docx`）

双击想改的文字，或单击选中段落后按 `F2`。正文、标题、表格单元格中的普通文字都可以改。`Enter` 确认，`Shift+Enter` 在**同一段内**换行，`Esc` 取消本次输入。

点击「审阅」看修改前后的文字。`Ctrl+Z` / `Ctrl+Y` 撤销或重做草稿；`Ctrl+S` 保存原件，`Ctrl+Shift+S` 或 `F12` 另存为新的 `.docx`。插件直接修改文档中的文字，不会按预览画面重建文件。图片、页眉、页脚和其他未修改的部件会保留。原文件版本变化时拒绝覆盖。

适合改错字、改标题、改表格里的说明，不是排版编辑器：不能插入表格、调整样式或编辑页眉页脚、域和修订内容。受保护文档、含宏文件和模板只读。

## 编辑 `.xlsx` 工作簿

单击选中普通单元格。**直接输入**会替换内容；**双击或按 `F2`** 则从原值开始编辑。`Enter` 确认并下移，`Tab` 确认并右移，配合 `Shift` 反向移动。`Esc` 取消本次输入；`Delete` 清空；`Ctrl+Z` / `Ctrl+Y` 撤销或重做尚未保存的修改。

修改先留在窗格中。审阅时可查看工作表、地址和修改前后的值。`Ctrl+S` 保存原文件；`Ctrl+Shift+S` 另存为新的 `.xlsx`，不会覆盖已有的同名文件。原文件在其他程序中被修改后，插件会拒绝过期写入。不会运行宏或重新计算公式；相关公式的结果以 WPS / Excel 重新计算后为准。

本功能只改普通 `.xlsx` 表格范围内的文本和数字，不插入行列；`00123` 保留前导零，输入 `=1+2` 等新公式会被拒绝。公式单元格、受保护内容和不支持安全回写的对象只读。`.xls` 和宏工作簿仍只支持预览。

原生 Word/Excel 的「审阅」不等于 Univer 的草稿分支：在原生窗格保存 `.xlsx` 修改的是那个工作簿，不会自动生成 `.univer` 文件。

## 预览快捷键

在可编辑 `.xlsx` 中选中单元格后，可打印字符用于输入；切工作表和调整缩放可使用窗格按钮。以下单字母快捷键用于预览。

| 按键 | 作用 |
| --- | --- |
| `]` / `[` | 下一部分 / 上一部分 |
| `Tab` / `Shift+Tab` | 只读预览时切换工作表；轻编辑时左右移动 |
| `+` / `-` / `0` | 放大 / 缩小 / 恢复到 100%（范围为 50%–200%） |
| `o` | 显示或隐藏 Word 文档目录 |
| `h` | 开关 Excel 选中单元格所在行列的十字高亮 |
| `Ctrl+C` | 复制选中单元格的文本 |
| `r` | 重新加载 |

## 原生渲染器的限制

不支持旧版 Word `.doc`、加密文档或 PowerPoint 文件。旧版 Excel 以读取单元格内容为主，不还原原始样式。将 HTML 或 CSV 改名为 `.xls` 并不会变成二进制工作簿。图表、SmartArt、EMF/WMF 图片和电子表格条件格式不会渲染。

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
```

对比两个版本：`python tests/bench_renderer.py old.exe bin/windows/office-preview.exe`。脚本先检查渲染内容一致，再分别测量无预览缓存和有预览缓存时的渲染器进程耗时中位数，不含 Tern 绘制窗格的时间。

## 许可与来源

原生编辑器由 hal666 维护，派生自 `zerx-lab/tern-office-preview`（Copyright © 2026 zerx-lab，MIT）；Univer 适配部分使用 DreamNum 的 Apache-2.0 源码。详见[借鉴来源与许可边界](NOTICE)、[MIT 许可证](LICENSE)、[Apache-2.0 许可证](licenses/Apache-2.0)及[原生渲染器的第三方许可](bin/THIRD-PARTY-NOTICES.txt)。
