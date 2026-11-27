//! 非串口会话后端：本地 ConPTY 与 SSH。
//!
//! 两者共享 `SharedSession` 提供的事件通道、日志句柄、计数器与停止标记。

pub mod common;
pub mod local;
pub mod ssh;
pub mod ssh_config;

pub use common::{Ask, Event, SharedSession};
pub use local::{wsl_distros, LocalShell, ShellProgram};
pub use ssh::SshSession;
pub use ssh_config::{
    current_user, resolve_target, ResolvedTarget, SshAlias, SshConfigFile,
};
