import { useEffect, useState } from 'react'

import { newId } from '../lib/constants'
import { appendLabel } from '../lib/format'
import { useStore } from '../lib/store'
import type { AppendMode, Macro, MacroFormat } from '../lib/types'
import { Button, Field, Input, Modal, Select, Toggle } from './ui'

function blankMacro(): Macro {
  return {
    id: newId('macro'),
    name: '',
    payload: '',
    format: 'text',
    append: 'crlf',
    loopMs: null,
  }
}

export function MacroModal({
  open,
  macro,
  onClose,
}: {
  open: boolean
  macro: Macro | null
  onClose: () => void
}) {
  const saveMacro = useStore((s) => s.saveMacro)
  const [form, setForm] = useState<Macro>(() => blankMacro())

  useEffect(() => {
    if (!open) return
    setForm(macro ? { ...macro } : blankMacro())
  }, [open, macro])

  const patch = (value: Partial<Macro>) =>
    setForm((current) => ({ ...current, ...value }))

  const loopEnabled = Boolean(form.loopMs)

  const save = () => {
    const name =
      form.name.trim() ||
      form.payload.trim().slice(0, 24) ||
      '未命名命令'
    void saveMacro({
      ...form,
      name,
      loopMs: loopEnabled ? Math.max(50, form.loopMs ?? 1000) : null,
    }).then(onClose)
  }

  return (
    <Modal
      open={open}
      title={macro ? '编辑快捷命令' : '新建快捷命令'}
      subtitle="点击侧栏命令即可发送；Ctrl+1~9 发送前 9 条"
      onClose={onClose}
      width={600}
      footer={
        <>
          <Button onClick={onClose}>取消</Button>
          <Button variant="primary" onClick={save} disabled={!form.payload.trim()}>
            保存
          </Button>
        </>
      }
    >
      <div className="grid grid-cols-2 gap-x-3 gap-y-3">
        <Field label="命令名称" className="col-span-2">
          <Input
            value={form.name}
            onChange={(event) => patch({ name: event.target.value })}
            placeholder="例如：重启网络"
            className="w-full"
            autoFocus
          />
        </Field>

        <Field label="发送格式">
          <Select
            value={form.format}
            onChange={(event) =>
              patch({ format: event.target.value as MacroFormat })
            }
            className="w-full"
          >
            <option value="text">文本（UTF-8）</option>
            <option value="hex">HEX 字节</option>
          </Select>
        </Field>

        <Field label="结尾字符">
          <Select
            value={form.append}
            onChange={(event) =>
              patch({ append: event.target.value as AppendMode })
            }
            disabled={form.format === 'hex'}
            className="w-full"
          >
            <option value="none">无</option>
            <option value="crlf">CRLF (\r\n)</option>
            <option value="cr">CR (\r)</option>
            <option value="lf">LF (\n)</option>
          </Select>
        </Field>

        <Field
          label="命令内容"
          hint={
            form.format === 'hex'
              ? '支持 01 02 0A 或 01020A'
              : `实际发送：内容 + ${appendLabel(form.append) || '（无结尾）'}`
          }
          className="col-span-2"
        >
          <textarea
            value={form.payload}
            onChange={(event) => patch({ payload: event.target.value })}
            rows={5}
            spellCheck={false}
            placeholder={
              form.format === 'hex'
                ? '01 03 00 00 00 0A C5 CD'
                : 'uname -a'
            }
            className="w-full resize-y rounded-md border border-white/10 bg-black/30 px-2.5 py-2 font-mono text-xs leading-relaxed text-zinc-100 outline-none transition-colors placeholder:text-zinc-600 focus:border-emerald-400/60 focus:ring-1 focus:ring-emerald-400/20"
          />
        </Field>

        <div className="col-span-2 rounded-lg border border-white/10 bg-black/20 p-3">
          <Toggle
            checked={loopEnabled}
            onChange={(value) =>
              patch({ loopMs: value ? 1000 : null })
            }
            label="循环发送"
            description="按固定间隔重复发送，适合心跳/轮询场景"
          />
          {loopEnabled && (
            <div className="mt-2 flex items-center gap-2 pl-11">
              <Input
                value={form.loopMs ?? 1000}
                onChange={(event) => {
                  const digits = event.target.value.replace(/[^\d]/g, '')
                  patch({ loopMs: digits ? Number(digits) : 50 })
                }}
                className="w-28 font-mono"
              />
              <span className="text-[11px] text-zinc-500">毫秒 / 次</span>
            </div>
          )}
        </div>
      </div>
    </Modal>
  )
}
