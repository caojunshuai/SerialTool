import { Plug, RefreshCw, ScrollText, Settings, Terminal, Unplug } from 'lucide-react'

import { BAUD_RATES } from '../lib/constants'
import { useStore } from '../lib/store'
import { Button, cx, IconButton, Input, Select } from './ui'

export function TopBar({ onOpenSettings }: { onOpenSettings: () => void }) {
  const ports = useStore((s) => s.ports)
  const draftPort = useStore((s) => s.draftPort)
  const draftBaud = useStore((s) => s.draftBaud)
  const connection = useStore((s) => s.connection)
  const busy = useStore((s) => s.busy)
  const view = useStore((s) => s.settings.activeView)
  const refreshPorts = useStore((s) => s.refreshPorts)
  const setDraft = useStore((s) => s.setDraft)
  const connect = useStore((s) => s.connect)
  const disconnect = useStore((s) => s.disconnect)
  const setView = useStore((s) => s.setView)

  const connected = Boolean(connection)

  return (
    <header className="flex h-12 shrink-0 items-center gap-2 border-b border-white/10 bg-[#0a0e17] px-3">
      <div className="flex select-none items-center gap-2 pr-1">
        <div className="grid h-6 w-6 place-items-center rounded-md bg-gradient-to-br from-emerald-400 to-sky-500 text-[10px] font-black text-[#04131a]">
          ST
        </div>
        <span className="text-[13px] font-semibold tracking-wide text-zinc-100">
          SerialTool
        </span>
      </div>

      <div className="mx-1 h-5 w-px bg-white/10" />

      <Select
        value={draftPort}
        onChange={(event) => setDraft({ port: event.target.value })}
        disabled={connected || busy}
        className="w-[288px] shrink-0"
        title="串口"
      >
        {ports.length === 0 && <option value="">未发现串口</option>}
        {!ports.some((port) => port.portName === draftPort) && draftPort && (
          <option value={draftPort}>{draftPort}</option>
        )}
        {ports.map((port) => (
          <option key={port.portName} value={port.portName}>
            {port.label}
          </option>
        ))}
      </Select>

      <IconButton
        title="刷新串口列表"
        onClick={() => void refreshPorts()}
        disabled={connected}
      >
        <RefreshCw size={14} />
      </IconButton>

      <Input
        list="baud-rates"
        value={draftBaud || ''}
        onChange={(event) => {
          const digits = event.target.value.replace(/[^\d]/g, '')
          setDraft({ baud: digits ? Number(digits) : 0 })
        }}
        onBlur={() => {
          if (!draftBaud || draftBaud < 50) setDraft({ baud: 115200 })
        }}
        disabled={connected}
        className="w-[104px] shrink-0 font-mono"
        title="波特率，可直接输入自定义值"
      />
      <datalist id="baud-rates">
        {BAUD_RATES.map((rate) => (
          <option key={rate} value={rate} />
        ))}
      </datalist>

      <Button
        variant={connected ? 'danger' : 'primary'}
        onClick={() => {
          if (connected) void disconnect()
          else void connect()
        }}
        disabled={busy || (!connected && !draftPort)}
        className="min-w-[86px]"
      >
        {connected ? <Unplug size={13} /> : <Plug size={13} />}
        {connected ? '断开' : busy ? '连接中…' : '连接'}
      </Button>

      <div className="flex-1" />

      <div className="flex shrink-0 items-center rounded-md border border-white/10 bg-black/25 p-0.5">
        <button
          type="button"
          onClick={() => setView('log')}
          className={cx(
            'flex h-6 items-center gap-1.5 rounded px-2.5 text-[11px] transition-colors',
            view === 'log'
              ? 'bg-white/[0.09] text-zinc-100 shadow-sm'
              : 'text-zinc-500 hover:text-zinc-300',
          )}
        >
          <ScrollText size={12} />
          日志
        </button>
        <button
          type="button"
          onClick={() => setView('terminal')}
          className={cx(
            'flex h-6 items-center gap-1.5 rounded px-2.5 text-[11px] transition-colors',
            view === 'terminal'
              ? 'bg-white/[0.09] text-zinc-100 shadow-sm'
              : 'text-zinc-500 hover:text-zinc-300',
          )}
        >
          <Terminal size={12} />
          终端
        </button>
      </div>

      <IconButton title="设置" onClick={onOpenSettings}>
        <Settings size={15} />
      </IconButton>
    </header>
  )
}
