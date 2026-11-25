import { DEFAULT_SCROLLBACK } from './constants'
import type {
  ConnectInfo,
  Macro,
  Profile,
  Settings,
  StatusInfo,
} from './types'

/* 浏览器里没有 Tauri 后端时使用的假实现，便于 UI 调试。
   支持多会话并发，行为与 Rust 侧保持一致。 */

type Handler = (payload: unknown) => void
const handlers = new Map<string, Set<Handler>>()

function emit(event: string, payload: unknown) {
  handlers.get(event)?.forEach((fn) => {
    try {
      fn(payload)
    } catch {
      /* noop */
    }
  })
}

export function mockListen<T>(
  event: string,
  cb: (payload: T) => void,
): Promise<() => void> {
  const set = handlers.get(event) ?? new Set<Handler>()
  set.add(cb as unknown as Handler)
  handlers.set(event, set)
  return Promise.resolve(() => {
    set.delete(cb as unknown as Handler)
  })
}

const STORE_KEY = 'serialtool:mock:v1'
const seedTime = Date.now()

interface Db {
  settings: Settings
  profiles: Profile[]
  macros: Macro[]
}

function seed(): Db {
  return {
    settings: {
      maxLines: DEFAULT_SCROLLBACK,
      theme: 'dark',
      autoCopy: true,
      logMode: 'text',
      recordTimestamps: true,
      recordDir: null,
      localEcho: false,
      fontSize: 13,
      fontFamily: '',
      sidebarWidth: 290,
      timestamps: true,
      enhance: true,
      shortcutSearch: 'Ctrl+F',
      shortcutFocusSend: 'Alt+S',
      lastProfileId: 'p-demo',
      highlightRules: null,
    },
    profiles: [
      {
        id: 'p-demo',
        name: '演示设备',
        portName: 'demo://live',
        baudRate: 115200,
        dataBits: 8,
        stopBits: '1',
        parity: 'none',
        flowControl: 'none',
        dtr: true,
        rts: true,
        interactive: true,
        createdAt: seedTime,
        updatedAt: seedTime,
      },
      {
        id: 'p-com3',
        name: '开发板 COM3',
        portName: 'COM3',
        baudRate: 115200,
        dataBits: 8,
        stopBits: '1',
        parity: 'none',
        flowControl: 'none',
        dtr: true,
        rts: true,
        interactive: true,
        createdAt: seedTime - 60_000,
        updatedAt: seedTime - 60_000,
      },
      {
        id: 'p-com7',
        name: '传感器 COM7',
        portName: 'COM7',
        baudRate: 921600,
        dataBits: 8,
        stopBits: '1',
        parity: 'none',
        flowControl: 'none',
        dtr: true,
        rts: true,
        interactive: true,
        createdAt: seedTime - 120_000,
        updatedAt: seedTime - 120_000,
      },
    ],
    macros: [
      { id: 'm1', name: '版本信息', payload: 'uname -a', format: 'text', append: 'crlf' },
      {
        id: 'm2',
        name: '查看日志',
        payload: 'tail -n 50 /var/log/messages',
        format: 'text',
        append: 'crlf',
      },
      { id: 'm3', name: 'Modbus 读', payload: '01 03 00 00 00 0A C5 CD', format: 'hex', append: 'none' },
    ],
  }
}

function load(): Db {
  try {
    const raw = localStorage.getItem(STORE_KEY)
    if (raw) return JSON.parse(raw) as Db
  } catch {
    /* noop */
  }
  return seed()
}

const db = load()

function persist() {
  try {
    localStorage.setItem(STORE_KEY, JSON.stringify(db))
  } catch {
    /* noop */
  }
}

/* ---------- 会话（多个并发） ---------- */

interface MockSession {
  id: number
  profileName: string
  port: string
  baud: number
  rx: number
  tx: number
  tick: number
  input: string
  lastCr: boolean
  atLineStart: boolean
  demo: boolean
  connected: boolean
  interactive: boolean
  recording: boolean
  recordDir: string | null
  recordStem: string | null
  timer?: ReturnType<typeof setInterval>
}

const sessions = new Map<number, MockSession>()
let nextSessionId = 1

function sessionFromArgs(args: Record<string, unknown>): MockSession | undefined {
  return sessions.get(Number(args.sessionId))
}

function tsNow(): string {
  const d = new Date()
  const p = (n: number, w = 2) => String(n).padStart(w, '0')
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`
}

function emitChunk(sessionId: number, text: string) {
  emit('serial://chunk', { sessionId, text })
}

function fakeLine(tick: number): string {
  const t = (12 + tick * 0.37).toFixed(3).padStart(10, ' ')
  switch (tick % 7) {
    case 0:
      return `[${t}] eth0: link up, 1000Mbps, full-duplex, ip 192.168.1.${20 + (tick % 200)}`
    case 1:
      return `[${t}] usb 1-1: new high-speed USB device number ${(tick % 9) + 2} using xhci_hcd`
    case 2:
      return `[${t}] WARN  battery voltage low: 3.42V (threshold 3.50V)`
    case 3:
      return `[${t}] INFO  sensor=0x${(0x1000 + tick).toString(16).toUpperCase()} temp=${(
        24 +
        (tick % 50) / 10
      ).toFixed(1)}C hum=${40 + (tick % 30)}%`
    case 4:
      return `[${t}] ERROR modbus timeout after 3000ms, retry ${(tick % 3) + 1}/3, addr=0x${(
        tick % 255
      )
        .toString(16)
        .toUpperCase()
        .padStart(2, '0')}`
    case 5:
      return `[${t}] DEBUG rx 24 bytes: 01 03 00 00 00 0A C5 CD`
    default:
      return `[${t}] INFO  heartbeat seq=${tick} uptime=${3600 + tick * 2}s ok`
  }
}

function startDemo(session: MockSession) {
  session.timer = setInterval(() => {
    session.tick += 1
    const line = fakeLine(session.tick)
    session.rx += line.length
    const prefix = session.atLineStart ? '' : '\r\n'
    session.atLineStart = true
    emitChunk(session.id, `${prefix}${line}\r\n`)
  }, 900)
}

function stopDemo(session: MockSession) {
  if (session.timer !== undefined) {
    clearInterval(session.timer)
    session.timer = undefined
  }
}

function runDemoCommand(session: MockSession): {
  text: string
  tui: boolean
} {
  const cmd = session.input.trim()
  session.input = ''
  let out = ''
  let tui = false
  const push = (line: string) => {
    out += line + '\r\n'
  }
  switch (cmd) {
    case '':
      break
    case 'help':
      push('help | uname -a | ls | pwd | date | uptime | top | echo <text> | clear')
      break
    case 'top': {
      // 模拟不走 alt screen 的 top：光标定位 + 整屏重绘
      tui = true
      const rows = [
        'top - 19:28:33 up 12 days,  3:04,  1 user,  load average: 0.08, 0.12, 0.09',
        'Tasks: 128 total,   1 running, 127 sleeping,   0 stopped,   0 zombie',
        '  PID USER      PR  NI    VIRT    RES  %CPU  %MEM     TIME+ COMMAND',
        '  633 root      20   0       0      0   0.0   0.0   0:00.00 [isf_vext_tsk]',
        '  712 root      20   0    2500   1800   1.8   0.1   0:01.32 top',
        '   74 root      20   0       0      0   0.0   0.0   0:00.00 [iq_tsk]',
        '   48 root      20   0       0      0   0.0   0.0   0:00.00 [vpe_drv_proc]',
        '  295 root      20   0    1572   1100   1.1   0.1   0:00.12 sys_log_save',
      ]
      out = '\x1b[2J\x1b[H' + rows.join('\r\n')
      break
    }
    case 'uname':
    case 'uname -a':
      push('Linux demo 6.1.0-serial #1 SMP PREEMPT_DYNAMIC x86_64 GNU/Linux')
      break
    case 'ls':
      push('bin  boot  dev  etc  home  lib  logs  mnt  opt  proc  root  sys  tmp  usr  var')
      break
    case 'pwd':
      push('/root')
      break
    case 'date':
      push(new Date().toString())
      break
    case 'uptime':
      push(` 12:34:56 up ${Math.floor(session.tick / 60)} min, 1 user, load average: 0.08, 0.12, 0.09`)
      break
    default:
      if (cmd.startsWith('echo ')) push(cmd.slice(5))
      else push(`sh: ${cmd}: command not found`)
  }
  if (!tui) out += 'root@demo:~# '
  return { text: out, tui }
}

function schedulePrompt(session: MockSession) {
  // 屏幕程序退出后回到 shell 提示符
  setTimeout(() => {
    if (!session.connected) return
    emitChunk(session.id, '\r\nroot@demo:~# ')
    session.atLineStart = false
  }, 1500)
}

function demoWrite(session: MockSession, data: string) {
  let echo = ''
  for (const ch of data) {
    if (ch === '\r') {
      session.lastCr = true
      echo += '\r\n'
      const result = runDemoCommand(session)
      echo += result.text
      if (result.tui) schedulePrompt(session)
    } else if (ch === '\n') {
      if (session.lastCr) {
        session.lastCr = false
      } else {
        echo += '\r\n'
        const result = runDemoCommand(session)
        echo += result.text
        if (result.tui) schedulePrompt(session)
      }
    } else if (ch === '\x7f' || ch === '\b') {
      if (session.input) {
        session.input = session.input.slice(0, -1)
        echo += '\b \b'
      }
    } else if (ch === '\x03') {
      session.input = ''
      echo += '^C\r\nroot@demo:~# '
    } else if (ch >= ' ' || ch === '\t') {
      session.input += ch
      echo += ch
    }
  }
  session.rx += echo.length
  session.atLineStart = echo.endsWith('\n')
  if (echo) emitChunk(session.id, echo)
}

function sendInput(args: Record<string, unknown>) {
  const session = sessionFromArgs(args)
  if (!session) throw new Error('会话不存在')
  if (!session.connected) throw new Error('会话未连接')
  const data = String(args.data ?? '')
  const asHex = Boolean(args.asHex)
  const log = Boolean(args.log)
  const display = args.display as string | undefined
  const bytes = asHex
    ? Math.floor(data.replace(/[^0-9a-fA-F]/g, '').length / 2)
    : new TextEncoder().encode(data).length
  session.tx += bytes
  if (log) {
    emit('serial://tx', {
      sessionId: session.id,
      line: {
        ts: tsNow(),
        dir: 'tx',
        text: display ?? data.replace(/[\r\n]+$/, ''),
      },
    })
  }
  if (session.demo) demoWrite(session, data)
}

export async function mockInvoke<T>(
  cmd: string,
  args: Record<string, unknown> = {},
): Promise<T> {
  switch (cmd) {
    case 'bootstrap':
      return { settings: db.settings, profiles: db.profiles, macros: db.macros } as T

    case 'list_ports':
      return [
        {
          portName: 'demo://live',
          label: '演示设备（模拟 Linux 终端）',
          kind: 'demo',
          detail: '无需硬件',
        },
        { portName: 'COM3', label: 'COM3 — USB-SERIAL CH340 (1A86:7523)', kind: 'usb' },
        { portName: 'COM7', label: 'COM7 — Silicon Labs CP210x (10C4:EA60)', kind: 'usb' },
      ] as unknown as T

    case 'list_font_families':
      return [
        { name: 'Cascadia Code', monospaced: true },
        { name: 'Cascadia Mono', monospaced: true },
        { name: 'Consolas', monospaced: true },
        { name: 'Courier New', monospaced: true },
        { name: 'Fira Code', monospaced: true },
        { name: 'JetBrains Mono', monospaced: true },
        { name: 'Source Code Pro', monospaced: true },
        { name: '更纱黑体 Mono', monospaced: true },
        { name: 'Microsoft YaHei', monospaced: false },
        { name: 'Segoe UI', monospaced: false },
        { name: 'SimSun', monospaced: false },
      ] as unknown as T

    case 'connect': {
      const profile = args.profile as Profile
      const session: MockSession = {
        id: nextSessionId++,
        profileName: profile.name,
        port: profile.portName,
        baud: profile.baudRate,
        rx: 0,
        tx: 0,
        tick: 0,
        input: '',
        lastCr: false,
        atLineStart: true,
        demo: profile.portName === 'demo://live',
        connected: true,
        interactive: profile.interactive !== false,
        recording: false,
        recordDir: null,
        recordStem: null,
      }
      sessions.set(session.id, session)
      if (session.demo) {
        // 稍后推送，确保前端已经拿到 sessionId
        setTimeout(() => {
          session.atLineStart = false
          emitChunk(
            session.id,
            'SerialTool demo device (emulated Linux 6.1.0)\r\nroot@demo:~# ',
          )
        }, 60)
        startDemo(session)
      }
      return {
        sessionId: session.id,
        portName: session.port,
        baudRate: session.baud,
        sessionDir: null,
        interactive: session.interactive,
      } satisfies ConnectInfo as unknown as T
    }

    case 'disconnect': {
      const session = sessionFromArgs(args)
      if (session) {
        stopDemo(session)
        session.connected = false
        session.recording = false
      }
      return undefined as T
    }

    case 'close_session': {
      const session = sessionFromArgs(args)
      if (session) {
        stopDemo(session)
        sessions.delete(session.id)
      }
      return undefined as T
    }

    case 'reconnect': {
      const session = sessionFromArgs(args)
      if (!session) throw new Error('会话不存在')
      session.connected = true
      if (session.demo && session.timer === undefined) startDemo(session)
      return {
        id: session.id,
        profileName: session.profileName,
        portName: session.port,
        baudRate: session.baud,
        sessionDir: session.recordDir,
        interactive: session.interactive,
        connected: true,
        recording: false,
      } as unknown as T
    }

    case 'start_recording': {
      const session = sessionFromArgs(args)
      if (!session) throw new Error('会话不存在')
      if (!session.connected) throw new Error('会话未连接')
      if (!session.recording) {
        const d = new Date()
        const p = (n: number) => String(n).padStart(2, '0')
        const stem = `${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(
          d.getHours(),
        )}${p(d.getMinutes())}${p(d.getSeconds())}`
        session.recording = true
        const root = db.settings.recordDir?.trim()
        const portDir = session.port.replace(/[^\w.-]/g, '_')
        session.recordDir = root ? `${root}/${portDir}` : portDir
        session.recordStem = stem
      }
      const mode = db.settings.logMode ?? 'text'
      return {
        dir: session.recordDir,
        textPath:
          mode === 'raw' ? null : `${session.recordDir}/${session.recordStem}.log`,
        rawPath:
          mode === 'text' ? null : `${session.recordDir}/${session.recordStem}.bin`,
      } as unknown as T
    }

    case 'stop_recording': {
      const session = sessionFromArgs(args)
      if (!session || !session.recording) return null as unknown as T
      const dir = session.recordDir
      session.recording = false
      return { dir, textPath: null, rawPath: null } as unknown as T
    }

    case 'send_input':
      sendInput(args)
      return undefined as T

    case 'set_lines':
      return undefined as T

    case 'get_status': {
      const session = sessionFromArgs(args)
      if (!session) {
        return {
          connected: false,
          recording: false,
          portName: null,
          baudRate: null,
          profileName: null,
          sessionId: null,
          rxBytes: 0,
          txBytes: 0,
          sessionDir: null,
        } satisfies StatusInfo as unknown as T
      }
      return {
        connected: session.connected,
        recording: session.recording,
        portName: session.port,
        baudRate: session.baud,
        profileName: session.profileName,
        sessionId: session.id,
        rxBytes: session.rx,
        txBytes: session.tx,
        sessionDir: session.recordDir,
      } satisfies StatusInfo as unknown as T
    }

    case 'save_settings':
      db.settings = args.settings as Settings
      persist()
      return undefined as T

    case 'upsert_profile': {
      const profile = args.profile as Profile
      const index = db.profiles.findIndex((p) => p.id === profile.id)
      if (index >= 0) db.profiles[index] = profile
      else db.profiles.push(profile)
      persist()
      return db.profiles as unknown as T
    }

    case 'delete_profile':
      db.profiles = db.profiles.filter((p) => p.id !== String(args.id))
      persist()
      return db.profiles as unknown as T

    case 'upsert_macro': {
      const macro = args.macroItem as Macro
      const index = db.macros.findIndex((m) => m.id === macro.id)
      if (index >= 0) db.macros[index] = macro
      else db.macros.push(macro)
      persist()
      return db.macros as unknown as T
    }

    case 'delete_macro':
      db.macros = db.macros.filter((m) => m.id !== String(args.id))
      persist()
      return db.macros as unknown as T

    case 'get_session': {
      const session = sessionFromArgs(args)
      if (session) {
        return {
          id: session.id,
          profileName: session.profileName,
          portName: session.port,
          baudRate: session.baud,
          sessionDir: session.recordDir,
          interactive: session.interactive,
          connected: session.connected,
          recording: session.recording,
        } as unknown as T
      }
      // 浏览器里每个标签页是独立 JS 上下文，拿不到主页面内存中的会话；
      // 给个占位会话，方便单独调试独立窗口的 UI（真实后端是进程内共享的）
      return {
        id: Number(args.sessionId),
        profileName: '独立窗口（mock）',
        portName: 'demo://live',
        baudRate: 115200,
        sessionDir: null,
        interactive: true,
        connected: false,
        recording: false,
      } as unknown as T
    }

    case 'open_session_window': {
      const session = sessionFromArgs(args)
      if (!session) throw new Error('会话不存在')
      window.open(`${window.location.pathname}?session=${session.id}`, '_blank')
      return undefined as T
    }

    case 'reveal_session_dir':
      return undefined as T

    default:
      throw new Error(`mock: 未实现的命令 ${cmd}`)
  }
}
