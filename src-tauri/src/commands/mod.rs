//! IPC 命令层：只做参数校验与状态编排，具体实现下沉到 serial / storage。

pub mod config;
pub mod fonts;
pub mod ports;
pub mod session;

pub use config::*;
pub use fonts::*;
pub use ports::*;
pub use session::*;
