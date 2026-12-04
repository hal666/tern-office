# Office 预览：适用于 Windows x64 的 Tern 插件

[English](README.md) | **简体中文**

在 Tern 中打开 Word 文档和 Excel 工作簿，无需安装 Microsoft Office。**PDF 仍由 Tern 的内置查看器打开**；此插件只处理下表列出的 Office 格式。

![Excel 预览：合并单元格、数字格式、负数红字、选中格与十字高亮](assets/xlsx.png)

![Word 预览：标题、富文本、表格样式、图片、目录](assets/docx.png)

## 安装

在 **Windows x64** 上的 Tern 终端中运行：

```powershell
tern plugin install github.com/hal666/tern-office-preview
```

插件直接运行安装目录内的 `bin/windows/office-preview.exe`。无需单独下载渲染器、安装 Rust 或执行编译命令。更新时，在同一条安装命令末尾加上 `--force` 即可。

## 打开文档

在 Tern 的 Files 面板点击文件，将文件拖到窗格的分屏提示区，在资源管理器中选择**打开方式 → Tern**，或运行 `tern open "C:\文档\报表.xls"`。

| 格式 | 支持的扩展名 | 预览内容 |
| --- | --- | --- |
| Word | `.docx`、`.docm`、`.dotx`、`.dotm` | 标题和目录、富文本、编号列表、表格、图片、脚注和公式 |
| Excel | `.xlsx`、`.xlsm`、`.xltx`、`.xltm` | 多工作表、合并单元格、数字与日期格式、冻结的标题行和图片 |
| Excel 97–2003 | `.xls`（二进制工作簿） | 直接查看工作表和单元格；无需转换文件，不运行宏 |

点击单元格后，可用方向键移动选区，按 `y` 复制单元格文本。再次打开未修改的文档时，渲染器会复用磁盘缓存。

| 按键 | 作用 |
| --- | --- |
| `]` / `[` | 下一部分 / 上一部分 |
| `Tab` / `Shift+Tab` | 下一个 / 上一个工作表 |
| `+` / `-` / `0` | 放大 / 缩小 / 恢复到 100%（范围为 50%–200%） |
| `o` | 显示或隐藏 Word 文档目录 |
| `h` | 开关 Excel 选中单元格所在行列的十字高亮 |
| `y` | 复制选中单元格的文本 |
| `r` | 重新加载 |

## 限制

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
```

对比两个版本：`python tests/bench_renderer.py old.exe bin/windows/office-preview.exe`。脚本先检查渲染内容一致，再分别测量无预览缓存和有预览缓存时的渲染器进程耗时中位数，不含 Tern 绘制窗格的时间。

## 许可与来源

本项目由 hal666 独立维护，派生自 `zerx-lab/tern-office-preview`。原作者版权：Copyright (c) 2026 zerx-lab。详见 [MIT 许可证](LICENSE)和[渲染器第三方许可声明](bin/THIRD-PARTY-NOTICES.txt)。
