export type MacroFormat = 'text' | 'hex'
export type AppendMode = 'none' | 'cr' | 'lf' | 'crlf'
export type Parity = 'none' | 'odd' | 'even'
export type StopBits = '1' | '2'
export type FlowControl = 'none' | 'software' | 'hardware'

export interface PortInfo {
  portName: string
  label: string
  kind: string
  detail?: string | null
}

export interface Profile {
  id: string
  name: string
  portName: string
  baudRate: number
  dataBits: number
  stopBits: StopBits
  parity: Parity
  flowControl: FlowControl
  dtr: boolean
  rts: boolean
  /** 交互式终端：键盘输入是否发给设备 */
  interactive: boolean
  createdAt: number
  updatedAt: number
}

export interface Macro {
  id: string
  name: string
  payload: string
  format: MacroFormat
  append: AppendMode
  loopMs?: number | null
}

export interface HighlightRule {
  id: string
  name: string
  pattern: string
  color: string
  bold?: boolean
  enabled: boolean
  custom?: boolean
}

export type LogMode = 'text' | 'raw' | 'both'

/** 深色 / 浅色 / 浅色 UI + 深色终端 */
export type ThemeMode = 'dark' | 'light' | 'mixed'

export interface Settings {
  maxLines: number
  /** 界面与终端配色 */
  theme: ThemeMode
  autoCopy: boolean
  /** 点「录制」时写盘的内容：文本 / 原始字节 / 两者 */
  logMode: LogMode
  /** 文本日志每行是否带时间戳 */
  recordTimestamps: boolean
  /** 录制保存根目录；null = 启动目录下的 record/ */
  recordDir?: string | null
  localEcho: boolean
  fontSize: number
  /** 终端字体（CSS font-family）；空 = 内置默认 */
  fontFamily: string
  /** 左侧栏宽度（px），可拖动调整 */
  sidebarWidth: number
  /** 独立时间戳列：每行左侧显示接收时间；全屏 TUI 运行时自动隐藏 */
  timestamps: boolean
  /** 按规则给日志文本着色；全屏 TUI 运行时自动暂停 */
  enhance: boolean
  /** 打开搜索的快捷键（如 Ctrl+F） */
  shortcutSearch: string
  /** 聚焦发送框的快捷键（如 Alt+S） */
  shortcutFocusSend: string
  lastProfileId?: string | null
  highlightRules?: HighlightRule[] | null
}

export interface LogLine {
  ts: string
  dir: 'rx' | 'tx' | 'sys'
  text: string
}

export interface ChunkPayload {
  sessionId: number
  text: string
}

export interface TxPayload {
  sessionId: number
  line: LogLine
}

export interface StatusEvent {
  sessionId: number
  state: 'error' | 'closed' | string
  message?: string | null
}

export interface ConnectInfo {
  sessionId: number
  portName: string
  baudRate: number
  sessionDir?: string | null
  interactive: boolean
}

export interface StatusInfo {
  connected: boolean
  recording: boolean
  portName?: string | null
  baudRate?: number | null
  profileName?: string | null
  sessionId?: number | null
  rxBytes: number
  txBytes: number
  sessionDir?: string | null
}

export interface Bootstrap {
  settings: Settings
  profiles: Profile[]
  macros: Macro[]
}

/** 一个已打开的串口会话（可同时存在多个） */
export interface SessionMeta {
  id: number
  profileId: string
  profileName: string
  portName: string
  baudRate: number
  sessionDir: string | null
  interactive: boolean
  connected: boolean
  recording: boolean
}

/** 独立窗口按 sessionId 拉取会话信息 */
export interface SessionInfo {
  id: number
  profileName: string
  portName: string
  baudRate: number
  sessionDir: string | null
  interactive: boolean
  connected: boolean
  recording: boolean
}

/** 开始录制后返回的目录与文件路径 */
export interface RecordingInfo {
  dir: string
  textPath?: string | null
  rawPath?: string | null
}
