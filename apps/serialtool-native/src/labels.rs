use eframe::egui;
use serial_core::Profile;

use crate::theme;

pub(crate) fn shell_label(profile: &Profile) -> String {
    let options = profile.shell.clone().unwrap_or_default();
    match options.program.as_str() {
        "powershell" => "Windows PowerShell".into(),
        "wsl" => {
            let distro = options.distro.trim();
            if distro.is_empty() {
                "WSL".into()
            } else {
                format!("WSL {distro}")
            }
        }
        _ => "PowerShell 7".into(),
    }
}

pub(crate) fn status_target(profile: &Profile) -> String {
    match profile.kind.as_str() {
        "shell" => format!("本地终端 · {}", shell_label(profile)),
        "ssh" => format!("SSH · {}", profile.port_name),
        _ => format!("{} @ {}", profile.port_name, profile.baud_rate),
    }
}

pub(crate) fn profile_subtitle(profile: &Profile) -> String {
    match profile.kind.as_str() {
        "shell" => format!("本地终端 · {}", shell_label(profile)),
        "ssh" => format!("SSH · {}", profile.port_name),
        _ => format!(
            "{} · {} · {}{}{}",
            if profile.port_name.is_empty() {
                "未选择端口"
            } else {
                profile.port_name.as_str()
            },
            profile.baud_rate,
            profile.data_bits,
            parity_letter(&profile.parity),
            profile.stop_bits
        ),
    }
}

pub(crate) fn kind_badge(profile: &Profile) -> (&'static str, egui::Color32) {
    match profile.kind.as_str() {
        "shell" => ("SH", theme::amber()),
        "ssh" => ("SSH", theme::sky()),
        _ => ("COM", theme::accent()),
    }
}

pub(crate) fn parity_letter(value: &str) -> &'static str {
    match value {
        "odd" => "O",
        "even" => "E",
        _ => "N",
    }
}

pub(crate) fn format_bytes(value: u64) -> String {
    if value >= 1_048_576 {
        format!("{:.1} MB", value as f64 / 1_048_576.0)
    } else if value >= 1024 {
        format!("{:.1} KB", value as f64 / 1024.0)
    } else {
        format!("{value} B")
    }
}

