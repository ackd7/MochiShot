<h1 align="center">🍡 MochiShot (Rust Edition)</h1>

<p align="center">
  <strong>超轻量级纯原生 Rust Windows 截图与批注工具</strong><br>
  核心截图功能对标 <a href="https://github.com/mg-chao/snow-shot">mg-chao/snow-shot</a> · UI 美学、G2 连续曲率圆角与液态玻璃致敬 <a href="https://github.com/feice11/mochi-compose">feice11/mochi-compose</a>
</p>

<p align="center">
  <a href="https://github.com/ackd7/MochiShot/actions/workflows/ci-release.yml"><img src="https://github.com/ackd7/MochiShot/actions/workflows/ci-release.yml/badge.svg" alt="Build & Release"></a>
  <a href="https://github.com/ackd7/MochiShot/releases/latest"><img src="https://img.shields.io/github/v/release/ackd7/MochiShot?label=Release&color=196170" alt="Latest Release"></a>
  <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D4?logo=windows" alt="Windows 10/11">
  <img src="https://img.shields.io/badge/Language-Rust%20%2B%20HLSL-DEA584?logo=rust" alt="Rust">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-Apache_2.0-blue.svg" alt="License"></a>
</p>

<p align="center">
  <img src="docs/preview-light.png" alt="MochiShot Light Mode" width="46%">
  &nbsp;&nbsp;
  <img src="docs/preview-dark.png" alt="MochiShot Dark Mode" width="46%">
</p>

---

## 📦 下载与使用

GitHub Release 同时提供 Windows x64 安装版与便携单文件版，并附带 `SHA256SUMS.txt`。

### 安装版

下载 `MochiShot-<tag>-win-x64-setup.exe` 并运行安装向导。默认以当前用户身份安装，无需 UAC 提权；也可以在向导中选择为所有用户安装。安装器提供开始菜单快捷方式，以及默认不勾选的桌面快捷方式和“开机静默自启动”任务。安装、覆盖升级或卸载前会先关闭正在运行的 MochiShot；卸载时会清理 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\MochiShot` 自启项。

### 便携单文件版

下载 `MochiShot-<tag>-win-x64-portable.exe` 后即可直接双击运行，不需要解压，也没有 WebView2、JVM 等外部运行时依赖。为避免把程序放到桌面运行时在桌面生成配置文件，默认仍使用 `%APPDATA%\MochiShot\config.ini`。

如需让配置跟随便携版移动，请在 exe 同目录创建空的 `MochiShot.portable` 标记文件，或事先放入 `config.ini`。检测到其中任意一项后，MochiShot 会优先读写 exe 同目录的 `config.ini`；请确保该目录可写。

---

## ✨ 特性亮点

- **纯原生 Rust · 极致轻量与低内存**：
  - 基于 `windows-rs` + **Direct3D 11 + Direct2D 1.1 + DirectWrite + WIC + WinRT OCR** 编写，零 WebView2 / 零 JVM 依赖，单文件免安装即开即用。
  - **按需加载 + 托盘空闲挂起 GPU**：关闭设置页或截图完成后自动销毁交换链、释放 D3D11/D2D 驱动缓冲并调用 `EmptyWorkingSet` 压缩工作集，常驻后台内存极低。
- **对标 `snow-shot` 的全能截图体验**：
  - **多屏 Per-Monitor DPI v2 捕获 + DWM 智能窗口吸附**：自动过滤挂起 UWP 幽灵窗口，支持方向键 `1px` 精确微调选区位置与尺寸。
  - **11×11 像素放大镜与实时取色**：框选时实时显示坐标、尺寸与色值，按 `C` 一键复制，按 `Shift` 切换 `HEX` / `RGB`。
  - **无弹出动画的清晰批注工具栏**：选区完成后原地直接呈现，包含移动缩放、自由画笔、荧光笔（不叠黑）、直线、流线箭头、G2 圆角框、椭圆、递增序号标、中文输入法文字（支持 `Ctrl+V`）、网格对齐马赛克（笔刷 + `Shift` 框选）、高斯模糊、橡皮擦、撤销/重做/清空。
  - **滚动长截图（`L`）**：自动/手动滚轮采集选区新帧，基于重叠特征匹配无缝纵向去重拼接。
  - **离线 OCR（`O`）**：直接调用 Windows 系统内置离线 WinRT `OcrEngine`，免下载模型离线识别中英文并自动复制。
  - **桌面悬浮贴图（`T`）**：独立置顶贴图窗，支持滚轮无级缩放（`20%–400%`）、`Ctrl+滚轮` 调透明度、右键支持复制/离线 OCR/另存为。
- **Mochi Compose 交互美学**：
  - G2 连续曲率超椭圆圆角卡片、高对比度 `64×28` 可拖拽胶囊拨动开关（整行可点 + 按住跟手拖拽回弹）、液态拖尾分段选择器、三色分区主题圆盘、HLSL 液态玻璃/毛玻璃/纯色三档浮层材质、自定义全局快捷键录制与无权限静默开机自启（`--silent`）。

---

## ⌨️ 快捷键速查

| 场景 | 快捷键 / 操作 | 功能说明 |
|---|---|---|
| **全局热键** | `Alt + A`（可自定义） | 启动区域截图与批注 |
| **全局热键** | `Alt + Shift + A`（可自定义） | 快速全屏截图并复制到剪贴板 |
| **框选阶段** | 单击 / 拖拽 / 方向键 | 智能窗口吸附 / 自由框选 / `1px` 精细微调 |
| **框选阶段** | `C` / `Shift` | 复制色值 / 切换 `HEX` 与 `RGB` |
| **编辑阶段** | `Enter` / `Ctrl + C` / 双击 | 完成并复制到系统剪贴板 |
| **编辑阶段** | `L` / `O` / `T` / `Ctrl + S` | 滚动长截图 / 离线 OCR / 桌面贴图 / 另存为 |
| **编辑阶段** | `Ctrl + Z` / `Ctrl + Y` / `Esc` | 撤销 / 重做 / 退出截图 |
| **贴图窗口** | 滚轮 / `Ctrl + 滚轮` / 右键 / 双击 | 缩放 / 调透明度 / 复制·OCR·保存 / 关闭 |

---

## 🛠️ 本地编译与测试

环境要求：Windows 10 / 11 + Rust stable (`x86_64-pc-windows-msvc`) + Visual Studio 2022 Build Tools。

```powershell
cargo test --locked
cargo build --release --locked
.\target\release\MochiShot.exe --self-test
```

## 🙏 致谢

- [mg-chao/snow-shot](https://github.com/mg-chao/snow-shot)：截图工作流、滚动长截图、离线 OCR 与贴图功能设计参考。
- [feice11/mochi-compose](https://github.com/feice11/mochi-compose)：G2 连续曲率圆角、弹簧果冻动效与液态玻璃视觉体系参考。

## 📄 开源协议

本项目基于 [Apache License 2.0](LICENSE) 开源发布。
