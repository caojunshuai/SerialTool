import { useEffect, useState } from 'react'
import { RefreshCw } from 'lucide-react'

import { BAUD_RATES, newId } from '../lib/constants'
import { useStore } from '../lib/store'
import type {
  FlowControl,
  Parity,
  Profile,
  StopBits,
} from '../lib/types'
import { Button, Field, Input, Modal, Select, Toggle } from './ui'

function blankProfile(port: string): Profile {
  return {
    id: newId('profile'),
    name: '',
    portName: port,
    baudRate: 115200,
    dataBits: 8,
    stopBits: '1',
    parity: 'none',
    flowControl: 'none',
    dtr: true,
    rts: true,
    createdAt: Date.now(),
    updatedAt: Date.now(),
  }
}

export function ProfileModal({
  open,
  profile,
  onClose,
}: {
  open: boolean
  profile: Profile | null
  onClose: () => void
}) {
  const ports = useStore((s) => s.ports)
  const refreshPorts = useStore((s) => s.refreshPorts)
  const saveProfile = useStore((s) => s.saveProfile)
  const [form, setForm] = useState<Profile>(() => blankProfile(''))

  useEffect(() => {
    if (!open) return
    const state = useStore.getState()
    setForm(
      profile
        ? { ...profile }
        : blankProfile(state.draftPort || state.ports[0]?.portName || ''),
    )
  }, [open, profile])

  const patch = (value: Partial<Profile>) =>
    setForm((current) => ({ ...current, ...value }))

  const save = () => {
    const name = form.name.trim() || form.portName || '未命名配置'
    void saveProfile({ ...form, name, updatedAt: Date.now() }).then(onClose)
  }

  return (
    <Modal
      open={open}
      title={profile ? '编辑连接配置' : '新建连接配置'}
      subtitle="保存后可一键切换，参数在连接前可随时修改"
      onClose={onClose}
      width={620}
      footer={
        <>
          <Button onClick={onClose}>取消</Button>
          <Button variant="primary" onClick={save} disabled={!form.portName}>
            保存
          </Button>
        </>
      }
    >
      <div className="grid grid-cols-2 gap-x-3 gap-y-3">
        <Field label="配置名称" className="col-span-2">
          <Input
            value={form.name}
            onChange={(event) => patch({ name: event.target.value })}
            placeholder="例如：开发板 debug 口"
            className="w-full"
            autoFocus
          />
        </Field>

        <Field label="串口" hint="USB 转串口会自动识别型号" className="col-span-2">
          <div className="flex gap-2">
            <Select
              value={form.portName}
              onChange={(event) => patch({ portName: event.target.value })}
              className="min-w-0 flex-1"
            >
              {!ports.some((port) => port.portName === form.portName) &&
                form.portName && (
                  <option value={form.portName}>{form.portName}</option>
                )}
              {ports.length === 0 && <option value="">未发现串口</option>}
              {ports.map((port) => (
                <option key={port.portName} value={port.portName}>
                  {port.label}
                </option>
              ))}
            </Select>
            <Button
              onClick={() => void refreshPorts()}
              title="刷新串口列表"
              className="shrink-0"
            >
              <RefreshCw size={13} />
              刷新
            </Button>
          </div>
        </Field>

        <Field label="波特率" hint="可输入任意值">
          <Input
            list="profile-baud-rates"
            value={form.baudRate || ''}
            onChange={(event) => {
              const digits = event.target.value.replace(/[^\d]/g, '')
              patch({ baudRate: digits ? Number(digits) : 0 })
            }}
            onBlur={() => {
              if (!form.baudRate || form.baudRate < 50) patch({ baudRate: 115200 })
            }}
            className="w-full font-mono"
          />
          <datalist id="profile-baud-rates">
            {BAUD_RATES.map((rate) => (
              <option key={rate} value={rate} />
            ))}
          </datalist>
        </Field>

        <Field label="数据位">
          <Select
            value={form.dataBits}
            onChange={(event) => patch({ dataBits: Number(event.target.value) })}
            className="w-full"
          >
            <option value={8}>8</option>
            <option value={7}>7</option>
            <option value={6}>6</option>
            <option value={5}>5</option>
          </Select>
        </Field>

        <Field label="校验位">
          <Select
            value={form.parity}
            onChange={(event) => patch({ parity: event.target.value as Parity })}
            className="w-full"
          >
            <option value="none">None（无）</option>
            <option value="even">Even（偶）</option>
            <option value="odd">Odd（奇）</option>
          </Select>
        </Field>

        <Field label="停止位">
          <Select
            value={form.stopBits}
            onChange={(event) =>
              patch({ stopBits: event.target.value as StopBits })
            }
            className="w-full"
          >
            <option value="1">1</option>
            <option value="2">2</option>
          </Select>
        </Field>

        <Field label="流控" className="col-span-2">
          <Select
            value={form.flowControl}
            onChange={(event) =>
              patch({ flowControl: event.target.value as FlowControl })
            }
            className="w-full"
          >
            <option value="none">无</option>
            <option value="hardware">硬件 RTS/CTS</option>
            <option value="software">软件 XON/XOFF</option>
          </Select>
        </Field>

        <div className="col-span-2 mt-1 grid grid-cols-2 gap-3 rounded-lg border border-white/10 bg-black/20 p-3">
          <Toggle
            checked={form.dtr}
            onChange={(value) => patch({ dtr: value })}
            label="DTR"
            description="连接时拉高数据终端就绪引脚"
          />
          <Toggle
            checked={form.rts}
            onChange={(value) => patch({ rts: value })}
            label="RTS"
            description="连接时拉高请求发送引脚"
          />
        </div>
      </div>
    </Modal>
  )
}
