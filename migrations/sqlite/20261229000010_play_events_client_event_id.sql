-- 为离线播放事件补报增加客户端唯一幂等键（桌面端断网记账、重连批量补报绝不重复计次）
ALTER TABLE play_events ADD COLUMN client_event_id TEXT;

CREATE UNIQUE INDEX IF NOT EXISTS idx_play_events_client_event_id
    ON play_events(client_event_id)
    WHERE client_event_id IS NOT NULL;
