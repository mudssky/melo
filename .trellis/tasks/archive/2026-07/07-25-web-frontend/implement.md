# WebUI 伞形 — 执行顺序

1. start `07-25-web-scaffold` 并合并  
2. `web-library`  
3. `web-playlist-queue`  
4. `web-player-shell`  
5. `web-settings-i18n`  
6. 伞形验收：README 一节 + qa  

并行：后端 `queue-persistence` / `ws-library-playlist-broadcast` 不阻塞 scaffold。
