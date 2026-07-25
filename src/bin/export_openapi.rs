//! 导出当前代码生成的 OpenAPI JSON 到指定路径。

use std::env;
use std::fs;
use std::path::Path;
use std::process;

/// 将 OpenAPI 规范写入命令行给定的输出路径。
///
/// # 参数
/// - 无（从 `std::env::args` 读取输出路径）
///
/// # 返回值
/// - 无；失败时以非零退出码结束进程
fn main() {
    let output = env::args().nth(1).unwrap_or_else(|| {
        eprintln!("用法: export_openapi <output-path>");
        process::exit(2);
    });

    let path = Path::new(&output);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && let Err(err) = fs::create_dir_all(parent)
    {
        eprintln!("创建输出目录失败: {err}");
        process::exit(1);
    }

    let json = melo::api::docs::openapi_json();
    if let Err(err) = fs::write(path, json) {
        eprintln!("写入 OpenAPI 失败: {err}");
        process::exit(1);
    }
}
