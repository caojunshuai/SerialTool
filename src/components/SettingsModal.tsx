import { type ReactNode } from 'react'
import { Plus, RotateCcw, Trash2 } from 'lucide-react'

import { newId } from '../lib/constants'
import { defaultRules } from '../lib/defaultRules'
import { useStore } from '../lib/store'
import type { HighlightRule, LogMode } from '../lib/types'
import { Button, Field, IconButton, Input, Modal, Select, Toggle, cx } from './ui'

function Section({
  title,
  action,
  children,
}: {
  title: string
  action?: ReactNode
  children: ReactNode
}) {
  return (
    <section className="mb-5 last:mb-0">
      <div className="mb-2 flex items-center justify-between">
        <h3 className="text-[11px] font-semibold uppercase tracking-wider text-zinc-400">
          {title}
        </h3>
        {action}
      </div>
      {children}
    </section>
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

  const setRules = (next: HighlightRule[]) =>
    updateSettings({ highlightRules: next })

  const patchRule = (id: string, patch: Partial<HighlightRule>) =>
    setRules(
      rules.map((rule) => (rule.id === id ? { ...rule, ...patch } : rule)),
    )

  return (
    <Modal
      open={open}
      title="设置"
      subtitle="所有修改自动保存"
      onClose={onClose}
      width={760}
      footer={
        <Button variant="primary" onClick={onClose}>
          完成
        </Button>
      }
    >
      <Section title="显示与交互">
        <div className="grid grid-cols-2 gap-x-6">
          <Toggle
            checked={settings.timestamps}
            onChange={(value) => updateSettings({ timestamps: value })}
            label="左侧时间戳列"
            description="接收时间独立渲染在每行左侧，不受设备 \r、整行重绘和全屏程序影响"
          />
          <Toggle
            checked={settings.enhance}
            onChange={(value) => updateSettings({ enhance: value })}
            label="日志规则高亮"
            description="按规则给日志文本着色；vi/top 等全屏程序运行时自动暂停"
          />
          <Toggle
            checked={settings.autoCopy}
            onChange={(value) => updateSettings({ autoCopy: value })}
            label="选中自动复制"
            description="鼠标选中终端文字后立即写入剪贴板"
          />
          <Toggle
            checked={settings.localEcho}
            onChange={(value) => updateSettings({ localEcho: value })}
            label="终端本地回显"
            description="设备不回显按键时打开；运行 vi 等全屏程序请关闭"
          />
        </div>
        <div className="mt-3 grid grid-cols-2 gap-3">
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
          <Field label="终端回滚行数" hint="最多 50000">
            <Input
              type="number"
              value={settings.maxLines}
              min={1000}
              max={50000}
              step={1000}
              onChange={(event) =>
                updateSettings({
                  maxLines: Math.min(
                    50000,
                    Math.max(
                      1000,
                      Number(event.target.value.replace(/[^\d]/g, '')) || 1000,
                    ),
                  ),
                })
              }
              className="w-full font-mono"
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
                      Number(event.target.value.replace(/[^\d]/g, '')) || 13,
                    ),
                  ),
                })
              }
              className="w-full font-mono"
            />
          </Field>
        </div>
      </Section>

      <Section
        title="高亮规则"
        action={
          <div className="flex items-center gap-2">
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
        }
      >
        <p className="mb-2 text-[11px] text-zinc-400">
          按列表顺序优先匹配，规则命中后会跳过与之重叠的低优先级规则。正则为
          JavaScript 语法。
        </p>
        <div className="space-y-2">
          {rules.map((rule, index) => (
            <div
              key={rule.id}
              className={cx(
                'rounded-lg border bg-black/20 p-2 transition-colors',
                rule.enabled ? 'border-white/10' : 'border-white/5 opacity-60',
              )}
            >
              <div className="flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={rule.enabled}
                  onChange={(event) =>
                    patchRule(rule.id, { enabled: event.target.checked })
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
                  className="h-6 w-8 cursor-pointer rounded border border-white/10 bg-transparent p-0"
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
                      patchRule(rule.id, { bold: event.target.checked })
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
                    setRules(rules.filter((item) => item.id !== rule.id))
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
                title={regexValid(rule.pattern) ? '正则表达式' : '正则语法错误'}
              />
            </div>
          ))}
        </div>
      </Section>
    </Modal>
  )
}
