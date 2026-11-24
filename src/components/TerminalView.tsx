import { forwardRef, useEffect, useImperativeHandle, useRef } from 'react'
import { Terminal } from '@xterm/xterm'
import { FitAddon } from '@xterm/addon-fit'
import { SearchAddon } from '@xterm/addon-search'

import { copyText } from '../lib/clipboard'
import {
  compileRules,
  LogEnhancer,
  stripAnsi,
  type CompiledRule,
} from '../lib/enhance'
import type { HighlightRule } from '../lib/types'

export interface SearchResult {
  index: number
  count: number
}

export interface TerminalHandle {
  /** 设备下行文本（已解码） */
  write: (text: string) => void
  /** 本地生成的行（连接提示、只读模式下的发送回显） */
  writeLocal: (text: string) => void
  clear: () => void
  /** 新连接建立时重置行状态 */
  resetStream: () => void
  focus: () => void
  fit: () => void
  scrollToBottom: () => void
  find: (
    query: string,
    caseSensitive: boolean,
    backwards: boolean,
    incremental: boolean,
  ) => boolean
  clearSearch: () => void
}

interface TerminalViewProps {
  fontSize: number
  scrollback: number
  enhance: boolean
  rules: HighlightRule[]
  readOnly: boolean
  autoCopy: boolean
  localEcho: boolean
  onInput: (data: string) => void
  onSearchResults: (result: SearchResult) => void
}

const ALT_ON = /\x1b\[\?(?:1049|1047|47)h/
const ALT_OFF = /\x1b\[\?(?:1049|1047|47)l/
/** 光标定位 / 清屏：说明对端是屏幕程序（例如不走 alt screen 的 top） */
const SCREEN_SEQ = /\x1b\[[0-9;]*[HfJ]/
/** 屏幕程序退出后回到 shell 提示符，恢复时间戳/高亮 */
const PROMPT_TAIL =
  /(?:^|[\r\n])[^\r\n]{0,80}(?:[#$>]\s?|login:\s*|Password:\s*)$/
const SCREEN_IDLE_MS = 8000
const MAX_SCROLLBACK = 50_000

const SEARCH_DECORATIONS = {
  matchBackground: '#4a3c00',
  matchBorder: '#a16207',
  matchOverviewRuler: '#facc15',
  activeMatchBackground: '#a16207',
  activeMatchBorder: '#fde047',
  activeMatchColorOverviewRuler: '#fbbf24',
}

export const TerminalView = forwardRef<TerminalHandle, TerminalViewProps>(
  function TerminalView(props, ref) {
    const hostRef = useRef<HTMLDivElement>(null)
    const termRef = useRef<Terminal | null>(null)
    const fitRef = useRef<FitAddon | null>(null)
    const searchRef = useRef<SearchAddon | null>(null)
    const enhancerRef = useRef<LogEnhancer>(new LogEnhancer())
    const altRef = useRef(false)
    const screenRef = useRef(false)
    const lastScreenAtRef = useRef(0)
    const suppressCopyRef = useRef(0)

    const enhanceRef = useRef(props.enhance)
    const rulesRef = useRef<CompiledRule[]>([])
    const autoCopyRef = useRef(props.autoCopy)
    const localEchoRef = useRef(props.localEcho)
    const onInputRef = useRef(props.onInput)
    const onResultsRef = useRef(props.onSearchResults)

    useEffect(() => {
      onInputRef.current = props.onInput
    }, [props.onInput])
    useEffect(() => {
      onResultsRef.current = props.onSearchResults
    }, [props.onSearchResults])
    useEffect(() => {
      autoCopyRef.current = props.autoCopy
    }, [props.autoCopy])
    useEffect(() => {
      localEchoRef.current = props.localEcho
    }, [props.localEcho])
    useEffect(() => {
      rulesRef.current = compileRules(props.rules)
    }, [props.rules])
    useEffect(() => {
      enhanceRef.current = props.enhance
      enhancerRef.current.reset()
      screenRef.current = false
      lastScreenAtRef.current = Date.now()
    }, [props.enhance])
    useEffect(() => {
      const term = termRef.current
      if (!term) return
      term.options.disableStdin = props.readOnly
    }, [props.readOnly])
    useEffect(() => {
      const term = termRef.current
      if (!term) return
      term.options.fontSize = props.fontSize
      const host = hostRef.current
      if (host && host.clientWidth > 0) {
        try {
          fitRef.current?.fit()
        } catch {
          /* noop */
        }
      }
    }, [props.fontSize])
    useEffect(() => {
      const term = termRef.current
      if (term) term.options.scrollback = clampScrollback(props.scrollback)
    }, [props.scrollback])

    useEffect(() => {
      const host = hostRef.current
      if (!host) return
      const term = new Terminal({
        fontFamily:
          '"Cascadia Mono", "JetBrains Mono", Consolas, "Microsoft YaHei", monospace',
        fontSize: props.fontSize,
        lineHeight: 1.25,
        cursorBlink: true,
        scrollback: clampScrollback(props.scrollback),
        convertEol: false,
        disableStdin: props.readOnly,
        allowProposedApi: true,
        theme: {
          background: '#080c14',
          foreground: '#d4d4d8',
          cursor: '#38bdf8',
          cursorAccent: '#080c14',
          selectionBackground: 'rgba(56, 189, 248, 0.3)',
          black: '#18181b',
          red: '#f87171',
          green: '#4ade80',
          yellow: '#fbbf24',
          blue: '#60a5fa',
          magenta: '#c084fc',
          cyan: '#22d3ee',
          white: '#e4e4e7',
          brightBlack: '#52525b',
          brightRed: '#fca5a5',
          brightGreen: '#86efac',
          brightYellow: '#fde68a',
          brightBlue: '#93c5fd',
          brightMagenta: '#d8b4fe',
          brightCyan: '#67e8f9',
          brightWhite: '#fafafa',
        },
      })
      const fit = new FitAddon()
      term.loadAddon(fit)
      const search = new SearchAddon()
      term.loadAddon(search)
      term.open(host)
      termRef.current = term
      fitRef.current = fit
      searchRef.current = search
      enhancerRef.current.reset()
      altRef.current = false

      const safeFit = () => {
        if (host.clientWidth === 0 || host.clientHeight === 0) return
        try {
          fit.fit()
        } catch {
          /* 容器尚未布局完成 */
        }
      }
      const raf = requestAnimationFrame(safeFit)
      const observer = new ResizeObserver(safeFit)
      observer.observe(host)

      const dataSub = term.onData((data) => {
        if (localEchoRef.current) term.write(data)
        onInputRef.current(data)
      })

      const resultsSub = search.onDidChangeResults((event) => {
        onResultsRef.current({
          index: event.resultIndex,
          count: event.resultCount,
        })
      })

      let copyTimer: ReturnType<typeof setTimeout> | undefined
      const selectionSub = term.onSelectionChange(() => {
        if (!autoCopyRef.current) return
        if (Date.now() < suppressCopyRef.current) return
        const selection = term.getSelection()
        if (!selection.trim()) return
        if (copyTimer) clearTimeout(copyTimer)
        copyTimer = setTimeout(() => {
          void copyText(selection)
        }, 180)
      })

      term.focus()

      return () => {
        cancelAnimationFrame(raf)
        if (copyTimer) clearTimeout(copyTimer)
        dataSub.dispose()
        resultsSub.dispose()
        selectionSub.dispose()
        observer.disconnect()
        term.dispose()
        termRef.current = null
        fitRef.current = null
        searchRef.current = null
      }
    }, [])

    useImperativeHandle(
      ref,
      () => {
        const emit = (text: string) => {
          const term = termRef.current
          if (!term || !text) return
          if (enhanceRef.current && !altRef.current && !screenRef.current) {
            term.write(
              enhancerRef.current.push(text, rulesRef.current, true),
            )
          } else {
            term.write(text)
          }
        }

        const writeStream = (text: string) => {
          const term = termRef.current
          if (!term || !text) return
          let rest = text
          let guard = 0
          while (rest && guard++ < 200) {
            // 已在 alt screen：原样透传，直到看到退出序列
            if (altRef.current) {
              const off = ALT_OFF.exec(rest)
              if (!off) {
                term.write(rest)
                return
              }
              term.write(rest.slice(0, off.index + off[0].length))
              altRef.current = false
              enhancerRef.current.reset()
              rest = rest.slice(off.index + off[0].length)
              continue
            }
            // 屏幕程序（如 top）模式：原样透传，避免时间戳挤歪列宽
            if (screenRef.current) {
              term.write(rest)
              return
            }

            const altOn = ALT_ON.exec(rest)
            const screenOn = SCREEN_SEQ.exec(rest)
            let index = -1
            let sequence = ''
            let kind: 'alt' | 'screen' | null = null
            if (altOn && (!screenOn || altOn.index <= screenOn.index)) {
              index = altOn.index
              sequence = altOn[0]
              kind = 'alt'
            } else if (screenOn) {
              index = screenOn.index
              sequence = screenOn[0]
              kind = 'screen'
            }
            if (!kind) {
              emit(rest)
              return
            }
            emit(rest.slice(0, index))
            term.write(sequence)
            enhancerRef.current.reset()
            if (kind === 'alt') {
              altRef.current = true
            } else {
              screenRef.current = true
              lastScreenAtRef.current = Date.now()
            }
            rest = rest.slice(index + sequence.length)
          }
        }

        return {
          write(text: string) {
            const term = termRef.current
            if (!term || !text) return
            // xterm 自己解析 alt screen，这里以它的缓冲区状态为准做校正，
            // 防止切换序列被拆包时误判
            altRef.current = term.buffer.active.type === 'alternate'

            if (screenRef.current) {
              if (SCREEN_SEQ.test(text)) lastScreenAtRef.current = Date.now()
              const plain = stripAnsi(text)
              const backToPrompt = plain ? PROMPT_TAIL.test(plain) : false
              const idle = Date.now() - lastScreenAtRef.current > SCREEN_IDLE_MS
              if (backToPrompt || idle) {
                screenRef.current = false
                // 回到提示符时后续输入还在同一行，不要补时间戳
                enhancerRef.current.reset(!backToPrompt)
              }
              term.write(text)
              return
            }

            writeStream(text)
          },
          writeLocal(text: string) {
            const term = termRef.current
            if (!term) return
            const prefix = term.buffer.active.cursorX > 0 ? '\r\n' : ''
            writeStream(prefix + text + '\r\n')
          },
          clear() {
            enhancerRef.current.reset()
            altRef.current = false
            screenRef.current = false
            termRef.current?.reset()
          },
          resetStream() {
            enhancerRef.current.reset()
            altRef.current = false
            screenRef.current = false
          },
          focus() {
            termRef.current?.focus()
          },
          fit() {
            try {
              fitRef.current?.fit()
            } catch {
              /* noop */
            }
          },
          scrollToBottom() {
            termRef.current?.scrollToBottom()
          },
          find(
            query: string,
            caseSensitive: boolean,
            backwards: boolean,
            incremental: boolean,
          ) {
            const search = searchRef.current
            if (!search) return false
            if (!query) {
              search.clearDecorations()
              return false
            }
            suppressCopyRef.current = Date.now() + 400
            const options = {
              caseSensitive,
              incremental,
              decorations: SEARCH_DECORATIONS,
            }
            return backwards
              ? search.findPrevious(query, options)
              : search.findNext(query, options)
          },
          clearSearch() {
            suppressCopyRef.current = Date.now() + 200
            searchRef.current?.clearDecorations()
          },
        }
      },
      [],
    )

    return (
      <div className="h-full w-full overflow-hidden bg-[#080c14] px-1 pt-1">
        <div ref={hostRef} className="h-full w-full" />
      </div>
    )
  },
)

function clampScrollback(value: number): number {
  if (!Number.isFinite(value)) return 20_000
  return Math.min(MAX_SCROLLBACK, Math.max(1_000, Math.floor(value)))
}
