// 发布版 Windows 下隐藏额外控制台窗口，请勿删除。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    melo_desktop_lib::run();
}
