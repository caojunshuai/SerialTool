export type ViewMode = 'log' | 'terminal'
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

export interface Settings {
  maxLines: number
  showTimestamps: boolean
  autoCopy: boolean
  saveSession: boolean
  localEcho: boolean
  fontSize: number
  activeView: ViewMode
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
  lines: LogLine[]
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
}

export interface StatusInfo {
  connected: boolean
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

export interface AppConnection {
  sessionId: number
  portName: string
  baudRate: number
  sessionDir: string | null
}
