# 打包与发布

发行包在 CI 里生成：打 `v*` 的 tag，检查全过之后建一个 GitHub Release。
CI 定义在 `.github/workflows/ci.yml`，本目录放 Windows MSI 的定义与视觉资源。

| 平台 | 产物 | 形式 |
| --- | --- | --- |
| Windows | `.msi` + `.zip` | MSI 是安装包（每用户安装，不需要管理员权限）；zip 是便携版 |
| macOS（Apple 芯片 / Intel） | `.tar.gz` | 解压后运行 `wink` |
| Linux | `.tar.gz` | 解压后运行 `wink` |

## 目录里有什么

| 文件 | 作用 |
| --- | --- |
| `wink.wxs` | MSI 定义：装到哪、装什么、开始菜单与桌面快捷方式、卸载清理、品牌横幅与许可页 |
| `wink.wxl` | 本地化：把 MSI 数据库代码页设成 UTF-8，并覆盖中文安装向导文案 |
| `banner.bmp` / `dialog.bmp` | 安装向导顶部横幅与欢迎页侧图，靛蓝品牌配色 |
| `license.rtf` | 安装向导许可页用的 GPL 正文（RTF） |

`assets/` 里的图标由 `crates/wink/build.rs` 在 Windows 上嵌进 exe，所以资源管理器与
任务栏显示的是同一个图标。

## 安装包设计

**MSI** 给普通用户：双击安装，有开始菜单与桌面快捷方式，卸载走「设置 → 应用」。
它是**每用户安装**（装到 `%LOCALAPPDATA%\Programs\wink`），不需要管理员权限，
用户双击就能装，不会弹 UAC 要密码。每用户组件的 KeyPath 使用 HKCU 注册表项而不是
文件，保证升级时文件被正确覆盖。

**zip** 给不想安装的人：解压后双击 `wink.exe` 即可。exe 静态链接 C 运行库
（`.cargo/config.toml` 的 `+crt-static`），不需要安装 Visual C++ 运行库。

MSI 安装的内容：`wink.exe`、`LICENSE`、`NOTICE`、`README.md`，以及开始菜单与桌面
快捷方式；卸载时移除安装目录与快捷方式，但不会删除用户数据目录（作品、密钥与设置）。

## 本地生成 MSI

需要 [WiX 工具链](https://wixtoolset.org/)（WiX 3.9 或更高）：

```bash
cargo build --release --target x86_64-pc-windows-msvc

candle.exe -nologo -arch x64 \
  -dWinkVersion=1.0.0 \
  -dSourceDir=<装文件的目录> \
  -dIconFile=<wink.ico 的路径> \
  -dBannerFile=packaging/banner.bmp \
  -dDialogFile=packaging/dialog.bmp \
  -dLicenseFile=packaging/license.rtf \
  -out wink.wixobj packaging/wink.wxs

light.exe -nologo \
  -ext WixUIExtension -ext WixUtilExtension \
  -loc packaging/wink.wxl \
  -out wink.msi wink.wixobj
```

## 两个注意点

**WiX 3 的代码页要单独设。** 默认的 1252（西欧）装不下中文，中文会变成乱码。
`wink.wxl` 用 `-loc` 传进去，把数据库代码页设成 UTF-8（65001）。另外不要覆盖
WiX 内部对话框图标相关的字符串，否则链接会报 ICE17。

**PowerShell 脚本或 CI 内联脚本涉及中文时注意编码。** Windows PowerShell 5.1 会把
没有 BOM 的 UTF-8 当成 ANSI 读取；仓库里的 CI 使用 `pwsh` 与 UTF-8 源文件，
本地写脚本时需保存为 UTF-8 带 BOM 或改用 `pwsh`。

## 改了程序名或版本号要动哪里

- 版本号在 `Cargo.toml` 的 `version`，CI 会读它填进 MSI。
- 程序名（`wink`）在 `wink.wxs` 的 `ProductName` 与各 `File` 里。
- 显示名要同步 `crates/wink/build.rs` 的 `ProductName` 与 `FileDescription`，
  否则资源管理器里显示的还是旧名字。
- 安装向导文案在 `wink.wxl`；品牌图在 `banner.bmp` / `dialog.bmp`；许可正文在 `license.rtf`。

## 优势与取舍

- 优势：MSI 每用户安装无需管理员权限，适合普通用户；同时提供便携 zip；许可、NOTICE、
  README 随包分发，满足 GPL 分发要求；安装向导中文化与品牌化，不依赖默认英文界面。
- 取舍：本地不提供自动安装/卸载验证脚本，MSI 的真实安装效果需要在 Windows 上手动
  执行 `msiexec` 验证；macOS 与 Linux 目前只提供 tar.gz，没有系统级安装包或桌面入口。
