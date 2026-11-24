import { useEffect, useRef, useState } from 'react'

import { SendBar } from './SendBar'
import {
  TerminalView,
  type SearchResult,
  type TerminalHandle,
} from './TerminalView'
import { ViewToolbar } from './ViewToolbar'
import { stripAnsi } from '../lib/enhance'
import { invoke, listen } from '../lib/ipc'
import { useStore } from '../lib/store'
import type {
  ChunkPayload,
  SessionMeta,
  StatusEvent,
  StatusInfo,
  TxPayload,
} from '../lib/types'

/** 行尾像 shell 提示符，或出现登录提示，就认为对端是终端 */
const PROMPT_RE =
  /(?:^|[\r\n])[^\r\n]{0,80}(?:[#$>]\s?|login:\s*|Password:\s*)$/

/**
 * 一个串口会话的完整视图：事件订阅、终端、工具栏、发送栏、交互识别。
 * 每个会话独立挂载（隐藏不销毁），切换连接不会丢终端缓冲。
 */
export function SessionPane({
  session,
  active,
}: {
  session: SessionMeta
  active: boolean
}) {
  const settings = useStore((s) => s.settings)
  const updateSettings = useStore((s) => s.updateSettings)
  const setSessionStatus = useStore((s) => s.setSessionStatus)
  const notify = useStore((s) => s.notify)

  const termRef = useRef<TerminalHandle>(null)
  const interactiveRef = useRef(false)
  const [interactive, setInteractive] = useState(false)
  const promptTailRef = useRef('')

  const [searchOpen, setSearchOpen] = useState(false)
  const [query, setQuery] = useState('')
  const [caseSensitive, setCaseSensitive] = useState(false)
  const [searchResult, setSearchResult] = useState<SearchResult>({
    index: -1,
    count: 0,
  })

  const sessionId = session.id

  // 本会话的事件订阅：只处理自己的 sessionId
  useEffect(() => {
    let alive = true
    const disposers: (() => void)[] = []

    const add = async <T,>(event: string, handler: (payload: T) => void) => {
      const off = await listen<T>(event, handler)
      if (!alive) {
        off()
        return
      }
      disposers.push(off)
    }

    void add<ChunkPayload>('serial://chunk', (payload) => {
      if (payload.sessionId !== sessionId || !payload.text) return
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

    void add<TxPayload>('serial://tx', (payload) => {
      if (payload.sessionId !== sessionId) return
      // 交互式终端由设备回显；只读设备把发送内容打到本地，方便确认
      if (!interactiveRef.current) {
        termRef.current?.writeLocal(`→ ${payload.line.text}`)
      }
    })

    void add<StatusEvent>('serial://status', (payload) => {
      if (payload.sessionId !== sessionId) return
      if (payload.state === 'error') {
        notify('error', payload.message ?? '串口连接中断')
        void useStore.getState().closeSession(sessionId)
      } else if (payload.state === 'closed') {
        void useStore.getState().closeSession(sessionId)
      }
    })

    return () => {
      alive = false
      disposers.forEach((off) => off())
    }
  }, [sessionId, notify])

  // 挂载/卸载时在终端里打连接标记
  useEffect(() => {
    termRef.current?.writeLocal(
      `· 已连接 ${session.portName} @ ${session.baudRate} 波特`,
    )
    requestAnimationFrame(() => termRef.current?.fit())
    return () => {
      termRef.current?.writeLocal('· 连接已断开')
    }
    // 会话由 key 保证一会话一实例
  }, [])

  // 切到这个会话时重新适配尺寸并聚焦
  useEffect(() => {
    if (!active) return
    const raf = requestAnimationFrame(() => {
      termRef.current?.fit()
      termRef.current?.focus()
      termRef.current?.scrollToBottom()
    })
    return () => cancelAnimationFrame(raf)
  }, [active])

  // 状态栏计数只轮询当前激活会话
  useEffect(() => {
    if (!active) return
    let cancelled = false
    const poll = async () => {
      try {
        const status = await invoke<StatusInfo>('get_status', { sessionId })
        if (!cancelled) setSessionStatus(sessionId, status)
      } catch {
        /* 会话已关闭时忽略 */
      }
    }
    void poll()
    const timer = setInterval(poll, 500)
    return () => {
      cancelled = true
      clearInterval(timer)
    }
  }, [active, sessionId, setSessionStatus])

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

  // 快捷键只对激活会话生效
  useEffect(() => {
    if (!active) return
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
  }, [active])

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

  return (
    <div className="flex h-full min-h-0 flex-col">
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
          readOnly={!active || !interactive}
          autoCopy={settings.autoCopy}
          localEcho={settings.localEcho}
          onInput={(data) =>
            useStore.getState().terminalInput(sessionId, data)
          }
          onSearchResults={setSearchResult}
        />
      </div>

      <SendBar sessionId={sessionId} enabled />
    </div>
  )
}
