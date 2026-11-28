//! The `triton-code` command.

fn main() {
    println!("{} {}", triton_code::look::NAME, env!("CARGO_PKG_VERSION"));
    println!("{}", triton_code::look::NOTICE);
}
