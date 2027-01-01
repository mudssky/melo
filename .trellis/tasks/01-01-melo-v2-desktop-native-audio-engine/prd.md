# 抽取共享 melo-audio-engine 并落地桌面端三模式播放架构

## Goal

将纯 Rust 音频引擎抽取为共享 crate 内嵌至 src-tauri，使桌面端在远端模式停用本地 sidecar 时依然拥有原生高音质播放，并拆分桌面原生/浏览器/远端主机三模式出声。
