//! 插件 `.zip` 包安全校验、原子解压安装与受控卸载模块。
//!
//! 安全红线：
//! - 严禁 zip slip（`..`、绝对路径、反斜杠路径穿越）与符号链接条目
//! - 强制压缩包体积上限（16 MiB）、总解压上限（32 MiB）与文件数上限（256）
//! - 必须先解析校验 `manifest.json` 与入口脚本存在性，再原子落盘到首个可写插件目录

use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};

use zip::ZipArchive;

use super::error::{PluginError, PluginResult};
use super::manifest::PluginManifest;

/// 允许上传的单个插件 `.zip` 最大体积（16 MiB）。
pub const MAX_PLUGIN_ZIP_BYTES: usize = 16 * 1024 * 1024;
/// 解压后全部文件累计体积上限（32 MiB）。
pub const MAX_PLUGIN_EXTRACTED_BYTES: u64 = 32 * 1024 * 1024;
/// 单个插件包允许包含的最大文件条目数。
pub const MAX_PLUGIN_ZIP_ENTRIES: usize = 256;

/// 预校验并原子解压插件 `.zip` 压缩包到目标插件根目录。
///
/// 支持两种常见压缩结构：
/// - 根目录直接包含 `manifest.json` 与 `index.js`
/// - 单一顶层子目录 `<any-folder>/manifest.json` 与 `<any-folder>/index.js`
///
/// 最终一律落盘至 `<install_root>/<manifest.id>/`；若同 ID 已存在则原子替换升级。
///
/// # 参数
/// - `zip_bytes`：上传的 `.zip` 原始字节
/// - `install_root`：宿主配置的首个可写插件父目录
///
/// # 返回值
/// - `PluginResult<PluginManifest>`：通过校验并落盘完成的插件清单
pub fn install_plugin_zip_to_dir(
    zip_bytes: &[u8],
    install_root: &Path,
) -> PluginResult<PluginManifest> {
    if zip_bytes.is_empty() {
        return Err(PluginError::Manifest(
            "plugin zip payload is empty".to_string(),
        ));
    }
    if zip_bytes.len() > MAX_PLUGIN_ZIP_BYTES {
        return Err(PluginError::Manifest(format!(
            "plugin zip exceeds limit ({MAX_PLUGIN_ZIP_BYTES} bytes)"
        )));
    }

    let cursor = Cursor::new(zip_bytes);
    let mut archive = ZipArchive::new(cursor)
        .map_err(|err| PluginError::Manifest(format!("invalid plugin zip archive: {err}")))?;

    if archive.is_empty() {
        return Err(PluginError::Manifest(
            "plugin zip archive is empty".to_string(),
        ));
    }
    if archive.len() > MAX_PLUGIN_ZIP_ENTRIES {
        return Err(PluginError::Manifest(format!(
            "plugin zip has too many entries (max {MAX_PLUGIN_ZIP_ENTRIES})"
        )));
    }

    // 第一遍：收集安全相对路径，检测是否需要剥离单一顶层目录前缀
    let mut raw_entries: Vec<(usize, PathBuf, bool)> = Vec::with_capacity(archive.len());
    let mut total_uncompressed: u64 = 0;

    for idx in 0..archive.len() {
        let entry = archive
            .by_index(idx)
            .map_err(|err| PluginError::Manifest(format!("read zip entry failed: {err}")))?;
        let raw_name = entry
            .name()
            .map_err(|err| PluginError::Manifest(format!("invalid zip entry name: {err}")))?
            .into_owned();
        if raw_name.contains('\\') {
            return Err(PluginError::Manifest(format!(
                "plugin zip contains invalid backslash path: {raw_name}"
            )));
        }
        // 拒绝任何 Unix 符号链接条目
        if let Some(mode) = entry.unix_mode()
            && (mode & 0o170000) == 0o120000
        {
            return Err(PluginError::Manifest(format!(
                "plugin zip forbids symlink entry: {raw_name}"
            )));
        }
        let is_dir = entry.is_dir();
        let rel = sanitize_zip_rel_path(&raw_name)?;
        if rel.as_os_str().is_empty() {
            continue;
        }
        // 忽略 macOS 打包副产物
        if is_ignored_archive_artifact(&rel) {
            continue;
        }
        if !is_dir {
            total_uncompressed = total_uncompressed.saturating_add(entry.size());
            if total_uncompressed > MAX_PLUGIN_EXTRACTED_BYTES {
                return Err(PluginError::Manifest(format!(
                    "plugin zip extracted size exceeds limit ({MAX_PLUGIN_EXTRACTED_BYTES} bytes)"
                )));
            }
        }
        raw_entries.push((idx, rel, is_dir));
    }

    if raw_entries.is_empty() {
        return Err(PluginError::Manifest(
            "plugin zip contains no valid files".to_string(),
        ));
    }

    let strip_prefix = detect_single_top_dir(&raw_entries);
    let mut normalized_files: Vec<(usize, PathBuf)> = Vec::new();
    let mut manifest_idx: Option<usize> = None;

    for (idx, rel, is_dir) in raw_entries {
        let stripped = match &strip_prefix {
            Some(prefix) => match rel.strip_prefix(prefix) {
                Ok(rest) => rest.to_path_buf(),
                Err(_) => continue,
            },
            None => rel,
        };
        if stripped.as_os_str().is_empty() || is_dir {
            continue;
        }
        if stripped == Path::new("manifest.json") {
            manifest_idx = Some(idx);
        }
        normalized_files.push((idx, stripped));
    }

    let manifest_entry_idx = manifest_idx.ok_or_else(|| {
        PluginError::Manifest(
            "plugin zip missing manifest.json (must be at archive root or inside single top-level folder)"
                .to_string(),
        )
    })?;

    // 预解析并校验 manifest.json
    let manifest_bytes = read_zip_entry_limited(&mut archive, manifest_entry_idx, 256 * 1024)?;
    let manifest_text = String::from_utf8(manifest_bytes)
        .map_err(|_| PluginError::Manifest("manifest.json is not valid UTF-8".to_string()))?;
    let manifest = PluginManifest::parse(&manifest_text)?;

    let expected_entry = normalize_entry_rel(&manifest.entry);
    let has_entry_script = normalized_files
        .iter()
        .any(|(_, rel)| rel == &expected_entry);
    if !has_entry_script {
        return Err(PluginError::Manifest(format!(
            "plugin zip missing declared entry script `{}`",
            manifest.entry
        )));
    }

    // 原子落盘到临时 staging 目录再切换至 `<install_root>/<manifest.id>`
    std::fs::create_dir_all(install_root)?;
    let staging_name = format!(".staging-{}-{}", manifest.id, uuid::Uuid::new_v4());
    let staging_dir = install_root.join(&staging_name);
    std::fs::create_dir_all(&staging_dir)?;

    let mut extracted_bytes: u64 = 0;
    let extract_res: PluginResult<()> = (|| {
        for (idx, rel) in &normalized_files {
            let dest = staging_dir.join(rel);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let remaining = MAX_PLUGIN_EXTRACTED_BYTES.saturating_sub(extracted_bytes);
            let bytes = read_zip_entry_limited(&mut archive, *idx, remaining)?;
            extracted_bytes = extracted_bytes.saturating_add(bytes.len() as u64);
            std::fs::write(&dest, bytes)?;
        }
        Ok(())
    })();

    if let Err(err) = extract_res {
        let _ = std::fs::remove_dir_all(&staging_dir);
        return Err(err);
    }

    let final_dir = install_root.join(&manifest.id);
    if final_dir.exists() {
        let backup_dir =
            install_root.join(format!(".backup-{}-{}", manifest.id, uuid::Uuid::new_v4()));
        std::fs::rename(&final_dir, &backup_dir)?;
        if let Err(err) = std::fs::rename(&staging_dir, &final_dir) {
            let _ = std::fs::rename(&backup_dir, &final_dir);
            let _ = std::fs::remove_dir_all(&staging_dir);
            return Err(PluginError::Io(format!("replace plugin dir failed: {err}")));
        }
        let _ = std::fs::remove_dir_all(&backup_dir);
    } else if let Err(err) = std::fs::rename(&staging_dir, &final_dir) {
        let _ = std::fs::remove_dir_all(&staging_dir);
        return Err(PluginError::Io(format!("commit plugin dir failed: {err}")));
    }

    Ok(manifest)
}

/// 安全移除已安装的插件目录（校验目录位于配置的插件根目录之内，防止误删任意路径）。
///
/// # 参数
/// - `plugin_dir`：待删除插件目录路径
/// - `allowed_roots`：宿主机配置的插件父目录列表
///
/// # 返回值
/// - `PluginResult<()>`：删除结果
pub fn remove_plugin_dir_safely(plugin_dir: &Path, allowed_roots: &[PathBuf]) -> PluginResult<()> {
    let canonical_target = plugin_dir.canonicalize()?;
    let inside_allowed = allowed_roots.iter().any(|root| {
        root.canonicalize().is_ok_and(|canonical_root| {
            canonical_target.starts_with(&canonical_root) && canonical_target != canonical_root
        })
    });
    if !inside_allowed {
        return Err(PluginError::Permission(
            "plugin directory is outside configured plugin roots".to_string(),
        ));
    }
    std::fs::remove_dir_all(&canonical_target)?;
    Ok(())
}

fn sanitize_zip_rel_path(raw: &str) -> PluginResult<PathBuf> {
    let path = Path::new(raw);
    if path.is_absolute() {
        return Err(PluginError::Manifest(format!(
            "plugin zip forbids absolute path: {raw}"
        )));
    }
    let mut clean = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(PluginError::Manifest(format!(
                    "plugin zip forbids path traversal: {raw}"
                )));
            }
        }
    }
    Ok(clean)
}

fn is_ignored_archive_artifact(rel: &Path) -> bool {
    rel.components().any(|comp| {
        comp.as_os_str()
            .to_str()
            .is_some_and(|s| s == "__MACOSX" || s == ".DS_Store")
    })
}

fn detect_single_top_dir(entries: &[(usize, PathBuf, bool)]) -> Option<PathBuf> {
    let has_root_manifest = entries
        .iter()
        .any(|(_, rel, is_dir)| !*is_dir && rel == Path::new("manifest.json"));
    if has_root_manifest {
        return None;
    }
    let mut single_top: Option<std::ffi::OsString> = None;
    for (_, rel, _) in entries {
        let Some(Component::Normal(first)) = rel.components().next() else {
            return None;
        };
        match &single_top {
            None => single_top = Some(first.to_os_string()),
            Some(existing) if existing == first => {}
            Some(_) => return None,
        }
    }
    single_top.map(PathBuf::from)
}

fn normalize_entry_rel(entry: &str) -> PathBuf {
    let mut clean = PathBuf::new();
    for comp in Path::new(entry.trim()).components() {
        if let Component::Normal(part) = comp {
            clean.push(part);
        }
    }
    clean
}

fn read_zip_entry_limited(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    idx: usize,
    max_bytes: u64,
) -> PluginResult<Vec<u8>> {
    let mut entry = archive
        .by_index(idx)
        .map_err(|err| PluginError::Manifest(format!("open zip entry failed: {err}")))?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = entry
            .read(&mut chunk)
            .map_err(|err| PluginError::Manifest(format!("read zip entry failed: {err}")))?;
        if n == 0 {
            break;
        }
        if (buf.len() as u64).saturating_add(n as u64) > max_bytes {
            return Err(PluginError::Manifest(format!(
                "plugin zip entry exceeds size limit ({max_bytes} bytes)"
            )));
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    Ok(buf)
}
