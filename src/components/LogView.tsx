import { forwardRef, useEffect, useImperativeHandle, useRef } from 'react'
import {
  Compartment,
  EditorState,
  Facet,
  StateEffect,
  StateField,
  type Range,
} from '@codemirror/state'
import {
  Decoration,
  EditorView,
  ViewPlugin,
  drawSelection,
  keymap,
  type DecorationSet,
  type ViewUpdate,
} from '@codemirror/view'
import { defaultKeymap } from '@codemirror/commands'

import { copyText } from '../lib/clipboard'
import { localTimeStamp } from '../lib/format'
import type { HighlightRule, LogLine } from '../lib/types'

export interface LogViewHandle {
  append: (lines: LogLine[]) => void
  appendSystem: (text: string) => void
  clear: () => void
  scrollToBottom: () => void
  recount: (query: string, caseSensitive: boolean) => number
  findNext: (dir: 1 | -1) => number
}

interface LogViewProps {
  rules: HighlightRule[]
  query: string
  caseSensitive: boolean
  follow: boolean
  onFollowChange: (value: boolean) => void
  autoCopy: boolean
  showTimestamps: boolean
  maxLines: number
  fontSize: number
}

const rulesFacet = Facet.define<HighlightRule[], HighlightRule[]>({
  combine: (values) => (values.length ? values[values.length - 1] : []),
})

interface SearchSpec {
  query: string
  caseSensitive: boolean
}

const setSearchEffect = StateEffect.define<SearchSpec>()

const searchField = StateField.define<SearchSpec>({
  create: () => ({ query: '', caseSensitive: false }),
  update(value, tr) {
    for (const effect of tr.effects) {
      if (effect.is(setSearchEffect)) return effect.value
    }
    return value
  },
})

const txLineDeco = Decoration.line({ attributes: { class: 'cm-log-tx' } })
const sysLineDeco = Decoration.line({ attributes: { class: 'cm-log-sys' } })
const searchMark = Decoration.mark({ class: 'cm-search-hit' })

interface CompiledRule {
  regex: RegExp
  deco: Decoration
}

function buildDecorations(view: EditorView): DecorationSet {
  const doc = view.state.doc
  const spec = view.state.field(searchField)
  const rules = view.state.facet(rulesFacet)

  const compiled: CompiledRule[] = []
  for (const rule of rules) {
    if (!rule.enabled || !rule.pattern) continue
    try {
      compiled.push({
        regex: new RegExp(rule.pattern, 'gi'),
        deco: Decoration.mark({
          attributes: {
            style: `color:${rule.color}${rule.bold ? ';font-weight:600' : ''}`,
          },
        }),
      })
    } catch {
      /* 用户写的正则可能非法，跳过 */
    }
  }

  const needle = spec.query
  const hayNeedle = needle
    ? spec.caseSensitive
      ? needle
      : needle.toLowerCase()
    : ''
  const items: Range<Decoration>[] = []
  let lastLineStart = -1

  for (const range of view.visibleRanges) {
    let pos = range.from
    while (pos <= range.to) {
      const line = doc.lineAt(Math.min(pos, doc.length))
      if (line.from !== lastLineStart) {
        lastLineStart = line.from
        const text = line.text

        if (text.startsWith('→ ')) items.push(txLineDeco.range(line.from))
        else if (text.startsWith('· ')) items.push(sysLineDeco.range(line.from))

        if (compiled.length > 0) {
          const accepted: { from: number; to: number }[] = []
          for (const rule of compiled) {
            rule.regex.lastIndex = 0
            let match: RegExpExecArray | null
            let guard = 0
            while ((match = rule.regex.exec(text)) !== null && guard++ < 400) {
              if (!match[0]) {
                rule.regex.lastIndex += 1
                continue
              }
              const from = line.from + match.index
              const to = from + match[0].length
              if (!accepted.some((a) => from < a.to && to > a.from)) {
                accepted.push({ from, to })
                items.push(rule.deco.range(from, to))
              }
            }
          }
        }

        if (hayNeedle) {
          const hay = spec.caseSensitive ? text : text.toLowerCase()
          let index = hay.indexOf(hayNeedle)
          let guard = 0
          while (index >= 0 && guard++ < 400) {
            items.push(
              searchMark.range(
                line.from + index,
                line.from + index + hayNeedle.length,
              ),
            )
            index = hay.indexOf(hayNeedle, index + Math.max(1, hayNeedle.length))
          }
        }
      }

      if (line.to >= range.to || line.to >= doc.length) break
      pos = line.to + 1
    }
  }

  return Decoration.set(items, true)
}

const highlighter = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet

    constructor(view: EditorView) {
      this.decorations = buildDecorations(view)
    }

    update(update: ViewUpdate) {
      if (
        update.docChanged ||
        update.viewportChanged ||
        update.startState.field(searchField) !== update.state.field(searchField) ||
        update.startState.facet(rulesFacet) !== update.state.facet(rulesFacet)
      ) {
        this.decorations = buildDecorations(update.view)
      }
    }
  },
  { decorations: (plugin) => plugin.decorations },
)

const editorTheme = EditorView.theme(
  {
    '&': {
      height: '100%',
      backgroundColor: 'transparent',
      color: '#d4d4d8',
      fontSize: 'var(--log-font-size, 13px)',
    },
    '&.cm-focused': { outline: 'none' },
    '.cm-scroller': {
      fontFamily: 'var(--font-mono)',
      lineHeight: '1.55',
      overflowY: 'auto',
    },
    '.cm-content': { padding: '6px 0 12px', caretColor: 'transparent' },
    '.cm-line': { padding: '0 14px' },
    '.cm-cursor, .cm-dropCursor': { display: 'none' },
    '&.cm-focused .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection':
      { backgroundColor: 'rgba(56, 189, 248, 0.28) !important' },
    '& .cm-log-tx': { color: '#7dd3fc' },
    '& .cm-log-sys': { color: '#6b7280', fontStyle: 'italic' },
    '& .cm-search-hit': {
      backgroundColor: 'rgba(250, 204, 21, 0.22)',
      boxShadow: 'inset 0 -1px 0 rgba(250, 204, 21, 0.55)',
      borderRadius: '2px',
    },
  },
  { dark: true },
)

export const LogView = forwardRef<LogViewHandle, LogViewProps>(function LogView(
  props,
  ref,
) {
  const hostRef = useRef<HTMLDivElement>(null)
  const viewRef = useRef<EditorView | null>(null)
  const rulesCompartment = useRef(new Compartment()).current

  const followRef = useRef(props.follow)
  const autoCopyRef = useRef(props.autoCopy)
  const showTimestampsRef = useRef(props.showTimestamps)
  const maxLinesRef = useRef(props.maxLines)
  const onFollowChangeRef = useRef(props.onFollowChange)
  const queryRef = useRef(props.query)
  const caseSensitiveRef = useRef(props.caseSensitive)

  useEffect(() => {
    followRef.current = props.follow
  }, [props.follow])
  useEffect(() => {
    autoCopyRef.current = props.autoCopy
  }, [props.autoCopy])
  useEffect(() => {
    showTimestampsRef.current = props.showTimestamps
  }, [props.showTimestamps])
  useEffect(() => {
    maxLinesRef.current = props.maxLines
  }, [props.maxLines])
  useEffect(() => {
    onFollowChangeRef.current = props.onFollowChange
  }, [props.onFollowChange])
  useEffect(() => {
    queryRef.current = props.query
    caseSensitiveRef.current = props.caseSensitive
  }, [props.query, props.caseSensitive])

  useEffect(() => {
    const host = hostRef.current
    if (!host) return
    const view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: `${localTimeStamp()} · SerialTool 就绪，等待连接…\n`,
        extensions: [
          EditorState.readOnly.of(true),
          EditorView.editable.of(false),
          drawSelection(),
          keymap.of(defaultKeymap),
          EditorView.lineWrapping,
          rulesCompartment.of(rulesFacet.of([])),
          searchField,
          highlighter,
          editorTheme,
        ],
      }),
    })
    viewRef.current = view

    const onScroll = () => {
      const el = view.scrollDOM
      // 隐藏（display:none）时的布局变化不算用户滚动
      if (el.clientHeight === 0) return
      const atBottom = el.scrollTop + el.clientHeight >= el.scrollHeight - 8
      if (atBottom !== followRef.current) {
        onFollowChangeRef.current(atBottom)
      }
    }
    const onMouseUp = () => {
      if (!autoCopyRef.current) return
      const selection = view.state.selection.main
      if (selection.empty) return
      const text = view.state.sliceDoc(selection.from, selection.to)
      if (text.trim()) void copyText(text)
    }
    view.scrollDOM.addEventListener('scroll', onScroll, { passive: true })
    view.contentDOM.addEventListener('mouseup', onMouseUp)

    return () => {
      view.scrollDOM.removeEventListener('scroll', onScroll)
      view.contentDOM.removeEventListener('mouseup', onMouseUp)
      view.destroy()
      viewRef.current = null
    }
  }, [rulesCompartment])

  useEffect(() => {
    viewRef.current?.dispatch({
      effects: rulesCompartment.reconfigure(rulesFacet.of(props.rules)),
    })
  }, [props.rules, rulesCompartment])

  useEffect(() => {
    viewRef.current?.dispatch({
      effects: setSearchEffect.of({
        query: props.query,
        caseSensitive: props.caseSensitive,
      }),
    })
  }, [props.query, props.caseSensitive])

  useEffect(() => {
    if (props.follow) {
      const view = viewRef.current
      if (!view) return
      view.dispatch({
        effects: EditorView.scrollIntoView(view.state.doc.length, { y: 'end' }),
      })
    }
  }, [props.follow])

  useImperativeHandle(
    ref,
    () => {
      const append = (lines: LogLine[]) => {
        const view = viewRef.current
        if (!view || lines.length === 0) return
        let insert = ''
        for (const line of lines) {
          const prefix = line.dir === 'tx' ? '→ ' : line.dir === 'sys' ? '· ' : ''
          insert +=
            (showTimestampsRef.current ? `${line.ts} ` : '') + prefix + line.text + '\n'
        }
        const doc = view.state.doc
        const max = Math.max(1000, maxLinesRef.current)
        let cutFrom = 0
        if (doc.lines > max) {
          const keep = Math.max(1000, Math.floor(max * 0.9))
          cutFrom = doc.line(Math.max(1, doc.lines - keep + 1)).from
        }
        const changes =
          cutFrom > 0
            ? [
                { from: 0, to: cutFrom },
                { from: doc.length, insert },
              ]
            : { from: doc.length, insert }
        const effects = followRef.current
          ? [
              EditorView.scrollIntoView(doc.length - cutFrom + insert.length, {
                y: 'end',
              }),
            ]
          : []
        view.dispatch({ changes, effects })
      }

      const scrollToBottom = () => {
        const view = viewRef.current
        if (!view) return
        view.dispatch({
          effects: EditorView.scrollIntoView(view.state.doc.length, { y: 'end' }),
        })
      }

      return {
        append,
        appendSystem(text: string) {
          append([{ ts: localTimeStamp(), dir: 'sys', text }])
        },
        clear() {
          const view = viewRef.current
          if (!view) return
          view.dispatch({
            changes: { from: 0, to: view.state.doc.length, insert: '' },
          })
          append([{ ts: localTimeStamp(), dir: 'sys', text: '视图已清空' }])
        },
        scrollToBottom,
        recount(query: string, caseSensitive: boolean) {
          const view = viewRef.current
          if (!view || !query) return 0
          const text = view.state.doc.toString()
          const hay = caseSensitive ? text : text.toLowerCase()
          const needle = caseSensitive ? query : query.toLowerCase()
          let count = 0
          let index = 0
          while (count < 100_000) {
            const found = hay.indexOf(needle, index)
            if (found < 0) break
            count += 1
            index = found + Math.max(1, needle.length)
          }
          return count
        },
        findNext(dir: 1 | -1) {
          const view = viewRef.current
          const query = queryRef.current
          if (!view || !query) return 0
          const caseSensitive = caseSensitiveRef.current
          const text = view.state.doc.toString()
          const hay = caseSensitive ? text : text.toLowerCase()
          const needle = caseSensitive ? query : query.toLowerCase()
          const selection = view.state.selection.main
          let pos = -1
          if (dir > 0) {
            pos = hay.indexOf(needle, selection.empty ? 0 : selection.from + 1)
            if (pos < 0) pos = hay.indexOf(needle)
          } else {
            pos = hay.lastIndexOf(
              needle,
              selection.empty ? hay.length : Math.max(0, selection.from - 1),
            )
            if (pos < 0) pos = hay.lastIndexOf(needle)
          }
          if (pos < 0) return 0
          view.dispatch({
            selection: { anchor: pos, head: pos + needle.length },
            effects: EditorView.scrollIntoView(pos, { y: 'center' }),
          })
          onFollowChangeRef.current(false)
          let count = 0
          let index = 0
          while (count < 100_000) {
            const found = hay.indexOf(needle, index)
            if (found < 0 || found > pos) break
            count += 1
            if (found === pos) break
            index = found + Math.max(1, needle.length)
          }
          return count
        },
      }
    },
    [],
  )

  return (
    <div
      ref={hostRef}
      className="h-full w-full overflow-hidden bg-[#080c14]"
      style={{ '--log-font-size': `${props.fontSize}px` } as React.CSSProperties}
    />
  )
})
