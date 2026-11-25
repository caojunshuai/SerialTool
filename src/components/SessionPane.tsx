import { useEffect, useRef, useState } from 'react'
import type { MouseEvent as ReactMouseEvent } from 'react'
import { ClipboardPaste, Copy, Eraser, TextSelect } from 'lucide-react'

import { ContextMenu, type ContextMenuState } from './ContextMenu'
import { SendBar } from './SendBar'
import {
  TerminalView,
  type SearchResult,
  type TerminalHandle,
} from './TerminalView'
import { ViewToolbar } from './ViewToolbar'
import { copyText, readClipboardText } from '../lib/clipboard'
import { invoke, listen } from '../lib/ipc'
import { matchesShortcut } from '../lib/shortcut'
import { useStore } from '../lib/store'
import type {
  ChunkPayload,
  SessionMeta,
  StatusEvent,
  StatusInfo,
  TxPayload,
} from '../lib/types'

/**
 * 一个串口会话的完整视图：事件订阅、终端、工具栏、发送栏。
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
  const shortcutSearch = useStore((s) => s.settings.shortcutSearch)
  const shortcutFocusSend = useStore((s) => s.settings.shortcutFocusSend)
  const updateSettings = useStore((s) => s.updateSettings)
  const setSessionStatus = useStore((s) => s.setSessionStatus)
  const setSessionLines = useStore((s) => s.setSessionLines)
  const disconnectSession = useStore((s) => s.disconnectSession)
  const reconnectSession = useStore((s) => s.reconnectSession)
  const startRecording = useStore((s) => s.startRecording)
  const stopRecording = useStore((s) => s.stopRecording)
  const notify = useStore((s) => s.notify)

  const termRef = useRef<TerminalHandle>(null)

  // 连接状态以本组件为准（独立窗口里 store 没有该会话）
  const [connected, setConnected] = useState(session.connected)
  const [recording, setRecording] = useState(session.recording)
  useEffect(() => {
    setConnected(session.connected)
  }, [session.connected])
  useEffect(() => {
    setRecording(session.recording)
  }, [session.recording])

  const [searchOpen, setSearchOpen] = useState(false)
  /** 每次按搜索快捷键自增：搜索框已打开但失焦时也能重新聚焦 */
  const [searchFocus, setSearchFocus] = useState(0)
  /** 每次按聚焦发送快捷键自增：把焦点切到发送框 */
  const [sendFocus, setSendFocus] = useState(0)
  const [query, setQuery] = useState('')
  const [caseSensitive, setCaseSensitive] = useState(false)
  const [searchResult, setSearchResult] = useState<SearchResult>({
    index: -1,
    count: 0,
  })
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null)

  const sessionId = session.id
  const interactive = session.interactive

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
    })

    void add<TxPayload>('serial://tx', (payload) => {
      if (payload.sessionId !== sessionId) return
      // 交互式终端由设备回显；只读设备把发送内容打到本地，方便确认
      if (!interactive) {
        termRef.current?.writeLocal(`→ ${payload.line.text}`)
      }
    })

    void add<StatusEvent>('serial://status', (payload) => {
      if (payload.sessionId !== sessionId) return
      // 断开后保留标签和历史，用户可点工具栏「连接」重新打开
      if (payload.state === 'error') {
        notify('error', payload.message ?? '串口连接中断')
      }
      setConnected(false)
      useStore.getState().setSessionConnection(sessionId, false)
    })

    return () => {
      alive = false
      disposers.forEach((off) => off())
    }
  }, [sessionId, interactive, notify])

  // 挂载时在终端里打连接标记
  useEffect(() => {
    termRef.current?.writeLocal(
      session.connected
        ? `· 已连接 ${session.portName} @ ${session.baudRate} 波特`
        : '· 会话已断开（点工具栏「连接」重新打开）',
    )
    requestAnimationFrame(() => termRef.current?.fit())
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

  // 状态栏计数只轮询当前激活且已连接的会话
  useEffect(() => {
    if (!active || !connected) return
    let cancelled = false
    const poll = async () => {
      try {
        const status = await invoke<StatusInfo>('get_status', { sessionId })
        if (!cancelled) {
          setSessionStatus(sessionId, status)
          setRecording(status.recording)
        }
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
  }, [active, connected, sessionId, setSessionStatus])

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
      // 模态框打开时不抢焦点和功能键
      if (document.querySelector('[data-modal]')) return
      if (matchesShortcut(event, shortcutSearch)) {
        event.preventDefault()
        event.stopPropagation()
        setSearchOpen(true)
        setSearchFocus((value) => value + 1)
        return
      }
      if (matchesShortcut(event, shortcutFocusSend)) {
        event.preventDefault()
        event.stopPropagation()
        setSendFocus((value) => value + 1)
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
  }, [active, shortcutSearch, shortcutFocusSend])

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

  /** 右键菜单只挂在日志终端区域，其它位置由全局监听拦掉原生菜单 */
  const openContextMenu = (event: ReactMouseEvent<HTMLDivElement>) => {
    event.preventDefault()
    event.stopPropagation()
    const hasSelection = !!termRef.current?.getSelection()
    const canInput = active && interactive && connected
    setContextMenu({
      x: event.clientX,
      y: event.clientY,
      items: [
        {
          key: 'copy',
          label: '复制',
          icon: <Copy size={13} />,
          disabled: !hasSelection,
          onSelect: () => {
            const text = termRef.current?.getSelection() ?? ''
            if (!text) return
            void copyText(text).then((ok) => {
              notify(ok ? 'success' : 'error', ok ? '已复制' : '复制失败')
              termRef.current?.focus()
            })
          },
        },
        {
          key: 'paste',
          label: '粘贴',
          icon: <ClipboardPaste size={13} />,
          disabled: !canInput,
          onSelect: () => {
            void readClipboardText().then((text) => {
              if (text === null) {
                notify('error', '无法读取剪贴板')
                return
              }
              termRef.current?.paste(text)
            })
          },
        },
        {
          key: 'select-all',
          label: '全选',
          icon: <TextSelect size={13} />,
          divider: true,
          onSelect: () => {
            termRef.current?.selectAll()
            termRef.current?.focus()
          },
        },
        {
          key: 'clear',
          label: '清除回滚',
          icon: <Eraser size={13} />,
          onSelect: () => {
            termRef.current?.clear()
            termRef.current?.focus()
          },
        },
      ],
    })
  }

  const toggleConnection = async () => {
    if (connected) {
      const ok = await disconnectSession(sessionId)
      if (!ok) return
      setConnected(false)
      termRef.current?.writeLocal('· 已断开（端口已关闭，可再次连接）')
    } else {
      const ok = await reconnectSession(sessionId)
      if (!ok) return
      setConnected(true)
      termRef.current?.writeLocal(
        `· 已重新连接 ${session.portName} @ ${session.baudRate} 波特`,
      )
    }
  }

  const toggleRecording = async () => {
    if (!connected) return
    if (recording) {
      const info = await stopRecording(sessionId)
      if (!info) return
      setRecording(false)
      termRef.current?.writeLocal(`· 已停止录制 → ${info.dir}`)
    } else {
      const info = await startRecording(sessionId)
      if (!info) return
      setRecording(true)
      termRef.current?.writeLocal(`· 开始录制 → ${info.dir}`)
    }
  }

  return (
    <div className="flex h-full min-h-0 flex-col">
      <ViewToolbar
        searchOpen={searchOpen}
        searchFocus={searchFocus}
        searchShortcut={shortcutSearch}
        query={query}
        caseSensitive={caseSensitive}
        result={searchResult}
        timestamps={settings.timestamps}
        enhance={settings.enhance}
        connected={connected}
        recording={recording}
        readOnly={!interactive}
        localEcho={settings.localEcho}
        onOpenSearch={() => setSearchOpen(true)}
        onCloseSearch={closeSearch}
        onQueryChange={setQuery}
        onToggleCase={() => setCaseSensitive((value) => !value)}
        onPrev={() => searchStep(true)}
        onNext={() => searchStep(false)}
        onToggleRecording={() => void toggleRecording()}
        onToggleTimestamps={() =>
          updateSettings({ timestamps: !settings.timestamps })
        }
        onToggleEnhance={() =>
          updateSettings({ enhance: !settings.enhance })
        }
        onToggleConnection={() => void toggleConnection()}
        onToggleLocalEcho={() =>
          updateSettings({ localEcho: !settings.localEcho })
        }
        onClear={() => termRef.current?.clear()}
      />

      <div
        className="relative min-h-0 flex-1"
        onContextMenu={openContextMenu}
      >
        <TerminalView
          ref={termRef}
          fontSize={settings.fontSize}
          fontFamily={settings.fontFamily}
          scrollback={settings.maxLines}
          theme={settings.theme}
          enhance={settings.enhance}
          timestamps={settings.timestamps}
          rules={settings.highlightRules ?? []}
          readOnly={!active || !interactive || !connected}
          autoCopy={settings.autoCopy}
          localEcho={settings.localEcho}
          onInput={(data) =>
            useStore.getState().terminalInput(sessionId, data)
          }
          onSearchResults={setSearchResult}
          onLines={(lines, rolled) =>
            setSessionLines(sessionId, lines, rolled)
          }
        />
      </div>

      <SendBar
        sessionId={sessionId}
        enabled={connected}
        focusSignal={sendFocus}
        onEscape={() => termRef.current?.focus()}
      />

      <ContextMenu
        state={contextMenu}
        onClose={() => setContextMenu(null)}
      />
    </div>
  )
}
