//! 编译时写入构建时间，供设置页「关于」显示。

use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    println!("cargo:rustc-env=BUILD_TIME_UNIX={seconds}");
}
