/// 返回侧边栏的默认栏目列表。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Vec<&'static str>`：按 `ViewKind::all()` 顺序的标题
pub fn sections() -> Vec<&'static str> {
    crate::tui::view::ViewKind::all()
        .iter()
        .map(|view| view.title())
        .collect()
}

/// 返回当前激活视图在侧边栏中的下标。
///
/// # 参数
/// - `active`：当前视图
///
/// # 返回值
/// - `usize`：侧边栏高亮下标
pub fn active_index(active: crate::tui::view::ViewKind) -> usize {
    active.index()
}
