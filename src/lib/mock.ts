import type {
  ConnectInfo,
  LogLine,
  Macro,
  Profile,
  Settings,
  StatusInfo,
} from './types'

/* 浏览器里没有 Tauri 后端时使用的假实现，便于 UI 调试 */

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
      maxLines: 200_000,
      showTimestamps: true,
      autoCopy: true,
      saveSession: true,
      localEcho: false,
      fontSize: 13,
      activeView: 'log',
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
        createdAt: seedTime - 60_000,
        updatedAt: seedTime - 60_000,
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

let connected = false
let sessionId = 0
let rxBytes = 0
let txBytes = 0
let currentPort = ''
let currentBaud = 115200
let tick = 0
let inputBuf = ''
let lastCr = false
let timer: ReturnType<typeof setInterval> | undefined

function tsNow(): string {
  const d = new Date()
  const p = (n: number, w = 2) => String(n).padStart(w, '0')
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`
}

function emitChunk(lines: LogLine[], text: string) {
  emit('serial://chunk', { sessionId, lines, text })
}

function fakeLine(): string {
  tick += 1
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

function startDemo() {
  timer = setInterval(() => {
    const line = fakeLine()
    rxBytes += line.length
    emitChunk([{ ts: tsNow(), dir: 'rx', text: line }], line + '\r\n')
  }, 900)
}

function runDemoCommand(): { text: string; lines: LogLine[] } {
  const cmd = inputBuf.trim()
  inputBuf = ''
  const lines: LogLine[] = []
  let out = ''
  if (cmd) lines.push({ ts: tsNow(), dir: 'rx', text: `root@demo:~# ${cmd}` })
  const push = (line: string) => {
    out += line + '\r\n'
    lines.push({ ts: tsNow(), dir: 'rx', text: line })
  }
  switch (cmd) {
    case '':
      break
    case 'help':
      push('help | uname -a | ls | pwd | date | uptime | echo <text> | clear')
      break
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
      push(` 12:34:56 up ${Math.floor(tick / 60)} min, 1 user, load average: 0.08, 0.12, 0.09`)
      break
    default:
      if (cmd.startsWith('echo ')) push(cmd.slice(5))
      else push(`sh: ${cmd}: command not found`)
  }
  out += 'root@demo:~# '
  return { text: out, lines }
}

function demoWrite(data: string) {
  let echo = ''
  const lines: LogLine[] = []
  for (const ch of data) {
    if (ch === '\r') {
      lastCr = true
      echo += '\r\n'
      const result = runDemoCommand()
      echo += result.text
      lines.push(...result.lines)
    } else if (ch === '\n') {
      if (lastCr) {
        lastCr = false
      } else {
        echo += '\r\n'
        const result = runDemoCommand()
        echo += result.text
        lines.push(...result.lines)
      }
    } else if (ch === '\x7f' || ch === '\b') {
      if (inputBuf) {
        inputBuf = inputBuf.slice(0, -1)
        echo += '\b \b'
      }
    } else if (ch === '\x03') {
      inputBuf = ''
      echo += '^C\r\nroot@demo:~# '
    } else if (ch >= ' ' || ch === '\t') {
      inputBuf += ch
      echo += ch
    }
  }
  rxBytes += echo.length
  if (echo || lines.length) emitChunk(lines, echo)
}

function stopDemo() {
  if (timer !== undefined) {
    clearInterval(timer)
    timer = undefined
  }
}

function sendInput(args: Record<string, unknown>) {
  if (!connected) throw new Error('未连接')
  const data = String(args.data ?? '')
  const asHex = Boolean(args.asHex)
  const log = Boolean(args.log)
  const display = args.display as string | undefined
  const bytes = asHex
    ? Math.floor(data.replace(/[^0-9a-fA-F]/g, '').length / 2)
    : new TextEncoder().encode(data).length
  txBytes += bytes
  if (log) {
    emit('serial://tx', {
      sessionId,
      line: {
        ts: tsNow(),
        dir: 'tx',
        text: display ?? data.replace(/[\r\n]+$/, ''),
      },
    })
  }
  if (currentPort === 'demo://live') demoWrite(data)
}

export async function mockInvoke<T>(
  cmd: string,
  args: Record<string, unknown> = {},
): Promise<T> {
  await new Promise((resolve) => setTimeout(resolve, 25))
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

    case 'connect': {
      if (connected) throw new Error('已有连接，请先断开')
      const profile = args.profile as Profile
      sessionId += 1
      connected = true
      currentPort = profile.portName
      currentBaud = profile.baudRate
      rxBytes = 0
      txBytes = 0
      tick = 0
      inputBuf = ''
      lastCr = false
      if (currentPort === 'demo://live') {
        // 稍后推送，确保前端已经拿到 sessionId
        setTimeout(() => {
          emitChunk(
            [{ ts: tsNow(), dir: 'sys', text: '演示设备已连接（模拟 Linux 终端）' }],
            'SerialTool demo device (emulated Linux 6.1.0)\r\nroot@demo:~# ',
          )
        }, 60)
        startDemo()
      }
      return {
        sessionId,
        portName: profile.portName,
        baudRate: profile.baudRate,
        sessionDir: null,
      } satisfies ConnectInfo as unknown as T
    }

    case 'disconnect':
      stopDemo()
      connected = false
      return undefined as T

    case 'send_input':
      sendInput(args)
      return undefined as T

    case 'set_lines':
      return undefined as T

    case 'get_status':
      return {
        connected,
        portName: connected ? currentPort : null,
        baudRate: connected ? currentBaud : null,
        profileName: null,
        sessionId: connected ? sessionId : null,
        rxBytes,
        txBytes,
        sessionDir: null,
      } satisfies StatusInfo as unknown as T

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

    case 'reveal_session_dir':
      return undefined as T

    default:
      throw new Error(`mock: 未实现的命令 ${cmd}`)
  }
}
