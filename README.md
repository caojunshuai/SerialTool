# SerialTool

Windows 串口调试 / 日志查看工具，Rust 原生桌面应用。

连接后就是一个终端：对端是 shell 就能直接敲命令，不是终端就只读看日志。
每行左侧有独立时间戳列，日志文本按规则给级别、数字、HEX、IP、MAC 等着色。

界面：左侧是连接配置和快捷发送，已打开的会话在顶部标签栏切换，点配置即打开会话，可同时打开多个。

## 功能

| 功能 | 说明 |
| --- | --- |
| 多会话 | 每个标签独立串口、终端缓冲与搜索状态，切走再切回不丢日志 |
| 终端 | 基于 alacritty_terminal 的 VTE 解析，支持 ANSI、光标定位、清屏、Tab 补全；中文与英文同一基线 |
| 回滚 | 默认 20 万行，设置里可调至 100 万行，调小立即裁剪最旧行 |
| 时间戳 | 每行左侧独立列，切换主题后旧行颜色同步 |
| 高亮 | 正则规则、颜色、加粗、启用开关，内置日志级别 / IP / MAC / HEX 等默认规则 |
| 搜索 | `Ctrl+F`，全部匹配高亮 + 当前项高亮 + 计数，可改快捷键 |
| 录制 | 按端口建子目录，输出文本日志、原始字节或两者 |
| 快捷发送 | 文本 / HEX、结尾 CRLF/CR/LF、循环发送、`Ctrl+1..9` 快捷触发 |
| 设置 | 主题、字号、终端字体、快捷键、高亮规则、录制目录 |
| 主题 | 深色、浅色、浅色界面 + 深色终端 |
| 字体 | 内置 Maple Mono Normal NF CN（中英文等宽、基线一致），可切换系统等宽字体 |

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
- `record/<端口>/<开始时间>.log|bin`

启动目录随整个文件夹拷走即可迁移。

## 目录结构

```
apps/serialtool-native/    原生桌面应用
  src/main.rs              界面外壳、侧栏、标签、发送框
  src/terminal.rs          终端网格渲染、选中、粘贴
  src/history.rs           回滚缓冲与样式
  src/palette.rs           终端 16 色配色
  src/theme.rs             界面配色、字体安装
  src/settings_dialog.rs   设置弹窗
  src/macros_dialog.rs     快捷命令编辑
  src/highlight.rs         日志高亮
  src/search.rs            搜索
  assets/fonts/            内置 Maple Mono 字体与 OFL 授权
crates/serial-core/        与 UI 无关的核心库：串口会话、解码、切行、录制、配置
```
