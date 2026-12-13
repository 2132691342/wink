//! 把应用图标嵌进 Windows 可执行文件。
//!
//! 只在 Windows 上做：其他平台的图标由桌面环境从 `.desktop` 文件或包元数据里读。
//! 资源用 `winres` 编译，所以需要先把它加进构建依赖。

fn main() {
    println!("cargo:rerun-if-changed=../../assets/wink.ico");
    #[cfg(windows)]
    {
        // 路径相对于这个 crate 的目录。
        let icon = "../../assets/wink.ico";
        let mut res = winres::WindowsResource::new();
        res.set_icon(icon);
        res.set("ProductName", "wink");
        res.set("FileDescription", "wink —— 开源免费的 AI 小说工作台");
        res.set("LegalCopyright", "Copyright 2026 the wink authors");
        res.set("CompanyName", "the wink authors");
        if let Err(error) = res.compile() {
            // 图标嵌不进去不该挡住整个构建：没有图标照样能跑。
            println!("cargo:warning=嵌图标失败（忽略）：{error}");
        }
    }
}
