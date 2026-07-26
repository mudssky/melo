# 设计：Stream 韧性

## 客户端
load 错误 → 有限次重试 → 错误条

## 服务端
保持 Range；可选后续 `?max_bitrate=`

## 指标
不强制；可 log 失败次数
