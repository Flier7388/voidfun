//! Thin binary wrapper: makepad-platform's `app_main!` macro expands to
//! a `pub fn app_main()` rather than a `fn main()`, so the real entry
//! point lives in the library and this only forwards to it.

fn main() {
    matrix_ui::run();
}
