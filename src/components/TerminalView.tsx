import { forwardRef, useEffect, useImperativeHandle, useRef } from 'react'
import { Terminal, type IMarker } from '@xterm/xterm'
import { FitAddon } from '@xterm/addon-fit'
import { SearchAddon } from '@xterm/addon-search'

import { copyText } from '../lib/clipboard'
import { clampScrollback } from '../lib/constants'
import {
  compileRules,
  LogEnhancer,
  stripAnsi,
  type CompiledRule,
} from '../lib/enhance'
import { DEFAULT_FONT_FAMILY } from '../lib/fonts'
import type { HighlightRule, ThemeMode } from '../lib/types'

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
  /** 当前选中的文本（没有选中时为空串） */
  getSelection: () => string
  selectAll: () => void
  /** 粘贴文本走终端输入通道，括号粘贴等交给 xterm 处理 */
  paste: (text: string) => void
}

interface TerminalViewProps {
  fontSize: number
  fontFamily: string
  scrollback: number
  theme: ThemeMode
  enhance: boolean
  timestamps: boolean
  rules: HighlightRule[]
  readOnly: boolean
  autoCopy: boolean
  localEcho: boolean
  onInput: (data: string) => void
  onSearchResults: (result: SearchResult) => void
  /** 已接收行数与是否已触发回滚（滚出缓冲区的旧行被丢弃） */
  onLines?: (lines: number, rolled: boolean) => void
}

const ALT_ON = /\x1b\[\?(?:1049|1047|47)h/
const ALT_OFF = /\x1b\[\?(?:1049|1047|47)l/
/** 光标定位（HVP）：走全屏刷新的程序会用到，例如不走 alt screen 的 top */
const SCREEN_SEQ = /\x1b\[[0-9;]*H/
/** 屏幕程序退出后回到 shell 提示符，恢复高亮与时间戳 */
const PROMPT_TAIL =
  /(?:^|[\r\n])[^\r\n]{0,80}(?:[#$>]\s?|login:\s*|Password:\s*)$/
const SCREEN_IDLE_MS = 8000
/** 行尾最多压这么久，等整行到齐再染色（提示符/按键回显几乎无感） */
const TAIL_IDLE_MS = 20

/** 时间戳列：[HH:MM:SS.mmm] */
const STAMP_CHARS = 14
const STAMP_GAP = 10
const STAMP_COLOR_DARK = '#8b9db4'
const STAMP_COLOR_LIGHT = '#6b7280'

/** 自绘滚动条：thumb 最小高度，否则几十万行回滚区里会缩成一条线 */
const SCROLLBAR_MIN_THUMB = 28

/** 深色终端：One Half Dark */
const DARK_TERMINAL_THEME = {
  background: '#282c34',
  foreground: '#dcdfe4',
  cursor: '#61afef',
  cursorAccent: '#282c34',
  selectionBackground: 'rgba(97, 175, 239, 0.3)',
  black: '#282c34',
  red: '#e06c75',
  green: '#98c379',
  yellow: '#e5c07b',
  blue: '#61afef',
  magenta: '#c678dd',
  cyan: '#56b6c2',
  white: '#dcdfe4',
  brightBlack: '#5c6370',
  brightRed: '#e06c75',
  brightGreen: '#98c379',
  brightYellow: '#e5c07b',
  brightBlue: '#61afef',
  brightMagenta: '#c678dd',
  brightCyan: '#56b6c2',
  brightWhite: '#ffffff',
}

/** 浅色终端：One Half Light；ANSI 白色映射成深灰，避免浅底上不可见 */
const LIGHT_TERMINAL_THEME = {
  background: '#fafafa',
  foreground: '#383a42',
  cursor: '#0184bc',
  cursorAccent: '#fafafa',
  selectionBackground: 'rgba(1, 132, 188, 0.22)',
  black: '#1f2328',
  red: '#c23b3f',
  green: '#3f8f4f',
  yellow: '#8a6400',
  blue: '#0b6e99',
  magenta: '#8a3d99',
  cyan: '#0b7d8f',
  white: '#5f6672',
  brightBlack: '#5f6672',
  brightRed: '#e45649',
  brightGreen: '#50a14f',
  brightYellow: '#c18401',
  brightBlue: '#0184bc',
  brightMagenta: '#a626a4',
  brightCyan: '#0997b3',
  brightWhite: '#24272e',
}

const SEARCH_DECORATIONS_DARK = {
  matchBackground: 'rgb(48, 111, 188)',
  matchBorder: 'rgba(160, 196, 236, 0.55)',
  matchOverviewRuler: 'rgb(48, 111, 188)',
  activeMatchBackground: 'rgb(48, 111, 188)',
  activeMatchBorder: '#fde047',
  activeMatchColorOverviewRuler: '#fde047',
}

const SEARCH_DECORATIONS_LIGHT = {
  matchBackground: '#ffe9a8',
  matchBorder: '#d9a300',
  matchOverviewRuler: '#c18401',
  activeMatchBackground: '#f6c945',
  activeMatchBorder: '#a16207',
  activeMatchColorOverviewRuler: '#b7791f',
}

interface RowStamp {
  marker: IMarker
  epoch: number
}

/**
 * 老行压缩后的时间戳块：只有一个锚点 marker 跟着回滚移动，
 * 块内每行只占 8 字节（0 表示该行没有内容、不打时间戳）。
 * 锚点放在块尾：回滚裁剪从前往后丢行，只要块尾还在，块里剩下的行都还有时间戳。
 */
interface StampBlock {
  marker: IMarker
  stamps: Float64Array
}

/** 可见屏幕附近保留逐行 marker，屏幕程序插入/删除行时行号由 xterm 精确维护 */
const RECENT_STAMP_ROWS = 256
/** 老行每块行数：块内时间戳按连续行下标存，锚点数量是行数的 1/256 */
const STAMP_BLOCK_ROWS = 256

function stampText(date = new Date()): string {
  const pad = (value: number, width = 2) => String(value).padStart(width, '0')
  return `[${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(
    date.getSeconds(),
  )}.${pad(date.getMilliseconds(), 3)}]`
}

/** 同一批数据行共享同一毫秒时间戳，缓存一次格式化结果 */
let stampCacheMs = -1
let stampCacheText = ''

function stampTextAt(epoch: number): string {
  if (epoch === stampCacheMs) return stampCacheText
  stampCacheMs = epoch
  stampCacheText = stampText(new Date(epoch))
  return stampCacheText
}

function countNewlines(text: string): number {
  let count = 0
  let index = text.indexOf('\n')
  while (index >= 0) {
    count += 1
    index = text.indexOf('\n', index + 1)
  }
  return count
}

export const TerminalView = forwardRef<TerminalHandle, TerminalViewProps>(
  function TerminalView(props, ref) {
    const hostRef = useRef<HTMLDivElement>(null)
    const gutterRef = useRef<HTMLDivElement>(null)
    const gutterBodyRef = useRef<HTMLDivElement>(null)
    const gutterCellsRef = useRef<HTMLDivElement[]>([])
    const termRef = useRef<Terminal | null>(null)
    const fitRef = useRef<FitAddon | null>(null)
    const searchRef = useRef<SearchAddon | null>(null)
    /** 搜索插件的"当前匹配"锚点；不落到终端选区上，避免残留方块和误触发复制 */
    const searchAnchorRef = useRef<{
      column: number
      row: number
      length: number
    } | null>(null)
    /**
     * 上一次搜索是否区分大小写。addon 的 shouldUpdateHighlighting 先记录
     * lastSearchOptions 再和它比较，选项变化永远判定为「没变」，所以必须
     * 自己发现变化后清掉装饰缓存，强制按新选项重新搜索。
     */
    const searchCaseRef = useRef<boolean | null>(null)
    const tailTimerRef = useRef<ReturnType<typeof setTimeout> | undefined>(
      undefined,
    )
    const enhancerRef = useRef<LogEnhancer>(new LogEnhancer())
    const altRef = useRef(false)
    const screenRef = useRef(false)
    const lastScreenAtRef = useRef(0)
    const suppressCopyRef = useRef(0)

    /** 每行接收时间：近期行用 marker 精确定位，老行滚出可见区后压成块 */
    const stampsRef = useRef<RowStamp[]>([])
    const blocksRef = useRef<StampBlock[]>([])
    /** stampsRef 里已经失效（滚出缓冲区）的前缀长度 */
    const stampHeadRef = useRef(0)
    const lastStampLineRef = useRef(-1)
    /** alt screen 没有回滚，按屏幕行号直接存时间戳 */
    const altStampsRef = useRef<string[]>([])
    const altActiveRef = useRef(false)
    const timestampsRef = useRef(props.timestamps)
    const lightTerm = props.theme === 'light'
    const stampColorRef = useRef(
      lightTerm ? STAMP_COLOR_LIGHT : STAMP_COLOR_DARK,
    )
    const searchDecorationsRef = useRef(
      lightTerm ? SEARCH_DECORATIONS_LIGHT : SEARCH_DECORATIONS_DARK,
    )
    const measureRef = useRef<() => void>(() => {})
    const paintRef = useRef<() => void>(() => {})
    const syncRef = useRef<() => void>(() => {})

    /** 自绘滚动条：原生 thumb 在超大回滚区里只剩几个像素 */
    const scrollTrackRef = useRef<HTMLDivElement>(null)
    const scrollThumbRef = useRef<HTMLDivElement>(null)
    const scrollTrackHRef = useRef(0)

    const enhanceRef = useRef(props.enhance)
    const fontFamilyRef = useRef(
      props.fontFamily.trim() || DEFAULT_FONT_FAMILY,
    )
    const rulesRef = useRef<CompiledRule[]>([])
    const autoCopyRef = useRef(props.autoCopy)
    const localEchoRef = useRef(props.localEcho)
    const onInputRef = useRef(props.onInput)
    const onResultsRef = useRef(props.onSearchResults)
    const onLinesRef = useRef(props.onLines)
    const lastLinesRef = useRef(-1)
    const lastRolledRef = useRef(false)
    /** 本次连接（或清空后）已接收的行数；只统计设备下行数据 */
    const receivedLinesRef = useRef(0)
    /** 回滚一旦发生就保持标记：增大回滚上限不会找回已丢弃的行 */
    const rolledRef = useRef(false)

    useEffect(() => {
      onInputRef.current = props.onInput
    }, [props.onInput])
    useEffect(() => {
      onResultsRef.current = props.onSearchResults
    }, [props.onSearchResults])
    useEffect(() => {
      onLinesRef.current = props.onLines
    }, [props.onLines])
    useEffect(() => {
      autoCopyRef.current = props.autoCopy
    }, [props.autoCopy])
    useEffect(() => {
      localEchoRef.current = props.localEcho
    }, [props.localEcho])
    useEffect(() => {
      rulesRef.current = compileRules(props.rules, !lightTerm)
    }, [props.rules, lightTerm])
    useEffect(() => {
      const light = props.theme === 'light'
      stampColorRef.current = light ? STAMP_COLOR_LIGHT : STAMP_COLOR_DARK
      searchDecorationsRef.current = light
        ? SEARCH_DECORATIONS_LIGHT
        : SEARCH_DECORATIONS_DARK
      gutterCellsRef.current.forEach((cell) => {
        cell.style.color = stampColorRef.current
      })
      const term = termRef.current
      if (term) {
        term.options.theme = light
          ? LIGHT_TERMINAL_THEME
          : DARK_TERMINAL_THEME
        term.refresh(0, term.rows - 1)
      }
    }, [props.theme])
    useEffect(() => {
      // 关闭增强前把暂存的行尾先吐出去，避免丢字
      const pending = enhancerRef.current.takeTail([])
      if (pending) termRef.current?.write(pending)
      enhanceRef.current = props.enhance
      enhancerRef.current.reset()
      screenRef.current = false
      lastScreenAtRef.current = Date.now()
    }, [props.enhance])
    useEffect(() => {
      timestampsRef.current = props.timestamps
      const raf = requestAnimationFrame(() => {
        measureRef.current()
        try {
          fitRef.current?.fit()
        } catch {
          /* noop */
        }
        paintRef.current()
      })
      return () => cancelAnimationFrame(raf)
    }, [props.timestamps])
    useEffect(() => {
      const term = termRef.current
      if (!term) return
      term.options.disableStdin = props.readOnly
    }, [props.readOnly])
    useEffect(() => {
      const term = termRef.current
      if (!term) return
      const family = props.fontFamily.trim() || DEFAULT_FONT_FAMILY
      fontFamilyRef.current = family
      term.options.fontFamily = family
      const raf = requestAnimationFrame(() => {
        measureRef.current()
        try {
          fitRef.current?.fit()
        } catch {
          /* noop */
        }
        paintRef.current()
      })
      return () => cancelAnimationFrame(raf)
    }, [props.fontFamily])
    useEffect(() => {
      const term = termRef.current
      if (!term) return
      term.options.fontSize = props.fontSize
      const raf = requestAnimationFrame(() => {
        measureRef.current()
        try {
          fitRef.current?.fit()
        } catch {
          /* noop */
        }
        paintRef.current()
      })
      return () => cancelAnimationFrame(raf)
    }, [props.fontSize])
    useEffect(() => {
      const term = termRef.current
      if (term) term.options.scrollback = clampScrollback(props.scrollback)
    }, [props.scrollback])

    useEffect(() => {
      const host = hostRef.current
      if (!host) return
      const term = new Terminal({
        fontFamily: fontFamilyRef.current,
        fontSize: props.fontSize,
        lineHeight: 1.25,
        cursorBlink: true,
        scrollback: clampScrollback(props.scrollback),
        convertEol: false,
        disableStdin: props.readOnly,
        allowProposedApi: true,
        theme: lightTerm ? LIGHT_TERMINAL_THEME : DARK_TERMINAL_THEME,
      })
      const fit = new FitAddon()
      term.loadAddon(fit)
      const search = new SearchAddon()
      term.loadAddon(search)
      term.open(host)
      // 搜索插件用「终端选区」表示当前匹配：输出滚动时选区块会残留在屏幕上，
      // 还会触发选中自动复制。这里拦下程序化选中，只记录锚点供增量导航，
      // 当前匹配的高亮完全交给 decoration。
      searchAnchorRef.current = null
      term.select = (column: number, row: number, length: number) => {
        searchAnchorRef.current =
          length > 0 ? { column, row, length } : null
      }
      term.getSelectionPosition = () => {
        const anchor = searchAnchorRef.current
        if (!anchor) return undefined
        const total = anchor.column + anchor.length
        return {
          start: { x: anchor.column, y: anchor.row },
          // 多行匹配时按列宽折行折算
          end: {
            x: total % term.cols,
            y: anchor.row + Math.floor(total / term.cols),
          },
        }
      }
      termRef.current = term
      if (import.meta.env.DEV) {
        // 开发期调试钩子：可在控制台查看 buffer / 时间戳映射
        ;(window as unknown as Record<string, unknown>).__serialTerm = term
      }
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

      /* ---------------- 时间戳列 ---------------- */

      /** 按行号二分：返回第一个 line >= abs 的下标（stamps 始终按行有序） */
      const findStamp = (abs: number): number => {
        const stamps = stampsRef.current
        let lo = stampHeadRef.current
        let hi = stamps.length
        while (lo < hi) {
          const mid = (lo + hi) >> 1
          if (stamps[mid].marker.line < abs) lo = mid + 1
          else hi = mid
        }
        return lo
      }

      /** 已滚出缓冲区（marker 被 xterm 释放）的块直接丢掉 */
      const pruneBlocks = () => {
        const blocks = blocksRef.current
        if (blocks.length === 0) return
        let write = 0
        for (let read = 0; read < blocks.length; read += 1) {
          const block = blocks[read]
          if (block.marker.isDisposed) continue
          blocks[write] = block
          write += 1
        }
        blocks.length = write
      }

      /** 块首行 = 锚点行号 - (块长度 - 1) */
      const blockStart = (block: StampBlock): number =>
        block.marker.line - (block.stamps.length - 1)

      /** 返回最后一个首行 <= abs 的块 */
      const findBlockIndex = (abs: number): number => {
        const blocks = blocksRef.current
        let lo = 0
        let hi = blocks.length - 1
        let found = -1
        while (lo <= hi) {
          const mid = (lo + hi) >> 1
          if (blockStart(blocks[mid]) <= abs) {
            found = mid
            lo = mid + 1
          } else {
            hi = mid - 1
          }
        }
        return found
      }

      const blockStampAt = (abs: number): number => {
        const index = findBlockIndex(abs)
        if (index < 0) return 0
        const block = blocksRef.current[index]
        if (block.marker.isDisposed) return 0
        const offset = abs - blockStart(block)
        if (offset < 0 || offset >= block.stamps.length) return 0
        return block.stamps[offset]
      }

      const hasStamp = (abs: number): boolean => {
        const stamps = stampsRef.current
        const index = findStamp(abs)
        if (index < stamps.length && stamps[index].marker.line === abs) return true
        return blockStampAt(abs) !== 0
      }

      /** 屏幕程序会重绘上面的行，必须按行号插入，保持 stamps 有序 */
      const insertStamp = (stamp: RowStamp) => {
        const stamps = stampsRef.current
        const line = stamp.marker.line
        if (stamps.length === 0 || stamps[stamps.length - 1].marker.line < line) {
          stamps.push(stamp)
          return
        }
        stamps.splice(findStamp(line), 0, stamp)
      }

      /**
       * 滚出可见区、已经不会再被屏幕程序改写的行，压成「一个锚点 + 数值数组」。
       * 保留最近 RECENT_STAMP_ROWS 行的逐行 marker，屏幕上方的重绘 / 插删行
       * 仍然按 xterm 的实时行号走。
       */
      const compactStamps = (current: number) => {
        const stamps = stampsRef.current
        let head = stampHeadRef.current
        while (head < stamps.length && stamps[head].marker.isDisposed) head += 1
        if (head > 0) {
          stamps.splice(0, head)
          stampHeadRef.current = 0
        }
        const cut = current - RECENT_STAMP_ROWS
        if (cut <= 0) return
        let count = 0
        while (count < stamps.length && stamps[count].marker.line < cut) count += 1
        if (count === 0) return

        const old = stamps.splice(0, count)
        let index = 0
        while (index < old.length) {
          const start = old[index].marker.line
          const entries: [number, number][] = []
          let end = index
          while (
            end < old.length &&
            old[end].marker.line - start < STAMP_BLOCK_ROWS
          ) {
            entries.push([old[end].marker.line - start, old[end].epoch])
            end += 1
          }
          const length = old[end - 1].marker.line - start + 1
          // 锚点落在块尾：块开头被裁掉时，剩下的行仍然能查到时间戳
          const marker = term.registerMarker(start + length - 1 - current)
          if (marker) {
            const table = new Float64Array(length)
            for (const [offset, epoch] of entries) table[offset] = epoch
            blocksRef.current.push({ marker, stamps: table })
          }
          for (let i = index; i < end; i += 1) old[i].marker.dispose()
          index = end
        }
      }

      /** 取某一行的时间戳文本；空行返回空串 */
      const stampAt = (abs: number): string => {
        const stamps = stampsRef.current
        const index = findStamp(abs)
        if (index < stamps.length && stamps[index].marker.line === abs) {
          return stampTextAt(stamps[index].epoch)
        }
        const epoch = blockStampAt(abs)
        return epoch === 0 ? '' : stampTextAt(epoch)
      }

      const measure = () => {
        scrollTrackHRef.current = scrollTrackRef.current?.clientHeight ?? 0
        const gutter = gutterRef.current
        const body = gutterBodyRef.current
        if (!gutter || !body) return
        if (!timestampsRef.current) {
          gutter.style.display = 'none'
          body.replaceChildren()
          gutterCellsRef.current = []
          return
        }
        gutter.style.display = 'block'
        const rowsEl = host.querySelector<HTMLElement>('.xterm-rows')
        const screenEl = host.querySelector<HTMLElement>('.xterm-screen')
        if (!rowsEl) return
        const rowsRect = rowsEl.getBoundingClientRect()
        const cellW = rowsRect.width / Math.max(1, term.cols)
        const rowH = rowsRect.height / Math.max(1, term.rows)
        const screenTop =
          (screenEl ?? rowsEl).getBoundingClientRect().top -
          gutter.getBoundingClientRect().top
        const fontSize = Math.max(
          9,
          (term.options.fontSize ?? props.fontSize) - 2,
        )

        gutter.style.width = `${Math.ceil(cellW * STAMP_CHARS) + STAMP_GAP}px`
        body.style.top = `${Math.max(0, screenTop)}px`
        body.style.fontFamily = fontFamilyRef.current

        const cells = gutterCellsRef.current
        if (cells.length !== term.rows) {
          const fragment = document.createDocumentFragment()
          const next: HTMLDivElement[] = []
          for (let index = 0; index < term.rows; index += 1) {
            const cell = document.createElement('div')
            cell.style.position = 'absolute'
            cell.style.left = '0'
            cell.style.right = '0'
            cell.style.overflow = 'hidden'
            cell.style.whiteSpace = 'nowrap'
            cell.style.textAlign = 'right'
            cell.style.paddingRight = '6px'
            cell.style.color = stampColorRef.current
            cell.style.userSelect = 'none'
            fragment.appendChild(cell)
            next.push(cell)
          }
          body.replaceChildren(fragment)
          gutterCellsRef.current = next
        }
        gutterCellsRef.current.forEach((cell, index) => {
          cell.style.top = `${index * rowH}px`
          cell.style.height = `${rowH}px`
          cell.style.lineHeight = `${rowH}px`
          cell.style.fontSize = `${fontSize}px`
        })
      }

      const setCell = (cell: HTMLDivElement | undefined, text: string) => {
        if (cell && cell.textContent !== text) cell.textContent = text
      }

      /* ---------------- 自绘滚动条 ---------------- */

      let scrollbarVisible = false
      let thumbHeight = -1
      let thumbTop = -1

      const updateScrollbar = () => {
        const track = scrollTrackRef.current
        const thumb = scrollThumbRef.current
        if (!track || !thumb) return
        const buffer = term.buffer.active
        const rows = term.rows
        const trackH = scrollTrackHRef.current
        const visible =
          buffer.type !== 'alternate' && buffer.baseY > 0 && trackH > 0
        if (visible !== scrollbarVisible) {
          track.style.visibility = visible ? 'visible' : 'hidden'
          scrollbarVisible = visible
        }
        if (!visible) return
        const height = Math.max(
          SCROLLBAR_MIN_THUMB,
          Math.round((trackH * rows) / (buffer.baseY + rows)),
        )
        const maxTop = trackH - height
        const top = Math.round(
          (maxTop * buffer.viewportY) / Math.max(1, buffer.baseY),
        )
        if (height !== thumbHeight) {
          thumb.style.height = `${height}px`
          thumbHeight = height
        }
        if (top !== thumbTop) {
          thumb.style.top = `${top}px`
          thumbTop = top
        }
      }

      let scrollDrag: {
        pointerId: number
        startY: number
        startLine: number
        baseY: number
        maxTop: number
      } | null = null

      const onScrollbarDown = (event: PointerEvent) => {
        const track = scrollTrackRef.current
        const thumb = scrollThumbRef.current
        if (!track || !thumb || event.button !== 0) return
        const buffer = term.buffer.active
        if (buffer.type === 'alternate' || buffer.baseY <= 0) return
        const maxTop = Math.max(
          0,
          scrollTrackHRef.current - thumb.offsetHeight,
        )
        if (maxTop <= 0) return
        event.preventDefault()
        // 点轨道空白处直接跳到对应位置（按 thumb 中心对齐）
        if (!thumb.contains(event.target as Node)) {
          const rect = track.getBoundingClientRect()
          const center = event.clientY - rect.top - thumb.offsetHeight / 2
          const ratio = Math.min(1, Math.max(0, center / maxTop))
          term.scrollToLine(Math.round(ratio * buffer.baseY))
          updateScrollbar()
        }
        track.setPointerCapture(event.pointerId)
        scrollDrag = {
          pointerId: event.pointerId,
          startY: event.clientY,
          startLine: term.buffer.active.viewportY,
          baseY: buffer.baseY,
          maxTop,
        }
      }

      const onScrollbarMove = (event: PointerEvent) => {
        if (!scrollDrag || event.pointerId !== scrollDrag.pointerId) return
        const drag = scrollDrag
        const delta = event.clientY - drag.startY
        const line =
          drag.startLine + Math.round((delta / drag.maxTop) * drag.baseY)
        term.scrollToLine(Math.max(0, Math.min(drag.baseY, line)))
        updateScrollbar()
      }

      const onScrollbarUp = (event: PointerEvent) => {
        if (!scrollDrag || event.pointerId !== scrollDrag.pointerId) return
        scrollDrag = null
        const track = scrollTrackRef.current
        if (track?.hasPointerCapture(event.pointerId)) {
          track.releasePointerCapture(event.pointerId)
        }
      }

      const onScrollbarWheel = (event: WheelEvent) => {
        event.preventDefault()
        term.scrollLines(event.deltaY > 0 ? 3 : -3)
        updateScrollbar()
      }

      const scrollTrack = scrollTrackRef.current
      scrollTrack?.addEventListener('pointerdown', onScrollbarDown)
      scrollTrack?.addEventListener('pointermove', onScrollbarMove)
      scrollTrack?.addEventListener('pointerup', onScrollbarUp)
      scrollTrack?.addEventListener('pointercancel', onScrollbarUp)
      scrollTrack?.addEventListener('wheel', onScrollbarWheel, {
        passive: false,
      })

      const paint = () => {
        // 已接收行数只增不减；回滚标志看正常缓冲区的顶部是否已顶到底
        const normal = term.buffer.normal
        if (normal.baseY >= (term.options.scrollback ?? 0)) {
          rolledRef.current = true
        }
        const rolled = rolledRef.current
        const lines = receivedLinesRef.current
        if (
          lines !== lastLinesRef.current ||
          rolled !== lastRolledRef.current
        ) {
          lastLinesRef.current = lines
          lastRolledRef.current = rolled
          onLinesRef.current?.(lines, rolled)
        }

        updateScrollbar()

        const body = gutterBodyRef.current
        const cells = gutterCellsRef.current
        if (!body) return
        if (!timestampsRef.current) {
          body.style.visibility = 'hidden'
          return
        }
        body.style.visibility = 'visible'
        const buffer = term.buffer.active
        const rows = Math.min(cells.length, term.rows)

        // alt screen 没有回滚，行号就是屏幕行号
        if (buffer.type === 'alternate') {
          const texts = altStampsRef.current
          for (let y = 0; y < rows; y += 1) setCell(cells[y], texts[y] ?? '')
          return
        }

        pruneBlocks()
        const stamps = stampsRef.current
        let head = stampHeadRef.current
        while (head < stamps.length && stamps[head].marker.isDisposed) head += 1
        if (head > 512) {
          stamps.splice(0, head)
          head = 0
        }
        stampHeadRef.current = head

        const viewportY = buffer.viewportY
        for (let y = 0; y < rows; y += 1) {
          setCell(cells[y], stampAt(viewportY + y))
        }
      }

      const syncStamps = () => {
        const buffer = term.buffer.active
        const rows = term.rows
        const now = Date.now()
        const nowText = stampTextAt(now)

        // 全屏程序（top / vi）用 alt screen，同样要显示时间戳
        if (buffer.type === 'alternate') {
          if (!altActiveRef.current) {
            altActiveRef.current = true
            altStampsRef.current = []
          }
          const texts = altStampsRef.current
          while (texts.length < rows) texts.push('')
          if (texts.length > rows) texts.length = rows
          const base = buffer.baseY
          for (let y = 0; y < rows; y += 1) {
            if (texts[y]) continue
            const line = buffer.getLine(base + y)
            if (!line) continue
            if (!line.translateToString(true).trim()) continue
            texts[y] = nowText
          }
          paint()
          return
        }

        if (altActiveRef.current) {
          altActiveRef.current = false
          altStampsRef.current = []
        }

        pruneBlocks()
        const current = buffer.baseY + buffer.cursorY
        // 返回 true 表示这一行确实有内容（用于推进 last）
        const ensure = (abs: number): boolean => {
          const line = buffer.getLine(abs)
          if (!line) return false
          if (!line.translateToString(true).trim()) return false
          if (hasStamp(abs)) return true
          const marker = term.registerMarker(abs - current)
          if (marker) insertStamp({ marker, epoch: now })
          return true
        }

        // 1) 上次之后的新行：一次吐出很多行时，前面的可能已经滚出屏幕
        let last = lastStampLineRef.current
        let from = Math.max(last + 1, 0)
        if (from > current) from = current
        for (let abs = from; abs <= current; abs += 1) {
          if (ensure(abs) && abs > last) last = abs
        }
        // 只有真正落过内容的行才推进游标：以 \r\n 结尾的块会把光标停在一个
        // 空行上，下一块的内容可能就写在这行，不能被跳过
        lastStampLineRef.current = last

        // 2) 可见屏幕兜底：分块边界、光标跳转、屏幕程序重绘都不会漏戳
        const viewTop = buffer.viewportY
        const viewBottom = viewTop + rows - 1
        for (let abs = viewTop; abs <= viewBottom; abs += 1) ensure(abs)

        // 3) 光标所在行（最新行）即使还没有内容也显示时间戳
        if (!hasStamp(current)) {
          const marker = term.registerMarker(0)
          if (marker) insertStamp({ marker, epoch: now })
        }

        // 4) 离屏幕足够远的行压成块，marker 数量不再随日志行数增长
        compactStamps(current)

        paint()
      }

      measureRef.current = measure
      paintRef.current = paint
      syncRef.current = syncStamps

      const renderSub = term.onRender(() => paint())
      const scrollSub = term.onScroll(() => paint())
      const resizeSub = term.onResize(() => {
        requestAnimationFrame(() => {
          measure()
          paint()
        })
      })

      const safeFitWithMeasure = () => {
        measure()
        safeFit()
      }
      const raf = requestAnimationFrame(() => {
        measure()
        safeFit()
        paint()
      })
      const observer = new ResizeObserver(safeFitWithMeasure)
      observer.observe(host)

      const dataSub = term.onData((data) => {
        if (localEchoRef.current) {
          // 先把增强层暂存的行尾吐出来，保证回显顺序
          const tail = enhancerRef.current.takeTail(rulesRef.current)
          if (tail) term.write(tail)
          term.write(data)
        }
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
        if (tailTimerRef.current !== undefined) {
          clearTimeout(tailTimerRef.current)
          tailTimerRef.current = undefined
        }
        dataSub.dispose()
        resultsSub.dispose()
        selectionSub.dispose()
        renderSub.dispose()
        scrollSub.dispose()
        resizeSub.dispose()
        observer.disconnect()
        scrollTrack?.removeEventListener('pointerdown', onScrollbarDown)
        scrollTrack?.removeEventListener('pointermove', onScrollbarMove)
        scrollTrack?.removeEventListener('pointerup', onScrollbarUp)
        scrollTrack?.removeEventListener('pointercancel', onScrollbarUp)
        scrollTrack?.removeEventListener('wheel', onScrollbarWheel)
        scrollTrackHRef.current = 0
        scrollDrag = null
        stampsRef.current = []
        blocksRef.current = []
        stampHeadRef.current = 0
        gutterCellsRef.current = []
        term.dispose()
        termRef.current = null
        fitRef.current = null
        searchRef.current = null
        measureRef.current = () => {}
        paintRef.current = () => {}
        syncRef.current = () => {}
      }
    }, [])

    useImperativeHandle(
      ref,
      () => {
        const renderText = (text: string) => {
          if (!text) return ''
          if (enhanceRef.current && !altRef.current && !screenRef.current) {
            return enhancerRef.current.push(text, rulesRef.current)
          }
          return text
        }

        /** 去掉增强层暂存的行尾（切换模式/写本地行/空闲时先放出来） */
        const takeTail = () => {
          if (altRef.current || screenRef.current) return ''
          return enhancerRef.current.takeTail(rulesRef.current)
        }

        const flushTail = (onDone?: () => void) => {
          const term = termRef.current
          if (!term) return
          // 只挂着换行时先别写：等下一批内容一起输出，否则光标会先闪到下一行行首
          if (
            !altRef.current &&
            !screenRef.current &&
            !enhancerRef.current.hasText()
          ) {
            onDone?.()
            return
          }
          const tail = takeTail()
          if (tail) term.write(tail, onDone)
          else onDone?.()
        }

        /** 行尾最多压 TAIL_IDLE_MS，之后带着高亮吐出去 */
        const scheduleTail = () => {
          if (tailTimerRef.current !== undefined) {
            clearTimeout(tailTimerRef.current)
          }
          tailTimerRef.current = setTimeout(() => {
            tailTimerRef.current = undefined
            flushTail(() => syncRef.current())
          }, TAIL_IDLE_MS)
        }

        const cancelTail = () => {
          if (tailTimerRef.current !== undefined) {
            clearTimeout(tailTimerRef.current)
            tailTimerRef.current = undefined
          }
        }

        const writeStream = (text: string, onDone?: () => void) => {
          const term = termRef.current
          if (!term || !text) {
            onDone?.()
            return
          }
          let rest = text
          let out = ''
          let guard = 0
          while (rest && guard++ < 200) {
            // 已在 alt screen：原样透传，直到看到退出序列
            if (altRef.current) {
              const off = ALT_OFF.exec(rest)
              if (!off) {
                out += rest
                break
              }
              out += rest.slice(0, off.index + off[0].length)
              altRef.current = false
              enhancerRef.current.reset()
              rest = rest.slice(off.index + off[0].length)
              continue
            }
            // 屏幕程序（如 top）模式：原样透传
            if (screenRef.current) {
              out += rest
              break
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
              out += renderText(rest)
              break
            }
            // 切换全屏模式前，先把握着的行尾按原顺序吐出去
            out += renderText(rest.slice(0, index)) + takeTail() + sequence
            enhancerRef.current.reset()
            if (kind === 'alt') {
              altRef.current = true
            } else {
              screenRef.current = true
              lastScreenAtRef.current = Date.now()
            }
            rest = rest.slice(index + sequence.length)
          }
          if (out) term.write(out, onDone)
          else onDone?.()
        }

        const handle: TerminalHandle = {
          write(text: string) {
            const term = termRef.current
            if (!term || !text) return
            receivedLinesRef.current += countNewlines(text)
            // xterm 自己解析 alt screen，这里以它的缓冲区状态为准做校正，
            // 防止切换序列被拆包时误判
            altRef.current = term.buffer.active.type === 'alternate'

            if (screenRef.current) {
              if (SCREEN_SEQ.test(text)) lastScreenAtRef.current = Date.now()
              const plain = stripAnsi(text)
              const backToPrompt = plain ? PROMPT_TAIL.test(plain) : false
              const idle =
                Date.now() - lastScreenAtRef.current > SCREEN_IDLE_MS
              if (backToPrompt || idle) {
                screenRef.current = false
                enhancerRef.current.reset()
              }
              // 退出屏幕程序后当前行要补时间戳
              term.write(text, () => syncRef.current())
              return
            }

            writeStream(text, () => syncRef.current())
            scheduleTail()
          },
          writeLocal(text: string) {
            const term = termRef.current
            if (!term) return
            cancelTail()
            // 先放出暂存的换行/行尾，光标位置才准；写完再按实际列号决定要不要换行
            const tail = takeTail()
            const rest = () => {
              const prefix = term.buffer.active.cursorX > 0 ? '\r\n' : ''
              writeStream(prefix + text + '\r\n', () => syncRef.current())
            }
            if (tail) term.write(tail, rest)
            else rest()
          },
          clear() {
            cancelTail()
            receivedLinesRef.current = 0
            rolledRef.current = false
            for (const stamp of stampsRef.current) stamp.marker.dispose()
            for (const block of blocksRef.current) block.marker.dispose()
            stampsRef.current = []
            blocksRef.current = []
            stampHeadRef.current = 0
            lastStampLineRef.current = -1
            altStampsRef.current = []
            altActiveRef.current = false
            searchAnchorRef.current = null
            enhancerRef.current.reset()
            altRef.current = false
            screenRef.current = false
            termRef.current?.reset()
            paintRef.current()
          },
          resetStream() {
            cancelTail()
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
            // 大小写选项变化：清掉旧高亮和缓存，让 addon 重新匹配全部结果
            if (
              searchCaseRef.current !== null &&
              searchCaseRef.current !== caseSensitive
            ) {
              search.clearDecorations()
            }
            searchCaseRef.current = caseSensitive
            suppressCopyRef.current = Date.now() + 400
            const options = {
              caseSensitive,
              incremental,
              decorations: searchDecorationsRef.current,
            }
            return backwards
              ? search.findPrevious(query, options)
              : search.findNext(query, options)
          },
          clearSearch() {
            suppressCopyRef.current = Date.now() + 200
            searchAnchorRef.current = null
            searchRef.current?.clearDecorations()
          },
          getSelection() {
            return termRef.current?.getSelection() ?? ''
          },
          selectAll() {
            // 全选会圈住整段回滚区：不触发「选中自动复制」，
            // 需要写剪贴板时走菜单里的复制
            suppressCopyRef.current = Date.now() + 600
            termRef.current?.selectAll()
          },
          paste(text: string) {
            const term = termRef.current
            if (!term || !text) return
            term.paste(text)
            term.focus()
          },
        }
        if (import.meta.env.DEV) {
          // 开发期调试钩子：往会话里注入原始输出，验证 alt screen / 时间戳
          ;(window as unknown as Record<string, unknown>).__serialInject = (
            text: string,
          ) => handle.write(text)
        }
        return handle
      },
      [],
    )

    return (
      <div className="relative flex h-full w-full overflow-hidden bg-term pl-1 pr-2 pt-1">
        <div
          ref={gutterRef}
          aria-hidden
          className="relative h-full shrink-0 select-none overflow-hidden"
        >
          <div ref={gutterBodyRef} className="absolute left-0 right-0 top-0" />
        </div>
        <div ref={hostRef} className="h-full min-w-0 flex-1" />
        <div
          ref={scrollTrackRef}
          title="拖动查看历史日志"
          className="absolute bottom-1 right-[2px] top-1 w-[6px] cursor-pointer select-none rounded-full hover:bg-hover-soft"
          style={{ visibility: 'hidden' }}
        >
          <div
            ref={scrollThumbRef}
            className="absolute left-0 right-0 rounded-full bg-[var(--s-term-scrollbar)] hover:bg-[var(--s-term-scrollbar-hover)]"
          />
        </div>
      </div>
    )
  },
)

