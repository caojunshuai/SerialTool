import { useEffect, useRef, useState } from 'react'

import { MacroModal } from './components/MacroModal'
import { ProfileModal } from './components/ProfileModal'
import { SendBar } from './components/SendBar'
import { SettingsModal } from './components/SettingsModal'
import { Sidebar } from './components/Sidebar'
import { StatusBar } from './components/StatusBar'
import {
  TerminalView,
  type SearchResult,
  type TerminalHandle,
} from './components/TerminalView'
import { Toast } from './components/Toast'
import { TopBar } from './components/TopBar'
import { ViewToolbar } from './components/ViewToolbar'
import { stripAnsi } from './lib/enhance'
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

/** 行尾像 shell 提示符，或出现登录提示，就认为对端是终端 */
const PROMPT_RE =
  /(?:^|[\r\n])[^\r\n]{0,80}(?:[#$>]\s?|login:\s*|Password:\s*)$/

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

  const termRef = useRef<TerminalHandle>(null)
  const prevConnectionRef = useRef<AppConnection | null>(null)

  const [interactive, setInteractive] = useState(false)
  const interactiveRef = useRef(false)
  const promptTailRef = useRef('')

  const [searchOpen, setSearchOpen] = useState(false)
  const [query, setQuery] = useState('')
  const [caseSensitive, setCaseSensitive] = useState(false)
  const [searchResult, setSearchResult] = useState<SearchResult>({
    index: -1,
    count: 0,
  })

  const [profileModal, setProfileModal] = useState<{
    open: boolean
    profile: Profile | null
  }>({ open: false, profile: null })
  const [macroModal, setMacroModal] = useState<{
    open: boolean
    macro: Macro | null
  }>({ open: false, macro: null })
  const [settingsOpen, setSettingsOpen] = useState(false)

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
      if (!payload.text) return
      termRef.current?.write(payload.text)

      // 被动识别对端是否为终端：出现提示符 / 登录提示即放开输入
      if (!interactiveRef.current) {
        const plain = stripAnsi(payload.text)
        if (plain) {
          const tail = (promptTailRef.current + plain).slice(-500)
          promptTailRef.current = tail
          if (PROMPT_RE.test(tail)) {
            interactiveRef.current = true
            setInteractive(true)
          }
        }
      }
    })

    void register<TxPayload>('serial://tx', (payload) => {
      const active = useStore.getState().connection?.sessionId
      if (active === undefined || payload.sessionId !== active) return
      // 交互式终端由设备回显；只读设备把发送内容打到本地，方便确认
      if (!interactiveRef.current) {
        termRef.current?.writeLocal(`→ ${payload.line.text}`)
      }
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

  // 连接 / 断开：重置识别状态并在终端里打标记
  useEffect(() => {
    const prev = prevConnectionRef.current
    prevConnectionRef.current = connection
    if (connection && (!prev || prev.sessionId !== connection.sessionId)) {
      promptTailRef.current = ''
      interactiveRef.current = false
      setInteractive(false)
      termRef.current?.resetStream()
      termRef.current?.writeLocal(
        `· 已连接 ${connection.portName} @ ${connection.baudRate} 波特`,
      )
      requestAnimationFrame(() => {
        termRef.current?.fit()
        termRef.current?.focus()
        termRef.current?.scrollToBottom()
      })
    } else if (!connection && prev) {
      termRef.current?.writeLocal('· 连接已断开')
      interactiveRef.current = false
      setInteractive(false)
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

  // 快捷键（捕获阶段，避免 Ctrl+F / Ctrl+1~9 被 xterm 当作字节发给设备）
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.ctrlKey && event.key.toLowerCase() === 'f') {
        event.preventDefault()
        event.stopPropagation()
        setSearchOpen(true)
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
          event.stopPropagation()
          void useStore.getState().sendMacro(macro)
        }
        return
      }
      if (event.key === 'Escape') setSearchOpen(false)
    }
    window.addEventListener('keydown', onKeyDown, true)
    return () => window.removeEventListener('keydown', onKeyDown, true)
  }, [])

  // 搜索防抖：输入时高亮全部并跳到第一个
  useEffect(() => {
    if (!searchOpen) return
    const timer = setTimeout(() => {
      if (!query) {
        termRef.current?.clearSearch()
        setSearchResult({ index: -1, count: 0 })
        return
      }
      termRef.current?.find(query, caseSensitive, false, true)
    }, 180)
    return () => clearTimeout(timer)
  }, [query, caseSensitive, searchOpen])

  const closeSearch = () => {
    setSearchOpen(false)
    setQuery('')
    setSearchResult({ index: -1, count: 0 })
    termRef.current?.clearSearch()
  }

  const searchStep = (backwards: boolean) => {
    if (!query) return
    termRef.current?.find(query, caseSensitive, backwards, false)
  }

  const toggleInteractive = () => {
    const next = !interactiveRef.current
    interactiveRef.current = next
    setInteractive(next)
    if (next) termRef.current?.focus()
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
            searchOpen={searchOpen}
            query={query}
            caseSensitive={caseSensitive}
            result={searchResult}
            enhance={settings.enhance}
            interactive={interactive}
            localEcho={settings.localEcho}
            onOpenSearch={() => setSearchOpen(true)}
            onCloseSearch={closeSearch}
            onQueryChange={setQuery}
            onToggleCase={() => setCaseSensitive((value) => !value)}
            onPrev={() => searchStep(true)}
            onNext={() => searchStep(false)}
            onToggleEnhance={() =>
              updateSettings({ enhance: !settings.enhance })
            }
            onToggleInteractive={toggleInteractive}
            onToggleLocalEcho={() =>
              updateSettings({ localEcho: !settings.localEcho })
            }
            onClear={() => termRef.current?.clear()}
          />

          <div className="relative min-h-0 flex-1">
            <TerminalView
              ref={termRef}
              fontSize={settings.fontSize}
              scrollback={settings.maxLines}
              enhance={settings.enhance}
              rules={settings.highlightRules ?? []}
              readOnly={!interactive}
              autoCopy={settings.autoCopy}
              localEcho={settings.localEcho}
              onInput={(data) => useStore.getState().terminalInput(data)}
              onSearchResults={setSearchResult}
            />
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
