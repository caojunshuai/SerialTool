import { useEffect, useState } from 'react'
import { open as openDialog } from '@tauri-apps/plugin-dialog'
import {
  CircleDot,
  FolderOpen,
  Highlighter,
  Keyboard,
  Palette,
  Plus,
  RotateCcw,
  Terminal,
  Trash2,
} from 'lucide-react'

import { clampScrollback, MAX_SCROLLBACK, newId } from '../lib/constants'
import { defaultRules } from '../lib/defaultRules'
import {
  CUSTOM_FONT,
  DEFAULT_FONT_FAMILY,
  FALLBACK_FONT_FAMILIES,
  fontStackFor,
  type FontFamilyInfo,
} from '../lib/fonts'
import { invoke, isTauri } from '../lib/ipc'
import {
  captureShortcut,
  DEFAULT_FOCUS_SEND_SHORTCUT,
  DEFAULT_SEARCH_SHORTCUT,
} from '../lib/shortcut'
import { useStore } from '../lib/store'
import type { HighlightRule, LogMode, ThemeMode } from '../lib/types'
import {
  Button,
  cx,
  EmptyHint,
  Field,
  IconButton,
  Input,
  Modal,
  Select,
  Toggle,
} from './ui'

type SettingsTab =
  | 'appearance'
  | 'terminal'
  | 'shortcuts'
  | 'highlight'
  | 'recording'

const TABS: { id: SettingsTab; label: string; icon: typeof Palette }[] = [
  { id: 'appearance', label: '外观', icon: Palette },
  { id: 'terminal', label: '终端', icon: Terminal },
  { id: 'shortcuts', label: '快捷键', icon: Keyboard },
  { id: 'highlight', label: '高亮规则', icon: Highlighter },
  { id: 'recording', label: '会话录制', icon: CircleDot },
]

/** 快捷键录入：点一下输入框，直接按下想用的组合键 */
function ShortcutField({
  label,
  defaultValue,
  value,
  otherLabel,
  otherValue,
  onChange,
}: {
  label: string
  defaultValue: string
  value: string
  otherLabel: string
  otherValue: string
  onChange: (value: string) => void
}) {
  const notify = useStore((s) => s.notify)
  const [recording, setRecording] = useState(false)

  useEffect(() => {
    if (!recording) return
    const onKey = (event: KeyboardEvent) => {
      event.preventDefault()
      event.stopPropagation()
      if (event.key === 'Escape') {
        setRecording(false)
        return
      }
      const captured = captureShortcut(event)
      if (captured.kind === 'wait') return
      if (captured.kind === 'invalid') {
        notify('error', captured.reason)
        return
      }
      if (captured.shortcut === otherValue) {
        notify('error', `与「${otherLabel}」的快捷键重复`)
        return
      }
      onChange(captured.shortcut)
      setRecording(false)
    }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
  }, [recording, onChange, otherLabel, otherValue, notify])

  return (
    <Field label={label} hint={`默认 ${defaultValue}`}>
      <div className="flex items-center gap-2">
        <Input
          readOnly
          value={recording ? '按下快捷键…' : value}
          onClick={() => setRecording(true)}
          onBlur={() => setRecording(false)}
          spellCheck={false}
          title="点击后按下组合键"
          className={cx(
            'w-full cursor-pointer text-center font-mono',
            recording && 'border-emerald-400/60 text-emerald-300',
          )}
        />
        {value !== defaultValue && (
          <IconButton
            title="恢复默认"
            onClick={() => onChange(defaultValue)}
          >
            <RotateCcw size={13} />
          </IconButton>
        )}
      </div>
    </Field>
  )
}

function regexValid(pattern: string): boolean {
  try {
    new RegExp(pattern)
    return true
  } catch {
    return false
  }
}

export function SettingsModal({
  open,
  onClose,
}: {
  open: boolean
  onClose: () => void
}) {
  const settings = useStore((s) => s.settings)
  const updateSettings = useStore((s) => s.updateSettings)
  const rules = settings.highlightRules ?? []
  const [tab, setTab] = useState<SettingsTab>('appearance')
  const [customFont, setCustomFont] = useState(false)
  const [fontFamilies, setFontFamilies] = useState<FontFamilyInfo[] | null>(null)

  useEffect(() => {
    if (open) setCustomFont(false)
  }, [open])

  // 打开外观页时读本机字体；读失败退回内置常见字体，自定义输入仍可用
  useEffect(() => {
    if (!open || tab !== 'appearance' || fontFamilies) return
    let alive = true
    invoke<FontFamilyInfo[]>('list_font_families')
      .then((list) => {
        if (alive) setFontFamilies(list)
      })
      .catch(() => {
        if (alive) setFontFamilies(FALLBACK_FONT_FAMILIES)
      })
    return () => {
      alive = false
    }
  }, [open, tab, fontFamilies])

  const fontList = fontFamilies ?? FALLBACK_FONT_FAMILIES
  const knownFont = fontList.some(
    (font) => fontStackFor(font.name) === settings.fontFamily,
  )
  const showCustomFont =
    customFont || (!knownFont && settings.fontFamily !== '')

  const setRules = (next: HighlightRule[]) =>
    updateSettings({ highlightRules: next })

  const patchRule = (id: string, patch: Partial<HighlightRule>) =>
    setRules(
      rules.map((rule) => (rule.id === id ? { ...rule, ...patch } : rule)),
    )

  const chooseRecordDir = async () => {
    if (!isTauri()) {
      updateSettings({ recordDir: 'D:\\SerialTool-record' })
      return
    }
    try {
      const picked = await openDialog({
        directory: true,
        multiple: false,
        title: '选择录制保存目录',
        defaultPath: settings.recordDir ?? undefined,
      })
      if (typeof picked === 'string' && picked) {
        updateSettings({ recordDir: picked })
      }
    } catch {
      /* 对话框不可用时保持原设置 */
    }
  }

  return (
    <Modal
      open={open}
      title="设置"
      subtitle="所有修改自动保存"
      onClose={onClose}
      width={860}
      bodyClassName="flex h-[68vh] max-h-[560px] min-h-[380px]"
      footer={
        <Button variant="primary" onClick={onClose}>
          完成
        </Button>
      }
    >
      <nav className="flex w-[176px] shrink-0 flex-col gap-0.5 border-r border-line bg-subtle p-2">
        {TABS.map((item) => {
          const active = tab === item.id
          const Icon = item.icon
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => setTab(item.id)}
              className={cx(
                'flex h-9 items-center gap-2 rounded-md px-2.5 text-left text-xs transition-colors',
                active
                  ? 'bg-emerald-500/10 font-medium text-emerald-300'
                  : 'text-zinc-400 hover:bg-hover hover:text-zinc-200',
              )}
            >
              <Icon
                size={14}
                className={cx(
                  'shrink-0',
                  active ? 'text-emerald-300' : 'text-zinc-500',
                )}
              />
              <span className="truncate">{item.label}</span>
            </button>
          )
        })}
      </nav>

      <div className="min-w-0 flex-1 overflow-y-auto px-5 py-4">
        {tab === 'appearance' && (
          <div className="space-y-4">
            <Field label="主题" className="max-w-[240px]">
              <Select
                value={settings.theme}
                onChange={(value) =>
                  updateSettings({ theme: value as ThemeMode })
                }
                options={[
                  { value: 'dark', label: '深色' },
                  { value: 'light', label: '浅色' },
                  { value: 'mixed', label: '浅色 + 深色终端' },
                ]}
                className="w-full"
              />
            </Field>
            <Toggle
              checked={settings.timestamps}
              onChange={(value) => updateSettings({ timestamps: value })}
              label="左侧时间戳列"
            />
            <div className="grid grid-cols-2 gap-3">
              <Field label="日志字体" hint="本机已安装">
                <Select
                  searchable
                  value={showCustomFont ? CUSTOM_FONT : settings.fontFamily}
                  options={[
                    { value: '', label: '默认' },
                    ...fontList.map((font) => ({
                      value: fontStackFor(font.name),
                      label: font.name,
                    })),
                    { value: CUSTOM_FONT, label: '自定义…' },
                  ]}
                  onChange={(value) => {
                    if (value === CUSTOM_FONT) {
                      setCustomFont(true)
                      return
                    }
                    setCustomFont(false)
                    updateSettings({ fontFamily: value })
                  }}
                  className="w-full"
                />
              </Field>
              <Field label="日志字号" hint="px">
                <Input
                  type="number"
                  value={settings.fontSize}
                  min={10}
                  max={24}
                  onChange={(event) =>
                    updateSettings({
                      fontSize: Math.min(
                        24,
                        Math.max(
                          10,
                          Number(event.target.value.replace(/[^\d]/g, '')) ||
                            13,
                        ),
                      ),
                    })
                  }
                  className="w-full font-mono"
                />
              </Field>
            </div>
            {showCustomFont && (
              <Field label="自定义字体" hint="CSS font-family，多个用逗号分隔">
                <Input
                  value={settings.fontFamily}
                  onChange={(event) =>
                    updateSettings({ fontFamily: event.target.value })
                  }
                  placeholder={DEFAULT_FONT_FAMILY}
                  spellCheck={false}
                  className="w-full font-mono text-[11px]"
                />
              </Field>
            )}
          </div>
        )}

        {tab === 'terminal' && (
          <div className="space-y-4">
            <div className="grid grid-cols-2 gap-3">
              <Field
                label="终端回滚行数"
                hint={`最多 ${MAX_SCROLLBACK}（内存随行数增长）`}
              >
                <Input
                  type="number"
                  value={settings.maxLines}
                  min={1000}
                  max={MAX_SCROLLBACK}
                  step={1000}
                  onChange={(event) =>
                    updateSettings({
                      maxLines: clampScrollback(
                        Number(event.target.value.replace(/[^\d]/g, '')) ||
                          1000,
                      ),
                    })
                  }
                  className="w-full font-mono"
                />
              </Field>
            </div>
            <div className="grid grid-cols-2 gap-x-6">
              <Toggle
                checked={settings.autoCopy}
                onChange={(value) => updateSettings({ autoCopy: value })}
                label="选中自动复制"
              />
              <Toggle
                checked={settings.localEcho}
                onChange={(value) => updateSettings({ localEcho: value })}
                label="终端本地回显"
              />
            </div>
          </div>
        )}

        {tab === 'shortcuts' && (
          <div className="grid grid-cols-2 gap-3">
            <ShortcutField
              label="打开搜索"
              defaultValue={DEFAULT_SEARCH_SHORTCUT}
              value={settings.shortcutSearch}
              otherLabel="聚焦发送框"
              otherValue={settings.shortcutFocusSend}
              onChange={(value) => updateSettings({ shortcutSearch: value })}
            />
            <ShortcutField
              label="聚焦发送框"
              defaultValue={DEFAULT_FOCUS_SEND_SHORTCUT}
              value={settings.shortcutFocusSend}
              otherLabel="打开搜索"
              otherValue={settings.shortcutSearch}
              onChange={(value) =>
                updateSettings({ shortcutFocusSend: value })
              }
            />
          </div>
        )}

        {tab === 'highlight' && (
          <>
            <div className="mb-3 flex items-center justify-between gap-3">
              <Toggle
                checked={settings.enhance}
                onChange={(value) => updateSettings({ enhance: value })}
                label="日志规则高亮"
              />
              <div className="flex shrink-0 items-center gap-2">
                <Button onClick={() => setRules(defaultRules())}>
                  <RotateCcw size={12} />
                  恢复默认
                </Button>
                <Button
                  variant="accent"
                  onClick={() =>
                    setRules([
                      ...rules,
                      {
                        id: newId('rule'),
                        name: '新规则',
                        pattern: '\\bREPLACE_ME\\b',
                        color: '#f472b6',
                        bold: false,
                        enabled: true,
                        custom: true,
                      },
                    ])
                  }
                >
                  <Plus size={12} />
                  新增
                </Button>
              </div>
            </div>
            <p className="mb-3 text-[11px] text-zinc-500">
              按列表顺序优先匹配，命中后跳过重叠的后续规则（JavaScript 正则）。
            </p>
            {rules.length === 0 ? (
              <EmptyHint
                compact
                icon={<Highlighter size={15} />}
                title="还没有高亮规则"
              />
            ) : (
              <div className="space-y-2">
                {rules.map((rule, index) => (
                  <div
                    key={rule.id}
                    className={cx(
                      'rounded-lg border bg-subtle p-2 transition-colors',
                      rule.enabled
                        ? 'border-line'
                        : 'border-line-soft opacity-60',
                    )}
                  >
                    <div className="flex items-center gap-2">
                      <input
                        type="checkbox"
                        checked={rule.enabled}
                        onChange={(event) =>
                          patchRule(rule.id, {
                            enabled: event.target.checked,
                          })
                        }
                        className="h-3.5 w-3.5 accent-emerald-500"
                        title="启用"
                      />
                      <input
                        type="color"
                        value={rule.color}
                        onChange={(event) =>
                          patchRule(rule.id, { color: event.target.value })
                        }
                        className="h-6 w-8 cursor-pointer rounded border border-line bg-transparent p-0"
                        title="颜色"
                      />
                      <Input
                        value={rule.name}
                        onChange={(event) =>
                          patchRule(rule.id, { name: event.target.value })
                        }
                        className="h-6 w-36 text-[11px]"
                      />
                      <label className="flex cursor-pointer items-center gap-1 text-[10px] text-zinc-400">
                        <input
                          type="checkbox"
                          checked={Boolean(rule.bold)}
                          onChange={(event) =>
                            patchRule(rule.id, {
                              bold: event.target.checked,
                            })
                          }
                          className="h-3 w-3 accent-emerald-500"
                        />
                        加粗
                      </label>
                      <span className="flex-1" />
                      <span className="font-mono text-[10px] text-zinc-500">
                        #{index + 1}
                      </span>
                      <IconButton
                        title="删除规则"
                        className="h-6 w-6 hover:text-red-300"
                        onClick={() =>
                          setRules(
                            rules.filter((item) => item.id !== rule.id),
                          )
                        }
                      >
                        <Trash2 size={12} />
                      </IconButton>
                    </div>
                    <Input
                      value={rule.pattern}
                      onChange={(event) =>
                        patchRule(rule.id, { pattern: event.target.value })
                      }
                      spellCheck={false}
                      className={cx(
                        'mt-1.5 h-6 w-full font-mono text-[11px]',
                        !regexValid(rule.pattern) && 'border-red-500/60',
                      )}
                      title={
                        regexValid(rule.pattern)
                          ? '正则表达式'
                          : '正则语法错误'
                      }
                    />
                  </div>
                ))}
              </div>
            )}
          </>
        )}

        {tab === 'recording' && (
          <div className="space-y-4">
            <div>
              <span className="mb-1 flex items-center gap-1.5 text-[11px] font-medium text-zinc-400">
                保存位置
                <span className="font-normal text-zinc-500">
                  按端口建子目录；留空为启动目录下的 record/
                </span>
              </span>
              <div className="flex items-center gap-2">
                <Input
                  value={settings.recordDir ?? ''}
                  onChange={(event) =>
                    updateSettings({ recordDir: event.target.value || null })
                  }
                  placeholder="默认：<启动目录>\record"
                  spellCheck={false}
                  className="min-w-0 flex-1 font-mono text-[11px]"
                />
                <Button onClick={chooseRecordDir}>
                  <FolderOpen size={13} />
                  选择…
                </Button>
                {settings.recordDir && (
                  <IconButton
                    title="恢复默认"
                    onClick={() => updateSettings({ recordDir: null })}
                  >
                    <RotateCcw size={13} />
                  </IconButton>
                )}
              </div>
            </div>
            <div className="grid grid-cols-2 gap-3">
              <Field label="会话录制内容" hint="点会话工具栏「录制」时写盘">
                <Select
                  value={settings.logMode}
                  options={[
                    { value: 'text', label: '文本日志（.log）' },
                    { value: 'raw', label: '原始字节（.bin）' },
                    { value: 'both', label: '文本 + 原始字节' },
                  ]}
                  onChange={(value) =>
                    updateSettings({ logMode: value as LogMode })
                  }
                  className="w-full"
                />
              </Field>
            </div>
            <Toggle
              checked={settings.recordTimestamps}
              onChange={(value) => updateSettings({ recordTimestamps: value })}
              label="文本日志保存时间戳"
              description="每行前缀时间，仅影响 .log"
            />
          </div>
        )}
      </div>
    </Modal>
  )
}
