;; Accept 204 or a response whose media type is application/json.
(module
  (import "rustsomnia" "media_type_byte" (func $byte (param i32) (result i32)))
  (memory 1)
  (data (i32.const 0) "application/json")
  (func (export "rustsomnia_check_v1") (param $status i32) (param $length i32) (result i32)
    (local $i i32)
    (if (i32.eq (local.get $status) (i32.const 204)) (then (return (i32.const 0))))
    (if (i32.ne (local.get $length) (i32.const 16)) (then (return (i32.const 1))))
    (loop $compare
      (if (i32.ne (call $byte (local.get $i)) (i32.load8_u (local.get $i)))
        (then (return (i32.const 1))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br_if $compare (i32.lt_u (local.get $i) (local.get $length))))
    (i32.const 0)))
