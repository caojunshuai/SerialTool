# SerialTool

Windows 桌面串口调试 / 日志分析工具，面向嵌入式与 Linux 设备调试。

Tauri 2 + Rust + React 19 + TypeScript。

连接后就是一个终端：对端是 shell 就能直接敲命令，不是终端就只读看日志；
每行左侧有独立的时间戳列，日志文本按规则给日志级别、数字、HEX、IP、MAC 等着色。

界面参考 WindTerm：**左侧是连接配置和快捷命令，已打开的会话在顶部标签栏切换**。
点配置即打开会话，可以同时打开多个；标签上可以关掉会话，或者把它弹到独立窗口。

## 使用

1. 点左侧「连接配置」里的卡片 → 打开一个会话（再点一次只是切回该会话）
2. 顶部标签栏切换会话，`Ctrl+Tab` / `Ctrl+Shift+Tab` 循环；`+` 新建连接配置
3. 悬停标签：↗ 在新窗口打开，× 关闭会话（彻底移除并断开）
4. 工具栏「断开」只关闭串口，标签和历史保留，再点「连接」用原配置重开
5. 「录制」开始/停止保存当前会话日志（默认不写盘；内容在设置里选文本/原始字节）
6. 每个会话有独立的终端缓冲和搜索状态，切走再切回不丢日志
7. 交互/只读由连接配置里的「交互式终端」决定
8. 快捷命令、`Ctrl+F`、`Ctrl+1~9` 都只作用于当前会话
9. 设置（含高亮规则）在左侧顶部的齿轮里

## 功能

| 需求 | 实现 |
| --- | --- |
| 会话视图 | 不再区分"日志模式 / 终端模式"，一个连接就是一个终端会话，日志和命令输出同一个流 |
| 多会话并发 | 后端按 `sessionId` 管理多条串口连接，互不干扰；顶部标签切换（WindTerm 风格）。工具栏「断开/连接」可关闭后重开串口，标签和历史都保留 |
| 独立窗口 | 会话卡片可弹出 Tauri 独立窗口（`?session=<id>`），同一会话可同时显示在主窗口和独立窗口 |
| 交互模式（配置项） | 每个连接配置里保存「交互式终端」开关（新建默认开启）：开启时键盘输入发给设备，关闭时只读。工具栏会显示「只读」标记 |
| 独立时间戳列 | 接收时间渲染在每行左侧的独立列，由 xterm buffer marker 绑定到具体行，随滚屏移动。设备输出一个字节都不改：`\r` 覆盖、整行重绘、光标定位、清屏、Tab 补全列表都影响不到它。全屏 TUI（含 alt screen）也照常显示 |
| 规则高亮 | 默认 **WindTerm / Monokai 配色**：日期紫、时间/数字绿、INFO 蓝、DEBUG 橙、WARN 黄、ERROR/FATAL 粉红、`[TAG]` 黄；`vi` / `top` / `htop` 等屏幕程序运行时自动暂停，回到 shell 提示符恢复 |
| 搜索 | xterm 搜索插件：全部匹配高亮 + 当前项高亮 + `n/m` 计数 + 上下跳转，`Ctrl+F` 打开 |
| 选中自动复制 | 鼠标选中即写剪贴板（设置里可关） |
| 连接配置 | 配置卡片（名称、串口、波特率、帧格式、DTR/RTS），点卡片直接打开会话 |
| 串口参数 | 波特率可自定义、5–8 数据位、1/2 停止位、校验、流控、DTR/RTS 初始电平；USB 口显示芯片型号 + VID:PID |
| 保存串口数据 | **默认不写盘**。会话工具栏点「录制」才开始保存，再点停止；按端口聚合目录（如 `sessions/COM6/`），文件名用本次开始时间。设置里选录制内容：文本日志 / 原始字节 / 两者，默认只写文本。状态栏可复制路径 / 打开目录 |
| 快捷发送 | 侧栏命令（文本/HEX、CR/LF/CRLF、可循环）、`Ctrl+1~9`、底部发送栏含 ↑↓ 历史 |
| UTF-8 | 后端流式解码，跨数据包的多字节字符不会乱码 |

只读模式下通过发送栏/快捷命令发出的内容会在本地回显成 `→ ...`，方便确认发了什么。

## 技术栈

- 壳：Tauri 2（WebView2，安装包小、内存占用低）
- 串口：`serialport` crate（读线程 + 写句柄分离）
- 前端：React 19 + TypeScript + Vite 6 + Tailwind CSS 4 + Zustand
- 终端：xterm.js + fit addon + search addon
- 日志增强：自研 ANSI 感知层（`src/lib/enhance.ts`）只做染色；时间戳走独立的渲染列，不接触数据流

## 开发

```bash
pnpm install
pnpm tauri dev     # 桌面应用（真实串口）
pnpm dev           # 仅前端，浏览器打开 http://127.0.0.1:5173
```

浏览器模式下 `src/lib/mock.ts` 会模拟串口数据与演示设备，方便调 UI，不需要 Rust 工具链。
端口用 5173 是因为本机 1420 被 Windows 保留。

## 构建

```bash
pnpm tauri build              # release exe + NSIS 安装包
pnpm tauri build --no-bundle  # 只出 release exe，跳过安装包
```

产物：

- `src-tauri/target/release/serialtool.exe`（约 3.5 MB）
- `src-tauri/target/release/WebView2Loader.dll`（GNU 工具链动态依赖，**必须和 exe 放在同一目录**）
- `src-tauri/target/release/bundle/nsis/SerialTool_0.1.0_x64-setup.exe`（安装包，会把 DLL 一起打进去）

分发时把 `serialtool.exe` 和 `WebView2Loader.dll` 放进同一个文件夹即可（Win10/11 自带 WebView2 运行时）。
想要真正单文件 exe，需要改用 MSVC 工具链构建（`x86_64-pc-windows-msvc`）。

> 生成 NSIS 安装包时 Tauri 需要从 GitHub 下载 NSIS 3.13 工具链，国内网络可能超时导致打包失败。
> 此时用 `--no-bundle` 出 exe + dll 即可，或挂代理后重跑（编译有缓存，只会重新打包）。

## 数据目录

`%APPDATA%\com.serialtool.desktop\`

```
settings.json      # 设置与高亮规则
profiles.json      # 连接配置
macros.json        # 快捷命令
sessions/
  <端口名>/                 # 按端口聚合，如 COM6、demo_live
    <yyyyMMdd-HHmmss>.log   # 文本日志：[HH:MM:SS.mmm] RX|TX|SYS
    <yyyyMMdd-HHmmss>.bin   # 原始字节（设置里选「原始字节」或「两者」才有）
```

写配置使用「临时文件 + rename」原子替换，避免崩溃写坏文件。

## 目录结构

```
src/                 前端
  components/
    SessionTabs.tsx  顶部会话标签栏（序号、状态块、弹出/关闭）
    SessionPane.tsx  单个会话的完整视图（事件订阅 + 终端 + 工具栏 + 发送栏）
    DetachedSession.tsx 独立窗口视图（按 ?session= 渲染单个会话）
    Sidebar.tsx      连接配置 / 快捷命令
    TerminalView.tsx xterm 封装（增强管道、搜索、选中复制）
  lib/enhance.ts     ANSI 切分 + 规则染色（不改数据流的字符内容）
  lib/ipc.ts         前后端调用封装（浏览器下自动切 mock）
  lib/store.ts       Zustand：会话集合、激活会话、配置、快捷命令
  lib/defaultRules.ts 默认高亮规则（顺序 = 优先级）
src-tauri/src/
  serial.rs          串口打开、流式 UTF-8 解码、分帧、8ms 合批、会话落盘
  demo.rs            内置演示设备（模拟 Linux shell + 内核日志）
  commands/
    session.rs       连接 / 断开 / 收发 / 状态 / 弹出窗口（按 sessionId）
    config.rs        设置、连接配置、快捷命令
    ports.rs         串口枚举
  model.rs           数据模型 + sessions 表
  storage.rs         JSON 持久化（原子写）
scripts/make-icon.py 生成 1024x1024 图标（再交给 `pnpm tauri icon`）
```

## 实现要点

- **后端合批**：读线程每 8ms 最多推一次事件，921600 波特也不会把 WebView 拖垮。
- **按会话隔离**：每个会话有自己的读线程、写句柄、计数器、日志文件；事件带 `sessionId`，
  前端每个 `SessionPane` 只处理自己的事件，互不串流。
- **只看普通文本**：染色前把一行拆成「转义序列 / 普通文本」，正则只作用于普通文本，
  颜色用 `ESC[38;2;r;g;bm ... ESC[39m` 注入，设备自带的 ANSI 颜色原样透传。
- **跨包安全**：结尾不完整的转义序列先扣住，等下一个包补齐，避免把参数当文本染色。
- **全屏程序**：检测 `ESC[?1049h / 1047h / 47h`，进入 alt screen 后改为原样透传，退出后恢复增强。
- **整行染色**：增强层按行缓冲，整行到齐后再跑正则，串口分块不会把 `20:20:30:135`
  这类 token 切断；行尾最多压 20ms（空闲刷新），提示符/按键回显基本无感。
  只有 `\r` 的进度条按 `\r` 切段吐出，超长无换行行也会分段释放。
- **会话日志**：只在用户点「录制」后写盘；行切分在后端做，只用于写日志文本，终端拿到的是完整原始文本；断开/停止录制时补 `SYS` 标记。

## 已知限制

- 交互/只读由连接配置决定，修改后对新开的会话生效（已打开的会话可在断开/连接后仍沿用旧配置，建议重开标签）。
- 浏览器 mock 无法跨标签页共享会话：`pnpm dev` 下弹出的独立窗口只用于调 UI；桌面端由 Rust
  进程内共享会话，主窗口和独立窗口看到的是同一路数据。
- 屏幕程序（vi/top/htop）运行时高亮自动暂停（注入颜色会破坏画面）；时间戳列照常显示，按「该行第一次出现内容」记一次，整屏刷新不会重复打。
- 染色是 SGR 注入：如果设备输出的颜色跨越了被染色片段，该行后半段可能回到默认色。
- 设备在**同一行中间停顿超过 20ms** 时，行尾会先按当前内容染色输出，这一行的跨段匹配可能被切断（连续输出不受影响）。
- 时间戳按终端缓冲行记录：只有 `\r` 的进度条整行重写不会重复打时间戳；折行的每一屏行也会打（同一块数据时间相同）。
- 校验位只支持 none / odd / even（`serialport` 4.x 不支持 mark / space）。
- 暂无 HEX 接收视图（发送已支持 HEX），暂无历史会话浏览器。
- 终端窗口大小无法通过串口协商，`vi` 的行列以 xterm 实际尺寸为准。
