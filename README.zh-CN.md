<div align="center">

<img src="assets/icon.svg" alt="" width="96">

# claunch1ms

**小巧、稳定的 Windows 图标启动器。**<br>
按一个键，点一个图标。CLaunch 的替代品，原来的页面可以直接导入。

[![CI](https://github.com/Ray7Hwang/claunch1ms/actions/workflows/ci.yml/badge.svg)](https://github.com/Ray7Hwang/claunch1ms/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Ray7Hwang/claunch1ms)](https://github.com/Ray7Hwang/claunch1ms/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[English](README.md) | [繁體中文](README.zh-TW.md) | 简体中文

</div>

按 <kbd>Alt</kbd>+<kbd>Q</kbd>，或者双击桌面，程序、文件夹和网址就在眼前，每个都在你放的位置。
点一下，或者打名称里的一两个字母，打开之后启动器自动收起。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/launcher-dark-zh-CN.png">
  <img src="docs/images/launcher-light-zh-CN.png" alt="启动器：分页的图标网格" width="500">
</picture>

## 为什么用 claunch1ms

- **按下就出现。** 从按键到窗口显示约 20 毫秒，大部分用来取毛玻璃后面的画面。
- **不会消失。** 万一崩溃或卡死，有一个很小的守护进程会重新启动它。
- **感觉不到它。** 没有操作时测不出 CPU 占用，移动鼠标时不到一个核心的 1%；连同守护进程占 10–16 MB 私有内存。设置窗口是单独的
  进程，关掉就不占任何资源。
- **不打扰、不收集。** 没有账号，没有遥测，不会在后台更新。只有按下“检查更新”时才联网。
  毛玻璃用到的屏幕画面只在启动器显示时留在内存里，从不保存。
- **只有一个文件。** 不用安装。用 Rust 编写，界面用 [Slint](https://slint.dev)，只靠 CPU 绘制。

## 开始使用

1. 从[最新版本](https://github.com/Ray7Hwang/claunch1ms/releases/latest)下载 `claunch1ms.exe`，
   放到一个固定的位置，例如 `D:\Tools\claunch1ms`。
2. 运行它。如果你在用 CLaunch，它的页面会自动导入；没有的话，会先放几个常用图标。
3. 把程序、文件、文件夹或网址拖进窗口。
4. 在设置里打开“开机启动”。

这个文件没有数字签名，Windows SmartScreen 可能会提醒：点“更多信息”，再点“仍要运行”。
发布页上有它的 SHA-256 校验值。

需要 64 位的 Windows 10 或 11。更新时，先从托盘菜单退出 claunch1ms，再替换文件。不想用了，
就关掉“开机启动”，退出，然后删除这个文件和它的配置文件夹。

## 从 CLaunch 换过来

第一次启动会读取 CLaunch 4 的设置，导入页面、项目（包括参数和图标）、网格布局和热键。
CLaunch 自己的文件只读取，不改动。以后也可以随时在“设置 → 常规 → 从 CLaunch 导入”重新导入。

正式换过来之前，先退出 CLaunch：两个程序不能同时用同一个热键。

有意不做的：子菜单、皮肤、插件，以及 CLaunch 自带的功能（例如暂停屏幕保护）。
导入时会告诉你哪些项目没能导入。

## 怎么用

| 操作 | 作用 |
|---|---|
| <kbd>Alt</kbd>+<kbd>Q</kbd>、双击桌面，或把鼠标推到屏幕角落 | 呼出启动器（每一种都可以改或关掉） |
| 点放大镜，或直接打字 | 搜索所有页面；中文名称也可以用全拼或首字母 |
| 方向键、<kbd>Enter</kbd> | 选择并打开 |
| <kbd>Ctrl</kbd>+<kbd>Enter</kbd> 或 <kbd>Ctrl</kbd>+点击 | 打开，启动器不收起 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Enter</kbd> | 以管理员身份打开 |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd>、<kbd>Ctrl</kbd>+<kbd>1</kbd>…<kbd>9</kbd>、在标签上滚动滚轮 | 翻页 |
| 拖动窗口边缘 | 调整窗口大小；图标都留在原来的位置，放不下的用滚轮就能看到（<kbd>Shift</kbd>+滚轮左右滚动） |
| 双击窗口边缘 | 让窗口刚好放下全部图标 |
| <kbd>Ctrl</kbd>+滚轮 | 放大或缩小图标 |
| 拖动图标 | 移动，也可以移到别的页面 |
| 把文件拖到程序上 | 用这个程序打开，或者添加到这里 |
| <kbd>Alt</kbd>+<kbd>Enter</kbd>、<kbd>Delete</kbd> | 属性、移除 |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> | 撤销 |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> | 设置 |
| <kbd>Esc</kbd> | 结束搜索，再按一次收起 |

每个项目还可以有自己的热键、以管理员身份运行，或者在程序已经打开时直接切换到它的窗口。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/settings-dark-zh-CN.png">
  <img src="docs/images/settings-light-zh-CN.png" alt="设置窗口" width="783">
</picture>

## 配置文件

所有内容都在 `config.toml` 里：放在程序旁边的 `config` 文件夹；如果程序所在的文件夹不能写入，就放在
`%APPDATA%\claunch1ms`。claunch1ms 运行时也可以直接修改，保存后立即生效。如果写错了，claunch1ms
会继续使用上一个正确的版本，并把出错的行号写进 `claunch1ms.log`。

`config.bak.toml` 是上一次修改之前的版本，`backup` 里保留最近 15 个有修改的日子，每天一份。

每一项的写法和默认值见[英文说明里的示例](README.md#the-config-file)。

## 自己编译

需要 [Rust 工具链](https://rustup.rs)和 Visual Studio Build Tools：

```sh
git clone https://github.com/Ray7Hwang/claunch1ms
cd claunch1ms
cargo build --release    # target/release/claunch1ms.exe
```

[ARCHITECTURE.md](docs/ARCHITECTURE.md) 说明工作方式，
[CONTRIBUTING.md](CONTRIBUTING.md) 说明如何参与，
[SECURITY.md](SECURITY.md) 说明如何报告安全问题（以上为英文）。

## 许可证

[MIT](LICENSE)。界面使用 Slint，依照其
[Royalty-free License 2.0](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md) 授权。
程序用到的其他开源库的许可证，见每个版本附带的 `THIRD-PARTY-LICENSES.txt`。

claunch1ms 是独立项目，与 CLaunch 及其作者没有关联，也没有得到他们的认可。
这里提到 CLaunch，只是为了说明 claunch1ms 能导入什么。
