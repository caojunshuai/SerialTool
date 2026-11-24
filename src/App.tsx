import { useEffect, useRef, useState } from 'react'

import { LogView, type LogViewHandle } from './components/LogView'
import { MacroModal } from './components/MacroModal'
import { ProfileModal } from './components/ProfileModal'
import { SendBar } from './components/SendBar'
import { SettingsModal } from './components/SettingsModal'
import { Sidebar } from './components/Sidebar'
import { StatusBar } from './components/StatusBar'
import { TerminalView, type TerminalHandle } from './components/TerminalView'
import { Toast } from './components/Toast'
import { TopBar } from './components/TopBar'
import { ViewToolbar } from './components/ViewToolbar'
import { invoke, listen } from './lib/ipc'
import { useStore } from './lib/store'
import type {
  AppConnection,
  ChunkPayload,
  Macro,
  Profile,
  StatusEvent,
  StatusInfo,
  TxPayload,
} from './lib/types'

export default function App() {
  const ready = useStore((s) => s.ready)
  const init = useStore((s) => s.init)
  const settings = useStore((s) => s.settings)
  const connection = useStore((s) => s.connection)
  const macros = useStore((s) => s.macros)
  const loopingId = useStore((s) => s.loopingMacroId)
  const setLooping = useStore((s) => s.setLooping)
  const sendMacro = useStore((s) => s.sendMacro)
  const updateSettings = useStore((s) => s.updateSettings)

  const logRef = useRef<LogViewHandle>(null)
  const termRef = useRef<TerminalHandle>(null)
  const prevConnectionRef = useRef<AppConnection | null>(null)

  const [follow, setFollow] = useState(true)
  const [searchOpen, setSearchOpen] = useState(false)
  const [query, setQuery] = useState('')
  const [caseSensitive, setCaseSensitive] = useState(false)
  const [matchCount, setMatchCount] = useState(0)
  const [matchIndex, setMatchIndex] = useState(0)

  const [profileModal, setProfileModal] = useState<{
    open: boolean
    profile: Profile | null
  }>({ open: false, profile: null })
  const [macroModal, setMacroModal] = useState<{
    open: boolean
    macro: Macro | null
  }>({ open: false, macro: null })
  const [settingsOpen, setSettingsOpen] = useState(false)

  const view = settings.activeView

  useEffect(() => {
    void init()
  }, [init])

  // 串口数据 / 状态事件
  useEffect(() => {
    let alive = true
    const disposers: (() => void)[] = []

    const register = async <T,>(
      event: string,
      handler: (payload: T) => void,
    ) => {
      const off = await listen<T>(event, handler)
      if (!alive) {
        off()
        return
      }
      disposers.push(off)
    }

    void register<ChunkPayload>('serial://chunk', (payload) => {
      const active = useStore.getState().connection?.sessionId
      if (active === undefined || payload.sessionId !== active) return
      if (payload.lines.length > 0) logRef.current?.append(payload.lines)
      if (payload.text) termRef.current?.write(payload.text)
    })

    void register<TxPayload>('serial://tx', (payload) => {
      const active = useStore.getState().connection?.sessionId
      if (active === undefined || payload.sessionId !== active) return
      logRef.current?.append([payload.line])
    })

    void register<StatusEvent>('serial://status', (payload) => {
      const active = useStore.getState().connection?.sessionId
      if (active === undefined || payload.sessionId !== active) return
      if (payload.state === 'error') {
        useStore
          .getState()
          .notify('error', payload.message ?? '串口连接中断')
        void useStore.getState().disconnect()
      } else if (payload.state === 'closed') {
        void useStore.getState().disconnect()
      }
    })

    return () => {
      alive = false
      disposers.forEach((off) => off())
    }
  }, [])

  // 连接 / 断开时在日志里打标记
  useEffect(() => {
    const prev = prevConnectionRef.current
    prevConnectionRef.current = connection
    if (connection && (!prev || prev.sessionId !== connection.sessionId)) {
      setFollow(true)
      logRef.current?.appendSystem(
        `已连接 ${connection.portName} @ ${connection.baudRate} 波特`,
      )
      requestAnimationFrame(() => termRef.current?.fit())
    } else if (!connection && prev) {
      logRef.current?.appendSystem('连接已断开')
      setFollow(true)
    }
  }, [connection])

  // 状态栏计数轮询
  useEffect(() => {
    if (!connection) return
    let cancelled = false
    const poll = async () => {
      try {
        const status = await invoke<StatusInfo>('get_status')
        if (!cancelled) useStore.setState({ status })
      } catch {
        /* 忽略单次失败 */
      }
    }
    void poll()
    const timer = setInterval(poll, 500)
    return () => {
      cancelled = true
      clearInterval(timer)
    }
  }, [connection])

  // 循环发送
  useEffect(() => {
    if (!loopingId) return
    if (!connection) {
      setLooping(null)
      return
    }
    const macro = macros.find((item) => item.id === loopingId)
    if (!macro || !macro.loopMs) {
      setLooping(null)
      return
    }
    void sendMacro(macro)
    const timer = setInterval(
      () => void sendMacro(macro),
      Math.max(50, macro.loopMs),
    )
    return () => clearInterval(timer)
  }, [loopingId, macros, connection, sendMacro, setLooping])

  // 视图切换
  useEffect(() => {
    if (view === 'terminal') {
      setSearchOpen(false)
      requestAnimationFrame(() => {
        termRef.current?.fit()
        termRef.current?.focus()
        termRef.current?.scrollToBottom()
      })
    } else {
      // 切回日志时总是回到最新，避免隐藏期间重新布局把"跟随"判成暂停
      setFollow(true)
      requestAnimationFrame(() => logRef.current?.scrollToBottom())
    }
  }, [view])

  // 快捷键
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.ctrlKey && event.key.toLowerCase() === 'f') {
        event.preventDefault()
        if (useStore.getState().settings.activeView === 'log') {
          setSearchOpen(true)
        }
        return
      }
      if (
        event.ctrlKey &&
        !event.altKey &&
        !event.shiftKey &&
        /^[1-9]$/.test(event.key)
      ) {
        const macro = useStore.getState().macros[Number(event.key) - 1]
        if (macro) {
          event.preventDefault()
          void useStore.getState().sendMacro(macro)
        }
        return
      }
      if (event.key === 'Escape') setSearchOpen(false)
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [])

  // 搜索计数（防抖）
  useEffect(() => {
    if (view !== 'log' || !searchOpen || !query) {
      setMatchCount(0)
      setMatchIndex(0)
      return
    }
    const timer = setTimeout(() => {
      const total = logRef.current?.recount(query, caseSensitive) ?? 0
      setMatchCount(total)
      setMatchIndex(total > 0 ? 1 : 0)
    }, 200)
    return () => clearTimeout(timer)
  }, [query, caseSensitive, searchOpen, view])

  const search = (dir: 1 | -1) => {
    if (!query) return
    const position = logRef.current?.findNext(dir) ?? 0
    const total = logRef.current?.recount(query, caseSensitive) ?? 0
    setMatchIndex(position)
    setMatchCount(total)
    setFollow(false)
  }

  const clearView = () => {
    if (view === 'log') {
      logRef.current?.clear()
      setMatchCount(0)
      setMatchIndex(0)
    } else {
      termRef.current?.clear()
    }
  }

  if (!ready) {
    return (
      <div className="grid h-full place-items-center bg-[#070a11] text-xs text-zinc-500">
        正在加载…
      </div>
    )
  }

  return (
    <div className="flex h-full min-h-0 flex-col bg-[#070a11]">
      <TopBar onOpenSettings={() => setSettingsOpen(true)} />

      <div className="flex min-h-0 flex-1">
        <Sidebar
          onEditProfile={(profile) =>
            setProfileModal({ open: true, profile })
          }
          onEditMacro={(macro) => setMacroModal({ open: true, macro })}
        />

        <main className="flex min-w-0 flex-1 flex-col">
          <ViewToolbar
            view={view}
            searchOpen={searchOpen}
            query={query}
            caseSensitive={caseSensitive}
            count={matchCount}
            index={matchIndex}
            follow={follow}
            localEcho={settings.localEcho}
            onOpenSearch={() => setSearchOpen(true)}
            onCloseSearch={() => {
              setSearchOpen(false)
              setQuery('')
            }}
            onQueryChange={setQuery}
            onToggleCase={() => setCaseSensitive((value) => !value)}
            onPrev={() => search(-1)}
            onNext={() => search(1)}
            onToggleFollow={() => setFollow((value) => !value)}
            onToggleLocalEcho={() =>
              updateSettings({ localEcho: !settings.localEcho })
            }
            onClear={clearView}
            onOpenRules={() => setSettingsOpen(true)}
          />

          <div className="relative min-h-0 flex-1">
            <div className={view === 'log' ? 'absolute inset-0' : 'hidden'}>
              <LogView
                ref={logRef}
                rules={settings.highlightRules ?? []}
                query={query}
                caseSensitive={caseSensitive}
                follow={follow}
                onFollowChange={setFollow}
                autoCopy={settings.autoCopy}
                showTimestamps={settings.showTimestamps}
                maxLines={settings.maxLines}
                fontSize={settings.fontSize}
              />
            </div>
            <div
              className={view === 'terminal' ? 'absolute inset-0' : 'hidden'}
            >
              <TerminalView
                ref={termRef}
                fontSize={settings.fontSize}
                localEcho={settings.localEcho}
                onInput={(data) => useStore.getState().terminalInput(data)}
              />
            </div>
          </div>

          <SendBar />
        </main>
      </div>

      <StatusBar />

      <ProfileModal
        open={profileModal.open}
        profile={profileModal.profile}
        onClose={() => setProfileModal({ open: false, profile: null })}
      />
      <MacroModal
        open={macroModal.open}
        macro={macroModal.macro}
        onClose={() => setMacroModal({ open: false, macro: null })}
      />
      <SettingsModal
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
      />
      <Toast />
    </div>
  )
}
