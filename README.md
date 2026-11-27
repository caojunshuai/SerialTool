# SerialTool

Windows 串口 / SSH / 本地终端调试工具，Rust 原生桌面应用。

三种会话共用同一套终端渲染、搜索、高亮、快捷命令与日志保存：对端是 shell 就能直接敲命令，不是终端就只读看日志。
每行左侧有独立时间戳列，日志文本按规则给级别、数字、HEX、IP、MAC 等着色。

界面：左侧是连接配置和快捷发送，已打开的会话在顶部标签栏切换，点配置即打开会话，可同时打开多个。

## 功能

| 功能 | 说明 |
| --- | --- |
| 多会话 | 每个标签独立串口 / SSH / 本地终端、终端缓冲与搜索状态，切走再切回不丢日志 |
| SSH | 纯 Rust 实现（russh），支持私钥、带口令私钥与密码认证；首次连接确认主机指纹并写入 known_hosts |
| SSH 配置 | 读取 `~/.ssh/config` 别名，带出主机、端口、用户与私钥 |
| 本地终端 | ConPTY 启动 PowerShell 7、Windows PowerShell 或 WSL 发行版，关闭标签时清理子进程树 |
| 终端 | 基于 alacritty_terminal 的 VTE 解析，支持 ANSI、光标定位、清屏、Tab 补全；中文与英文同一基线 |
| 编码 | 每个连接配置可选 UTF-8（默认）或 GBK，跨包保留不完整字符 |
| 回滚 | 默认 20 万行，设置里可调至 100 万行，调小立即裁剪最旧行 |
| 时间戳 | 每行左侧独立列，切换主题后旧行颜色同步 |
| 高亮 | 正则规则、颜色、加粗、启用开关，内置日志级别 / IP / MAC / HEX 等默认规则 |
| 搜索 | `Ctrl+F`，全部匹配高亮 + 当前项高亮 + 计数，可改快捷键 |
| 日志保存 | 按端口建子目录，文件名为端口加开始时间；输出文本日志、原始字节或两者，状态栏显示保存状态 |
| 快捷发送 | 文本 / HEX、结尾 CRLF/CR/LF、循环发送、`Ctrl+1..9` 快捷触发 |
| 右键 | 菜单：复制 / 粘贴 / 全选 / 清屏 / 打开日志文件夹；可改为右键直接复制或直接粘贴 |
| 快捷键 | 复制 `Shift+Delete`、粘贴 `Shift+Insert`、全选 `Ctrl+Shift+A`、清屏 `Ctrl+Shift+L` |
| 设置 | 主题、字号、终端字体、快捷键、右键行为、高亮规则、日志目录 |
| 主题 | 深色、浅色、浅色界面 + 深色终端 |
| 字体 | 内置 Maple Mono Normal NF CN（中英文等宽、基线一致）作为默认，可从系统字体列表切换任意字体 |

## 技术栈

| 层 | 选型 |
| --- | --- |
| 语言 / GUI | Rust 2021、eframe / egui 0.32（glow 后端，立即模式绘制） |
| 终端语义 | alacritty_terminal 0.26，负责 VTE 解析、网格、选区与模式位 |
| 串口 | serialport 4.7，独立读写线程 |
| SSH | russh 0.65 + tokio 1，每个会话一个线程与当前线程运行时 |
| 本地终端 | portable-pty 0.9（ConPTY），Windows Job Object 清理子进程树 |
| SSH 配置 | ssh2-config 0.9 |
| 编码 | encoding_rs 0.8（UTF-8 / GBK 流式解码） |
| 文本匹配 | fancy-regex 0.16（搜索与高亮规则） |
| 剪贴板 | arboard 3 |
| 文件选择 | rfd 0.18 |
| 系统信息 | windows-sys 0.61（进程工作集统计） |
| 配置 | serde + serde_json，camelCase 存储 |
| 字体 | 内置 Maple Mono Normal NF CN（OFL）；fontdb 0.24 枚举系统字体 |

## 关键优化

- **按行存历史**：回滚缓冲存解码后的文本 + 样式段（`VecDeque`），不存单元格矩阵；默认 20 万行、上限 100 万行。VT 网格只保留 1000 行滚动余量，内存与字号、窗口无关。
- **字体只装一份**：中英文共用内置 Maple，同一基线；字体以 `FontData::from_static` 零拷贝引用 exe 内嵌数据，不读系统字体。空闲私有工作集约 40MB。
- **渲染缓存**：历史行按宽度缓存 galley（上限 2000 行），宽度变化才重建；宽字符按列定位，不依赖字体推进宽度，避免中英混排错位。
- **搜索**：查询只编译一次、复用到每一行；输入 150ms 防抖；新日志到达后只扫描新增行、清理被裁剪的命中，不重扫全部历史；刷新结果不移动视口、不改变当前命中；匹配上限 1 万条，超出显示 `N+`。
- **串口读取**：读线程按 8ms 聚合（行尾 30ms）再交给 UI，避免逐字节重绘；日志直接写文件并按 8ms 刷盘，不经过 UI。
- **本地终端与 SSH**：读线程直接写日志并推送文本；PTY 尺寸随终端网格变化同步给 ConPTY / 远端；ConPTY 启动时的光标查询由后端应答，避免首屏无输出。
- **发布配置**：`opt-level = "s"`、LTO、单 codegen unit、strip，换取更小的 exe 与更低的启动开销。

## 构建

```bash
cd apps/serialtool-native
cargo build --release
```

产物：`apps/serialtool-native/target/release/serialtool-native.exe`。

无串口时可运行演示设备：

```bash
target/release/serialtool-native.exe --demo
```

## 数据目录

全部数据放在**启动目录**下（双击 exe 即 exe 所在目录）：

- `config/settings.json`、`config/profiles.json`、`config/macros.json`
- `record/<目标>/<目标>-<开始时间>.log|bin`

目标标识：串口为 `COM6`，SSH 为 `user@host`，本地终端为 `pwsh` / `powershell` / `wsl:Ubuntu`。

启动目录随整个文件夹拷走即可迁移。

## 目录结构

```
apps/serialtool-native/    原生桌面应用
  src/main.rs              界面外壳、侧栏、标签、发送框、会话后端枚举
  src/dialogs.rs           串口 / SSH / 本地终端连接配置
  src/auth_dialog.rs       SSH 主机指纹、私钥口令、密码弹窗
  src/terminal.rs          终端网格渲染、选中、右键菜单、粘贴
  src/history.rs           回滚缓冲与样式
  src/selection.rs         历史选区与文本提取
  src/palette.rs           终端 16 色配色
  src/theme.rs             界面配色、字体安装
  src/settings_dialog.rs   设置弹窗
  src/macros_dialog.rs     快捷命令编辑
  src/highlight.rs         日志高亮
  src/search.rs            搜索
  src/shortcut.rs          快捷键解析与匹配
  src/stamp.rs             时间戳列格式与映射
  assets/fonts/            内置 Maple Mono 字体与 OFL 授权
crates/serial-core/        与 UI 无关的核心库：串口会话、解码、切行、保存日志、配置
crates/shell-core/         本地 ConPTY 与 SSH 会话、known_hosts 校验、ssh config 解析
```
