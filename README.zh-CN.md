# Tern Office：适用于 Windows x64 的 Tern 插件

[English](README.md) | **简体中文**

在 **Windows x64** 上，直接在 Tern 原生窗格里查看 Word 和 Excel、改一段文字或一个单元格，不需要浏览器、Python 或 Node.js。要改公式、格式或页面排版，再用[可选的 Univer 编辑器](#可选的-univer-编辑器)打开同一份文件。

## 安装并打开文件

在 Tern 终端中运行：

```powershell
tern plugin install github.com/hal666/tern-office
tern open "C:\文档\报表.xlsx"
```

也可以在 Tern 的 Files 面板中点击文件，将文件拖到窗格的分屏提示区，或在 Windows 资源管理器中选择**打开方式 → Tern**。PDF 由 Tern 自带的查看器打开。

更新到 GitHub 仓库中的版本，可在任意目录运行：

```powershell
tern plugin install github.com/hal666/tern-office --force
```

**本地开发**时，安装本地修改需在插件根目录（包含 `plugin.toml` 的文件夹）运行：

```powershell
tern plugin install . --force
```

`tern` 加入 `PATH` 后可以在任意目录调用，但 `.` 表示**当前文件夹**，不是插件名。在源码目录之外运行时，需将 `.` 换成你自己的本地插件路径。GitHub 命令安装的是仓库版本，不包含尚未发布的本地修改。

`--force` 只覆盖已安装的同 ID 插件，不是全局安装开关。更新后重新打开文档即可生效。


## 原生窗格支持哪些格式？

| 格式 | 支持的扩展名 | 预览内容 |
| --- | --- | --- |
| Word | `.docx`、`.docm`、`.dotx`、`.dotm` | 标题和目录、富文本、编号列表、表格、图片、脚注和公式 |
| Excel | `.xlsx`、`.xlsm`、`.xltx`、`.xltm` | 多工作表、合并单元格、数字与日期格式、冻结的标题行和图片 |
| Word / Excel 97–2003 | `.doc`、`.xls` | 读取可支持的旧格式正文或单元格；也识别 HTML 导出的 `.doc`。原生处理不运行宏和网页脚本。 |

点击窗格底部的 **−** 和 **+** 可在 50%–200% 之间缩放；点击百分比恢复到 100%。缩放只影响显示，不改变文件。

顶部操作栏显示「只读」或未保存的草稿，可在这里编辑、复制、审阅或保存。需要了解只读原因、快捷键或编辑范围时，点「编辑说明」。也可右键段落或单元格操作。工作表页签、导航和缩放仍在底部。

## Excel 预览与编辑

![Excel 原生预览：虚构的周末工作坊场次表，「课程」列已拉宽，G9 选中，所在行和列十字高亮。](assets/xlsx.png)

| 想做什么 | 怎么操作 |
| --- | --- |
| 调列宽或行高 | 拖动**列字母的右边界**或**行号的下边界**。点表头中间则选中整列或整行。 |
| 查看单元格的值 | 点选单元格，表格下方会显示地址和值。用方向键移动，`Ctrl+C` 复制。 |
| 修改 `.xlsx` 普通单元格 | 双击或按 `F2` 从原值开始编辑；选中后直接输入则替换原值。 |

每张工作表分别记住在当前窗格里调整过的尺寸，切换工作表或在大表中翻段后仍然保留。**拖动列宽或行高不会修改原文件。**

长文字借用右侧空格显示，不等于合并单元格。例如 A2 的文字延伸到 B2，单击 B2 选中的仍是 B2；给 B2 输入值后，A2 的文字止于列边界。真正的合并单元格则选中其左上角地址。

编辑时，`Enter` 确认并下移，`Tab` 确认并右移，配合 `Shift` 可反向移动。`Esc` 取消输入，`Delete` 清空，`Ctrl+Z` / `Ctrl+Y` 撤销或重做未保存的修改。可按工作表和地址审阅修改，再按 `Ctrl+S` 保存原件，或按 `Ctrl+Shift+S` 另存为新的 `.xlsx`，不覆盖已有文件。

原生轻编辑只改已有范围内的值，不插入行列。`00123` 保留前导零；公式单元格和受保护内容只读。原生窗格不运行宏或重算公式；需要重算时，请用 Excel 或 WPS 打开保存后的文件。旧 `.xls` 能否原样保存取决于其记录；不能安全回写时可另存为 `.xlsx` 数据副本。

## Word 预览与编辑

![Word 原生预览：示例《周末工作坊手册》，左侧是三节目录，右侧是当天的时间表。](assets/docx.png)

点击底部的**目录**，再点标题即可跳到对应正文；只读文档也能使用目录。

双击想改的文字，或单击选中段落后按 `F2`。正文、标题、表格单元格中的普通文字都可以改。`Enter` 确认，`Shift+Enter` 在**同一段内**换行，`Esc` 取消本次输入。

点击「审阅」看修改前后的文字。`Ctrl+Z` / `Ctrl+Y` 撤销或重做草稿；`Ctrl+S` 保存原件，`Ctrl+Shift+S` 或 `F12` 另存为新的 `.docx`。插件直接修改文档中的文字，不会按预览画面重建文件。图片、页眉、页脚和其他未修改的部件会保留。原文件版本变化时拒绝覆盖。

适合改错字、改标题、改表格里的说明，不是排版编辑器：不能插入表格、调整样式或编辑页眉页脚、域和修订内容。受保护文档、含宏文件和模板只读。

二进制 Word 97–2003 `.doc` 可修改正文并另存为新的 `.docx`；简单的 HTML 型 `.doc` 可以保留原格式修改文字。

## 可选的 Univer 编辑器

先保存原生窗格中尚未保存的修改。点击 **在 Tern 中编辑**，用新的 Tern 浏览器标签页打开当前文件；或点 **在默认浏览器中编辑**，改用系统浏览器。原预览会保留。

- **安装：**首次打开若有提示，点 **安装并打开**。安装需要 Python 3.12+ 和网络，运行需要 Node.js 22.19+；原生窗格不需要这些组件。
- **更新：**已打开的编辑页不会自动刷新，重新打开前请先保存或下载副本。支持的浏览器可在后台为长 Word 文档排版。
- **保存：**能安全回写时才允许覆盖原件，否则可下载 `.docx` 或 `.xlsx` 副本；副本可能缺少不支持的格式或对象。插件不附带生产授权。若 SDK 的[评估模式](https://docs.univer.ai/server/license)会加水印，编辑器只提供副本，不覆盖原件。

## 预览快捷键

在可编辑 `.xlsx` 中选中单元格后，可打印字符用于输入；切工作表和调整缩放可使用窗格按钮。以下单字母快捷键用于预览。

| 按键 | 作用 |
| --- | --- |
| `]` / `[` | 下一部分 / 上一部分 |
| `Tab` / `Shift+Tab` | 只读预览时切换工作表；轻编辑时左右移动 |
| `+` / `-` / `0` | 放大 / 缩小 / 恢复到 100%（范围为 50%–200%） |
| `o` | 显示或隐藏 Word 目录。点击标题可跳到对应正文，只读预览也支持。 |
| `h` | 开关 Excel 选中单元格所在行列的十字高亮 |
| `Ctrl+C` | 复制选中段落或单元格的文本 |
| `r` | 重新加载；Word 预览同时恢复 100% 缩放。 |

## 原生渲染器的限制

不解密口令保护文件，不处理 PowerPoint。旧格式优先保留可读取的文字和数据；转为现代格式不等于完整还原原来的样式、公式和对象。旧 Word 的支持取决于文件实际格式，不能仅凭 `.doc` 后缀判断。原生窗格不显示图表、SmartArt、EMF/WMF 和电子表格条件格式。

## 从旧版本升级

- **`office-preview` 0.6：**先保存草稿、关闭旧窗格，再到**设置 → 插件**停用旧插件。新插件 ID 是 `tern-office`；`--force` 只替换同 ID 的插件，不迁移未保存的草稿。
- **0.7 工作区：**新版不再打开 `.univer` 工作区，也不会删除或转换已有文件。如果旧工作区有待保留的修改，请先用 [0.7 版](https://github.com/hal666/tern-office/tree/255e9bc)导出 Office 文件。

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

要测量**从打开工作簿到可以实际操作**的耗时，在能从 `PATH` 找到 `tern.exe` 的 Windows 环境运行 `python tests/bench_sheet_open.py --rounds 5`。它在隔离的 Tern 窗口打开一张 1,200 行 × 24 列的表，计时到点击 B2 并确认选中为止。分别报告有、无渲染器磁盘缓存的中位数，不计 Tern 启动时间。

测量高级 Word 编辑器的**按键到字形可见**延迟：`node tests/bench_typing.mjs "$env:LOCALAPPDATA\Tern\plugin-data\tern-office\engine" --browser edge --groups 1,18 --pixels`。基准仅使用临时文档和独立浏览器配置，不会操作当前标签页。比较版本时使用相同浏览器和参数。

## 许可与来源

原生渲染器采用 [MIT 许可证](LICENSE)；Univer 集成中源自 Apache-2.0 项目的部分沿用 [Apache-2.0 许可证](licenses/Apache-2.0)。代码来源、原作者署名及许可范围见 [NOTICE](NOTICE)，渲染器依赖的许可见[第三方声明](bin/THIRD-PARTY-NOTICES.txt)。
