# SSH 与本地 Shell 会话方案

- 日期：2026-11-27
- 分支：`feat/ssh-shell`
- 状态：已实施

## 1. 目标

SerialTool 从“串口调试终端”扩展为“串口 / SSH / 本地 shell 统一的终端工具”。三种会话共享同一套终端渲染、搜索、高亮、快捷命令、日志保存与时间戳。

## 2. 范围

做：

1. SSH 客户端会话，纯 Rust 实现（russh），不依赖外部 `ssh.exe`
2. 本地 shell 会话：PowerShell 7、Windows PowerShell、WSL 发行版
3. SSH 认证：私钥、密码、读取 `~/.ssh/config` 别名
4. 三种会话在配置列表、标签栏、日志目录、状态栏上的统一呈现

不做：

- 端口转发、SFTP、ssh-agent、ProxyJump、X11
- 自动重连、密码/口令持久化
- cmd.exe 会话

## 3. 现状

- `crates/serial-core/src/session.rs`：`Session` 直接持有串口句柄，读写线程、事件通道、日志句柄都在内部。
- `apps/serialtool-native/src/main.rs`：`Tab.session: Option<Session>`，连接、收发、日志、DTR/RTS 都直接调用串口类型。
- `crates/serial-core/src/model.rs`：`Profile` 只有串口字段，`port_name` 同时用作日志目录名。
- `apps/serialtool-native/src/terminal.rs`：终端网格已有 `TermSize { lines, columns }`，尺寸变化时重建 VT 网格；PTY 和 SSH 可以直接复用这个尺寸。

## 4. 总体架构

```
apps/serialtool-native
  Tab
   └── SessionBackend（枚举）
        ├── Serial(serial_core::Session)      串口 / 演示设备
        ├── Pty(shell_core::LocalShell)       本地 shell（ConPTY）
        └── Ssh(shell_core::SshSession)       SSH

crates/serial-core    串口会话 + 公共文本/日志/模型（基本不动）
crates/shell-core     本地 ConPTY + SSH（新增）
```

依赖方向：`shell-core` 依赖 `serial-core`，复用 `SessionLogger`、`ByteDecoder`、`now_ms`、`Counters`、`SessionWaker`；应用同时依赖两者。

`serial-core` 的 `Session`、`SessionEvent`、串口路径保持不变，避免影响现有功能。

## 5. 数据模型

`Profile` 新增三个字段，全部带 serde 默认值，现有 `profiles.json` 可原样读取：

```rust
#[serde(default = "default_kind")]
pub kind: String,                 // serial（默认）| ssh | shell
#[serde(default)]
pub ssh: Option<SshOptions>,
#[serde(default)]
pub shell: Option<ShellOptions>,
```

```rust
pub struct SshOptions {
    pub host: String,             // 别名或主机名
    pub port: u16,                // 0 表示默认 22
    pub user: String,             // 空表示当前用户
    pub identity_file: String,    // 空表示自动查找
}

pub struct ShellOptions {
    pub program: String,          // pwsh | powershell | wsl
    pub distro: String,           // 仅 wsl 使用，空表示默认发行版
}
```

`port_name` 继续作为“目标标识”，同时用于日志目录与标签回退名：

| 类型 | port_name 取值 |
| --- | --- |
| serial | `COM6` 等端口名 |
| ssh | `user@host`；用户为空时用 `host` |
| shell | `pwsh`、`powershell`、`wsl:Ubuntu` |

`SessionLogger::create` 已有的 `safe_component` 会把 `@`、`:` 转成 `_`，日志目录不需要额外改动。

## 6. shell-core 设计

### 6.1 目录

```
crates/shell-core/
    Cargo.toml
    src/lib.rs
    src/common.rs        两种后端共用的事件、日志、计数、停止标记
    src/local.rs         ConPTY 本地 shell
    src/ssh.rs           SSH 会话
    src/ssh_config.rs    ~/.ssh/config 别名解析
```

### 6.2 公共会话设施

```rust
pub enum Event {
    Data { text: String },
    Closed { message: Option<String>, error: bool },
    Ask(Ask),
}
```

`Ask` 只在 SSH 出现，UI 弹窗后通过回复通道返回：

```rust
pub enum Ask {
    HostKey {
        host: String,
        fingerprint: String,
        changed: bool,                  // true = 已记录但指纹变化
        reply: mpsc::Sender<bool>,      // true = 信任并写入 known_hosts
    },
    Passphrase {
        path: String,
        reply: mpsc::Sender<String>,
    },
    Password {
        user: String,
        host: String,
        reply: mpsc::Sender<String>,
    },
}
```

`SharedSession` 持有事件接收端、`Arc<Mutex<Option<SessionLogger>>>`、`Arc<Counters>`、`Arc<AtomicBool>`，提供：

- `drain() -> Vec<Event>`、`try_recv()`
- `start_recording / stop_recording / is_recording / recording_info`
- `request_stop()`

日志句柄由后端读线程写入（与串口读线程同样的模式），UI 线程只负责启停。

### 6.3 本地 shell（ConPTY）

依赖 `portable-pty` 0.9。

启动命令：

| program | 命令 |
| --- | --- |
| pwsh | `pwsh.exe -NoLogo` |
| powershell | `powershell.exe -NoLogo` |
| wsl | `wsl.exe -d <distro> --cd ~`；distro 为空时用 `wsl.exe` |

- 探测：`where pwsh` 或 `%ProgramFiles%\PowerShell\7\pwsh.exe`；`wsl.exe -l -q` 读取发行版列表。WSL 输出是 UTF-16LE，按 UTF-16 解码并过滤空行。
- 环境变量：`TERM=xterm-256color`、`COLORTERM=truecolor`。
- 读取：`master.try_clone_reader()` 放到线程，循环读 → `logger.write_raw` → UTF-8 解码 → `Event::Data`。
- 写入：`master.take_writer()` 由 UI 线程直接写（`Mutex<Box<dyn Write + Send>>`）。
- 尺寸：`master.resize(PtySize { rows, cols, .. })`，由应用层在终端网格尺寸变化时调用。
- 退出：`child.kill()`，销毁 master，join 线程。

进程树清理：创建 Windows Job Object，设置 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`，把子进程加入。关闭标签时杀 job，避免 WSL / PowerShell 的子进程残留。`shell-core` 增加 `windows-sys` 依赖（`Win32_System_JobObjects`、`Win32_System_Threading`、`Win32_Foundation`）。

### 6.4 SSH

依赖 `russh` 0.65 + `tokio` 1 + `ssh2-config` 0.9 + `dirs` 7。

线程模型：每个 SSH 会话一个命名线程 `ssh-{session_id}`，线程内建 `tokio::runtime::Builder::new_current_thread()` 运行时，所有 russh 调用都在这个线程里。

出站命令走 mpsc：

```rust
enum Cmd {
    Data(Vec<u8>),
    Resize(u16, u16),   // cols, rows
    Close,
}
```

连接流程：

1. 解析目标：显式 `host / port / user` 优先；`host` 命中 `~/.ssh/config` 别名时补齐未填字段；端口默认 22，用户默认当前用户。
2. `tokio::time::timeout(15s, tokio::net::TcpStream::connect(...))`，随后 `russh::client::connect_stream`；超时只覆盖建连，不覆盖主机密钥确认。超时与拒绝分别给出中文提示。
3. 握手时 `Handler::check_server_key` 比对 `%USERPROFILE%\.ssh\known_hosts`：
   - 未知主机：发送 `Ask::HostKey { changed: false }`，用户确认后写入 known_hosts
   - 已记录但密钥变化：发送 `Ask::HostKey { changed: true }`，UI 只显示错误、不提供继续按钮，连接失败
   - 一致：继续
4. 认证顺序：
   1) 指定私钥文件；否则依次尝试 `~/.ssh/id_ed25519`、`id_rsa`、`id_ecdsa`
   2) 加密私钥发送 `Ask::Passphrase`，用户取消则跳过该密钥
   3) 全部密钥失败后发送 `Ask::Password`；用户取消则断开
5. 开 session channel → `request_pty("xterm-256color", cols, rows, 0, 0, &[])` → `request_shell`。
6. 收发循环：

```rust
tokio::select! {
    msg = channel.wait() => { /* Data / ExtendedData / Eof / Close → Event */ }
    cmd = cmd_rx.recv() => { /* Data → channel.data；Resize → window_change */ }
}
```

7. 断开：发送 `Close`，`channel.close()`，以 2 秒超时 join 线程。

连接配置：keepalive 30 秒，inactivity timeout 关闭（由 keepalive 保活），主机密钥算法使用 russh 默认集。

`known_hosts` 的哈希条目（`|1|...`）由 `russh::keys` 的校验接口处理；实施时按 0.65 的实际函数名接入，并在单元测试里覆盖明文与哈希两种条目。

### 6.5 ~/.ssh/config

`ssh2-config` 0.9 解析文件，`query(alias)` 取 `host_name / port / user / identity_file`。

- 只支持 Host、HostName、Port、User、IdentityFile 及通配匹配
- `Include`、`ProxyJump`、`Match` 不处理
- 解析失败不影响手动填写：对话框只做下拉提示，连接时以下拉选中值为准

## 7. 应用层改动

### 7.1 SessionBackend

```rust
enum SessionBackend {
    Serial(serial_core::Session),
    Pty(shell_core::LocalShell),
    Ssh(shell_core::SshSession),
}
```

统一方法：`drain / try_recv / send_bytes / send_text / send_hex / resize / start_recording / stop_recording / is_recording / recording_info / disconnect`。

串口专属方法不走枚举：DTR/RTS 控件只在 `Serial` 分支显示，直接匹配变体调用。

### 7.2 Tab

- `session: Option<SessionBackend>`
- `connect()` 按 `profile.kind` 构造对应后端；连接成功的提示文案区分类型（`已连接 COM6 @ 115200 波特` / `已连接 SSH user@host` / `已打开 PowerShell 7`）
- `poll()` 处理 `Event`；`Ask` 存入 `pending_ask`，渲染认证弹窗
- 每个会话维护 `last_pty_size: Option<(u16, u16)>`，终端渲染后比较 `TerminalView::term_size()`，变化时调用 `backend.resize`

### 7.3 终端

`TerminalView` 增加只读方法：

```rust
pub fn term_size(&self) -> (u16, u16);
```

返回 `(columns, lines)`，UI 首次显示后 PTY 从默认尺寸变为实际尺寸。

## 8. UI 改动

- 左侧“新建连接”先选类型：串口 / SSH / 本地终端；已有配置列表按类型显示图标与副标题（主机名或 shell 名）
- SSH 配置面板：`~/.ssh/config` 别名下拉、主机、端口、用户、私钥文件（文件选择框）
- 本地终端面板：shell 类型下拉（PowerShell 7 / Windows PowerShell / WSL），选择 WSL 时再选发行版
- 认证弹窗（标签内模态）：主机指纹确认、私钥口令、密码；输入框密码隐藏，回车提交、Esc 取消
- 非串口会话隐藏：波特率、数据位、校验、流控、DTR/RTS、编码
- 保留：发送框（文本/HEX、结尾符）、快捷命令、搜索、高亮、右键菜单、日志保存

## 9. 日志与编码

- 本地 shell 与 SSH 固定 UTF-8，忽略 `profile.encoding`
- 日志继续用 `SessionLogger`，目录 `record/<目标>/`，文件名 `<目标>-<开始时间>`
- raw 模式写入后端原始字节（PTY 输出 / SSH channel 数据），text 模式沿用现有的清洗与时间戳
- 日志保存入口、状态栏显示逻辑不变

## 10. 错误处理

| 场景 | 提示 | 后续 |
| --- | --- | --- |
| 本地进程启动失败 | `无法启动 PowerShell 7: <原因>` | 会话不建立 |
| WSL 发行版不存在 | `未找到 WSL 发行版: <名称>` | 会话不建立 |
| SSH 连接超时 | `连接 <host> 超时` | 会话不建立 |
| SSH 连接被拒绝 | `无法连接 <host>:<port>: <原因>` | 会话不建立 |
| 主机密钥变化 | `主机 <host> 的主机密钥与 known_hosts 记录不一致` | 拒绝连接 |
| 私钥加载失败 | `无法加载私钥 <path>: <原因>` | 尝试下一个密钥 |
| 口令/密码取消 | 无弹窗残留 | 继续下一个认证方式或断开 |
| 密码错误 | `认证失败: 用户名或密码错误` | 断开，可手动重连 |
| 远端关闭 | `连接已断开` | 标签保留，可再次连接 |

所有错误同时以终端标记行显示（沿用 `Tab::marker_error`）。

## 11. 测试与验收

### 单元测试

- `serial-core`：旧 `profiles.json`（无 `kind`）解析为串口；新字段往返序列化
- `shell-core`：SSH 目标解析（显式字段 > 别名 > 默认值）、`~/.ssh/config` 通配匹配、WSL 列表 UTF-16LE 解析、命令构建
- `shell-core`：`known_hosts` 明文与哈希条目校验（若接口可在无网络环境单测）
- `shell-core`（`#[cfg(windows)]`）：ConPTY 启动 `cmd.exe /c echo hello`，能读到输出并正常退出

### 手工验收

1. 打开 PowerShell 7 会话，执行 `dir`，输出、颜色、清屏正常
2. 拖动窗口宽度，PowerShell 提示符与 `vim` 按新列宽重排
3. 打开 WSL 发行版，`htop`、`vim`、`ls --color` 正常，Ctrl+C 生效
4. SSH 私钥登录（无口令）成功；带口令私钥弹窗一次后成功
5. SSH 密码登录成功；错误密码提示后断开
6. 首次连接未知主机弹指纹，确认后写入 known_hosts；再次连接不再弹窗
7. 手工改 known_hosts 里的密钥后连接被拒绝，提示不一致
8. `~/.ssh/config` 别名带出主机、端口、用户、私钥
9. 三种会话的日志保存、搜索、高亮、快捷命令、复制粘贴、清屏全部可用
10. 关闭标签后任务管理器无残留 `ssh.exe` / `wsl.exe` / `pwsh.exe` 子进程
11. 原有串口会话、演示设备（`--demo`）行为不变

### 验收标准

- 三种会话都能独立打开、切换、关闭，互不干扰
- 现有配置无需迁移即可启动，串口功能无回归
- `cargo test` 全绿，`cargo build --release` 通过

## 12. 实施步骤

### 步骤 1：模型与骨架（半天）

文件：`crates/serial-core/src/model.rs`、`apps/serialtool-native/Cargo.toml`、`crates/shell-core/`（空壳）、`apps/serialtool-native/src/main.rs`

- 扩展 `Profile`，补 serde 默认值与单测
- 新建 `shell-core`，定义 `Event / Ask / SharedSession`
- 应用层加 `SessionBackend`，`Serial` 分支先接通
- 验证：串口与 demo 行为不变，`cargo test` 通过

### 步骤 2：本地 shell（1 天）

文件：`crates/shell-core/src/local.rs`、`apps/serialtool-native/src/dialogs.rs`、`src/main.rs`、`src/terminal.rs`

- ConPTY 打开、读写、resize、Job Object 清理
- PowerShell / WSL 探测与启动参数
- 新建会话对话框、侧栏类型图标、隐藏串口专属控件
- 验证：手工验收第 1、2、3、10 条

### 步骤 3：SSH 连接与认证（2 天）

文件：`crates/shell-core/src/ssh.rs`、`apps/serialtool-native/src/main.rs`、新增 `src/auth_dialog.rs`

- tokio 线程、russh 连接、PTY、收发与 resize
- known_hosts 校验与写入
- 私钥 / 口令 / 密码认证与弹窗
- 验证：手工验收第 4、5、6、7 条

### 步骤 4：ssh config 别名（半天）

文件：`crates/shell-core/src/ssh_config.rs`、`apps/serialtool-native/src/dialogs.rs`

- 别名列表、字段补齐与覆盖优先级
- 验证：手工验收第 8 条

### 步骤 5：收尾（1 天）

- 错误文案统一、日志与状态栏核对
- 单测补齐、README 更新（功能表、技术栈、目录结构）
- 验证：手工验收第 9、11 条，`cargo build --release`

总工期约 5 个工作日。

## 13. 风险

| 风险 | 影响 | 应对 |
| --- | --- | --- |
| russh 0.65 接口与文档不一致 | SSH 模块返工 | 先写最小连接样例跑通再展开；锁定版本 |
| known_hosts 哈希条目匹配 | 部分用户主机校验失败 | 优先用 `russh::keys` 内置校验；单测覆盖两种格式 |
| WSL 输出编码为 UTF-16LE | 发行版列表乱码 | 按 UTF-16 解码，过滤 BOM 与空行 |
| 子进程残留 | 关闭标签后仍有 ssh/wsl 进程 | Job Object + `KILL_ON_JOB_CLOSE` |
| 依赖体积与编译时间 | exe 增大、首次构建变慢 | russh ring + rsa 特性、tokio 只开所需 feature；预期 exe 增 2–4MB |
| ConPTY 不可用 | 老系统无法开本地终端 | 项目目标为 Windows 11，检测失败时给出明确错误 |

## 14. 依赖

| crate | 版本 | 用途 |
| --- | --- | --- |
| russh | 0.65.4（ring 后端） | SSH |
| tokio | 1.54 | 异步运行时（`rt`、`net`、`time`、`sync`、`macros`） |
| ssh2-config | 0.9.0 | `~/.ssh/config` 解析 |
| portable-pty | 0.9.0 | ConPTY |
| dirs | 7 | 用户主目录 |
| windows-sys | 0.61 | Job Object 与进程句柄（`Win32_System_JobObjects`） |

本机 Rust 1.96.0，满足所有依赖的 MSRV。
