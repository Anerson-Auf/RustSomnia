//! gpui-component calls paste!, while rav1e uses both paste! and item!.
#![no_std]
pub use pastey::{item, paste};

#[test]
fn both_macro_entry_points_expand_identifiers() {
    item! { const [<SCREEN _SIZE>]: usize = 64; }
    paste! { assert_eq!([<screen_size:upper>], 64); }
}
