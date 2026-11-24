# SerialTool

Windows 桌面串口调试 / 日志分析工具，面向嵌入式与 Linux 设备调试。

Tauri 2 + Rust + React 19 + TypeScript。

## 功能

| 需求 | 实现 |
| --- | --- |
| 保存 / 管理连接 | 配置卡片（名称、串口、波特率、8N1 参数、DTR/RTS），存 `profiles.json`，点卡片应用、双击直接连接 |
| 串口参数配置 | 波特率（可自定义）、数据位、停止位、校验位、流控、DTR/RTS 初始电平；USB 转串口显示芯片型号与 VID:PID |
| 保存串口数据 | 连接即自动建会话目录：`raw-rx.bin`（原始字节）+ `session.log`（带时间戳文本），状态栏可复制路径 / 打开目录 |
| 终端模式 | xterm.js 全屏终端，支持 ANSI、光标、vi/top/htop 等全屏 TUI，Ctrl+C / 退格 / 粘贴正常 |
| 快捷发送 | 侧栏命令列表，点击即发；文本 / HEX；结尾 CR/LF/CRLF；可配置循环间隔；Ctrl+1~9 触发前 9 条 |
| UTF-8 | 后端流式解码，跨数据包的多字节字符不会乱码 |
| 搜索 + 规则高亮 | 日志视图支持关键字搜索（高亮、计数、上一个/下一个、区分大小写）；内置日志级别、数字、十六进制、IP、MAC、时间戳、成功/失败等规则，顺序即优先级，可在设置里增删改和改色 |
| 选中自动复制 | 日志视图鼠标选中即写入剪贴板（可关闭） |

额外：日志视图跟随/暂停、最大行数限制、HEX 发送、发送历史（↑↓）、左右双向日志（`→` 发送行）、演示设备。

## 技术栈

- 壳：Tauri 2（WebView2，安装包小、内存占用低）
- 串口：`serialport` crate（读线程 + 写句柄分离）
- 前端：React 19 + TypeScript + Vite 6 + Tailwind CSS 4 + Zustand
- 日志视图：CodeMirror 6（虚拟化 + viewport 装饰器做正则高亮）
- 终端视图：xterm.js + fit addon

## 开发

```bash
pnpm install
pnpm tauri dev     # 桌面应用（真实串口）
pnpm dev           # 仅前端，浏览器打开 http://127.0.0.1:5173
```

浏览器模式下 `src/lib/mock.ts` 会模拟串口数据与演示设备，方便调 UI，不需要 Rust 工具链。
改成 5173 是因为本机 1420 端口被 Windows 保留。

## 构建

```bash
pnpm tauri build              # release exe + NSIS 安装包
pnpm tauri build --no-bundle  # 只出 release exe，跳过安装包
```

产物：

- `src-tauri/target/release/serialtool.exe`（单文件，约 3.6 MB，双击即用）
- `src-tauri/target/release/bundle/nsis/SerialTool_0.1.0_x64-setup.exe`（安装包）

> 生成 NSIS 安装包时 Tauri 需要从 GitHub 下载 NSIS 3.13 工具链，国内网络可能超时导致打包失败。
> 此时用 `--no-bundle` 出单文件 exe 即可，或挂代理后重跑（编译有缓存，只会重新打包）。

## 数据目录

`%APPDATA%\com.serialtool.desktop\`

```
settings.json      # 设置与高亮规则
profiles.json      # 连接配置
macros.json        # 快捷命令
sessions/
  <配置名>_<yyyyMMdd-HHmmss>/
    raw-rx.bin     # 接收原始字节
    session.log    # [HH:MM:SS.mmm] RX|TX|SYS 文本
```

写配置使用「临时文件 + rename」原子替换，避免崩溃写坏文件。

## 目录结构

```
src/                 前端
  components/        TopBar / Sidebar / LogView / TerminalView / 各类弹窗
  lib/ipc.ts         前后端调用封装（浏览器下自动切 mock）
  lib/store.ts       Zustand 状态与动作
  lib/defaultRules.ts 默认高亮规则（顺序 = 优先级）
src-tauri/src/
  serial.rs          串口打开、流式 UTF-8 解码、分帧、40ms 合批、会话落盘
  demo.rs            内置演示设备（模拟 Linux shell + 内核日志）
  commands.rs        IPC 命令
  model.rs/storage.rs 数据模型与 JSON 持久化
scripts/make-icon.py 生成 1024x1024 图标（再交给 `pnpm tauri icon`）
```

## 实现要点

- **后端合批**：读线程每 40ms 最多推一次事件，921600 波特也不会把 WebView 拖垮。
- **两条渲染管线**：同一路字节流，日志视图拿「按行 + 时间戳」的数据，终端视图拿「原样文本」，互不影响。
- **只对可见行做高亮**：规则正则命中区间按规则顺序去重，避免 IP 和纯数字规则互相覆盖。
- **切割保护**：单行超过 16KB 强制切出，日志视图超过 `maxLines` 一次性裁掉最早的 10%。

## 已知限制

- 按 `\n` / `\r\n` 切行；只有 `\r` 的老设备日志需要额外适配（进度条类输出会被合并）。
- 校验位只支持 none / odd / even（`serialport` 4.x 不支持 mark / space）。
- 暂无 HEX 接收视图（发送已支持 HEX），暂无历史会话浏览器。
- 终端窗口大小无法通过串口协商，`vi` 的行列以 xterm 实际尺寸为准。
