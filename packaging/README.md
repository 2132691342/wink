# 打包

发行包在 CI 里生成：打 `v*` 的 tag，检查全过之后建一个 GitHub Release。

| 平台 | 产物 | 形式 |
| --- | --- | --- |
| Windows | `.msi` + `.zip` | MSI 是安装包（每用户安装，不需要管理员权限）；zip 是便携版 |
| macOS（Apple 芯片 / Intel） | `.tar.gz` | 解压后运行 `wink` |
| Linux | `.tar.gz` | 解压后运行 `wink` |

## 目录里有什么

| 文件 | 作用 |
| --- | --- |
| `wink.wxs` | MSI 的定义：装到哪、装什么、开始菜单与桌面快捷方式、卸载怎么清 |
| `wink.wxl` | 本地化：把 MSI 数据库的代码页设成 UTF-8，不然中文会变乱码 |
| `verify-msi.ps1` | 装一次、跑一次、卸一次——确认这个包真能用 |
| `make-icon.js` | 生成 `assets/wink.ico` 与 `assets/wink.png` |

`assets/` 里的图标是程序自带的，`crates/wink/build.rs` 会在 Windows 上把它嵌进 exe，
所以资源管理器和任务栏里显示的是同一个图标。

## 为什么 Windows 做两份

**MSI** 给普通用户：双击安装，有开始菜单与桌面快捷方式，卸载走「设置 → 应用」。
它是**每用户安装**（装到 `%LOCALAPPDATA%\Programs\wink`），所以不需要管理员权限——
用户双击就能装，不会弹 UAC 要密码。

**zip** 给不想装的人：解压后双击 `wink.exe` 即可。exe 是静态链接的，
不需要装 Visual C++ 运行库。

## 本地试一下

要本地生成 MSI，需要 [WiX 工具链](https://wixtoolset.org/)（WiX 3.9 或更高）：

```bash
cargo build --release --target x86_64-pc-windows-msvc

candle.exe -nologo -arch x64 \
  -dWinkVersion=1.0.0 \
  -dSourceDir=<装文件的目录> \
  -dIconFile=<wink.ico 的路径> \
  -out wink.wixobj packaging/wink.wxs

light.exe -nologo \
  -ext WixUIExtension -ext WixUtilExtension \
  -loc packaging/wink.wxl \
  -out wink.msi wink.wixobj
```

然后验证：

```powershell
packaging\verify-msi.ps1 <wink.msi 的路径>
```

## 两个坑

**PowerShell 脚本要存成 UTF-8 带 BOM。** Windows 自带的 PowerShell 5.1 会把没有 BOM 的
UTF-8 当成 ANSI 读，脚本里的中文就变成乱码，解析直接报错。`verify-msi.ps1` 开头那个
看不见的 BOM 就是干这个的，别删。

**WiX 3 的代码页要单独设。** 默认的 1252（西欧）装不下中文，中文会变成乱码。
`wink.wxl` 用 `-loc` 传进去，把数据库代码页设成 UTF-8（65001）。

## 改了程序名或版本号要动哪里

- 版本号在 `Cargo.toml` 的 `version`，CI 会读它填进 MSI。
- 程序名（`wink`）在 `wink.wxs` 的 `ProductName` 与各 `File` 里。
- 改了显示名要同步 `crates/wink/build.rs` 里的 `ProductName` 与 `FileDescription`，
  否则资源管理器里显示的还是旧名字。
