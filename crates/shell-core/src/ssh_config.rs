use std::collections::HashSet;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use serial_core::SshOptions;
use ssh2_config::{ParseRule, SshConfig};

/// `~/.ssh/config` 里的一个可直选别名。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SshAlias {
    pub alias: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub identity_file: String,
}

pub struct SshConfigFile {
    inner: SshConfig,
}

impl SshConfigFile {
    pub fn load_default() -> Option<Self> {
        let path = dirs::home_dir()?.join(".ssh").join("config");
        Self::load(&path)
    }

    pub fn load(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        Self::from_text(&text)
    }

    pub fn from_text(text: &str) -> Option<Self> {
        let mut reader = Cursor::new(text.as_bytes());
        SshConfig::default()
            .parse(&mut reader, ParseRule::ALLOW_UNKNOWN_FIELDS)
            .ok()
            .map(|inner| Self { inner })
    }

    /// 按 OpenSSH 规则查询别名；未命中具体规则时返回 Host * 的默认值。
    pub fn query(&self, alias: &str) -> Option<SshAlias> {
        let params = self.inner.query(alias);
        let host = params
            .host_name
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| alias.to_string());
        let user = params.user.clone().unwrap_or_default();
        let identity_file = params
            .identity_file
            .as_ref()
            .and_then(|files| files.first())
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        Some(SshAlias {
            alias: alias.to_string(),
            host,
            port: params.port.unwrap_or(22),
            user,
            identity_file,
        })
    }

    /// 配置里可直接展示的 Host 别名，跳过通配与默认段。
    pub fn aliases(&self) -> Vec<SshAlias> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for host in self.inner.get_hosts() {
            for clause in &host.pattern {
                if clause.negated {
                    continue;
                }
                let pattern = clause.pattern.trim();
                if pattern.is_empty()
                    || pattern.contains('*')
                    || pattern.contains('?')
                    || !seen.insert(pattern.to_string())
                {
                    continue;
                }
                if let Some(alias) = self.query(pattern) {
                    out.push(alias);
                }
            }
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedTarget {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub identity_file: Option<PathBuf>,
}

impl ResolvedTarget {
    /// 目标标识，用作日志目录与标签回退名。
    pub fn identifier(&self) -> String {
        if self.user.trim().is_empty() {
            self.host.clone()
        } else {
            format!("{}@{}", self.user, self.host)
        }
    }

    /// 带非默认端口的显示名。
    pub fn label(&self) -> String {
        if self.port == 22 {
            self.identifier()
        } else {
            format!("{}:{}", self.identifier(), self.port)
        }
    }
}

/// 显式字段 > ssh config 别名 > 默认值。
pub fn resolve_target(
    ssh: &SshOptions,
    config: Option<&SshConfigFile>,
    current_user: &str,
) -> Result<ResolvedTarget, String> {
    let alias = ssh.host.trim();
    if alias.is_empty() {
        return Err("请填写 SSH 主机".into());
    }
    let params = match config.and_then(|config| config.query(alias)) {
        Some(params) => params,
        None => SshAlias {
            alias: alias.into(),
            host: alias.into(),
            port: 22,
            ..Default::default()
        },
    };
    let host = if params.host.trim().is_empty() {
        alias.to_string()
    } else {
        params.host
    };
    let port = if ssh.port != 0 {
        ssh.port
    } else if params.port != 0 {
        params.port
    } else {
        22
    };
    let user = if !ssh.user.trim().is_empty() {
        ssh.user.trim().to_string()
    } else if !params.user.trim().is_empty() {
        params.user
    } else if current_user.trim().is_empty() {
        "root".into()
    } else {
        current_user.trim().to_string()
    };
    let identity_file = if !ssh.identity_file.trim().is_empty() {
        Some(PathBuf::from(ssh.identity_file.trim()))
    } else if !params.identity_file.trim().is_empty() {
        Some(PathBuf::from(params.identity_file))
    } else {
        None
    };
    Ok(ResolvedTarget {
        host,
        port,
        user,
        identity_file,
    })
}

pub fn current_user() -> String {
    std::env::var("USERNAME")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            std::env::var("USER")
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
Host dev
    HostName 10.0.0.5
    User root
    Port 2222
    IdentityFile ~/.ssh/id_dev

Host *.example.com
    User admin

Host *
    User default
    Port 2022
";

    fn sample() -> SshConfigFile {
        SshConfigFile::from_text(SAMPLE).expect("解析 ssh config 失败")
    }

    #[test]
    fn aliases_list_literal_hosts_only() {
        let config = sample();
        let aliases = config.aliases();
        assert_eq!(aliases.len(), 1);
        let alias = &aliases[0];
        assert_eq!(alias.alias, "dev");
        assert_eq!(alias.host, "10.0.0.5");
        assert_eq!(alias.port, 2222);
        assert_eq!(alias.user, "root");
        assert!(alias.identity_file.ends_with("id_dev"));
    }

    #[test]
    fn wildcard_hosts_are_queried() {
        let config = sample();
        let alias = config.query("a.example.com").expect("未命中通配主机");
        assert_eq!(alias.user, "admin");
        assert_eq!(alias.host, "a.example.com");
        assert_eq!(alias.port, 2022);
    }

    #[test]
    fn explicit_fields_override_alias() {
        let config = sample();
        let ssh = serial_core::SshOptions {
            host: "dev".into(),
            port: 2200,
            user: "me".into(),
            identity_file: "C:/keys/custom".into(),
            ..Default::default()
        };
        let target = resolve_target(&ssh, Some(&config), "tester").unwrap();
        assert_eq!(target.host, "10.0.0.5");
        assert_eq!(target.port, 2200);
        assert_eq!(target.user, "me");
        assert_eq!(
            target.identity_file.unwrap().to_string_lossy(),
            "C:/keys/custom"
        );
    }

    #[test]
    fn alias_fills_empty_fields() {
        let config = sample();
        let ssh = serial_core::SshOptions {
            host: "dev".into(),
            ..Default::default()
        };
        let target = resolve_target(&ssh, Some(&config), "tester").unwrap();
        assert_eq!(target.host, "10.0.0.5");
        assert_eq!(target.port, 2222);
        assert_eq!(target.user, "root");
        assert!(target.identity_file.is_some());
    }

    #[test]
    fn literal_host_uses_defaults() {
        let ssh = serial_core::SshOptions {
            host: "127.0.0.1".into(),
            ..Default::default()
        };
        let target = resolve_target(&ssh, None, "tester").unwrap();
        assert_eq!(target.host, "127.0.0.1");
        assert_eq!(target.port, 22);
        assert_eq!(target.user, "tester");
        assert!(target.identity_file.is_none());
    }

    #[test]
    fn empty_host_is_rejected() {
        let ssh = serial_core::SshOptions::default();
        assert!(resolve_target(&ssh, None, "tester").is_err());
    }

    #[test]
    fn target_identifier_uses_user_and_host() {
        let target = ResolvedTarget {
            host: "10.0.0.5".into(),
            port: 2222,
            user: "root".into(),
            identity_file: None,
        };
        assert_eq!(target.identifier(), "root@10.0.0.5");
        assert_eq!(target.label(), "root@10.0.0.5:2222");
    }
}
