;; melo-plugin-timestamp-template
;; 最小 organize_match 示例：忽略输入细节，返回固定 JSON 目标路径。
;; ABI：
;;   memory
;;   melo_alloc(i32) -> i32
;;   melo_dealloc(i32, i32)
;;   organize_match(i32, i32) -> i64  (high=ptr, low=len)

(module
  (memory (export "memory") 1)

  ;; bump 指针，避开 data 段
  (global $bump (mut i32) (i32.const 128))

  ;; 固定输出 JSON（50 字节）
  ;; {"target_path":"timestamp-template/organized.mp3"}
  (data (i32.const 0)
    "{\"target_path\":\"timestamp-template/organized.mp3\"}")
  (func (export "melo_alloc") (param $n i32) (result i32)
    (local $p i32)
    (local.set $p (global.get $bump))
    (global.set $bump (i32.add (global.get $bump) (local.get $n)))
    ;; 简单越界：超过 60KiB 返回 0
    (if (i32.gt_u (global.get $bump) (i32.const 61440))
      (then (return (i32.const 0))))
    (local.get $p)
  )

  (func (export "melo_dealloc") (param $p i32) (param $n i32)
    ;; bump allocator：no-op
  )

  (func (export "organize_match") (param $in_ptr i32) (param $in_len i32) (result i64)
    ;; 忽略输入，返回 data 段中的固定 JSON
    ;; packed = (ptr << 32) | len ; ptr=0, len=50
    (i64.or
      (i64.shl (i64.extend_i32_u (i32.const 0)) (i64.const 32))
      (i64.extend_i32_u (i32.const 50))
    )
  )
)
