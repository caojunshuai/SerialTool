import { create } from 'zustand'

import { defaultRules } from './defaultRules'
import { appendLabel, appendSuffix, errorText } from './format'
import { invoke } from './ipc'
import type {
  AppConnection,
  AppendMode,
  Bootstrap,
  ConnectInfo,
  Macro,
  MacroFormat,
  PortInfo,
  Profile,
  Settings,
  StatusInfo,
  ViewMode,
} from './types'

export interface ToastMsg {
  id: number
  kind: 'info' | 'error' | 'success'
  text: string
}

export const fallbackSettings: Settings = {
  maxLines: 200_000,
  showTimestamps: true,
  autoCopy: true,
  saveSession: true,
  localEcho: false,
  fontSize: 13,
  activeView: 'log',
  lastProfileId: null,
  highlightRules: null,
}

interface AppStore {
  ready: boolean
  ports: PortInfo[]
  profiles: Profile[]
  macros: Macro[]
  settings: Settings
  selectedProfileId: string | null
  draftPort: string
  draftBaud: number
  connection: AppConnection | null
  status: StatusInfo | null
  busy: boolean
  toast: ToastMsg | null
  loopingMacroId: string | null

  init: () => Promise<void>
  refreshPorts: () => Promise<void>
  applyProfile: (profile: Profile) => void
  setDraft: (patch: { port?: string; baud?: number }) => void
  connect: () => Promise<void>
  disconnect: () => Promise<void>
  send: (payload: string, format: MacroFormat, append: AppendMode) => Promise<boolean>
  sendMacro: (macro: Macro) => Promise<boolean>
  terminalInput: (data: string) => void
  updateSettings: (patch: Partial<Settings>) => void
  setView: (view: ViewMode) => void
  saveProfile: (profile: Profile) => Promise<void>
  deleteProfile: (id: string) => Promise<void>
  saveMacro: (macro: Macro) => Promise<void>
  deleteMacro: (id: string) => Promise<void>
  setLooping: (id: string | null) => void
  notify: (kind: ToastMsg['kind'], text: string) => void
  dismissToast: () => void
}

let settingsTimer: ReturnType<typeof setTimeout> | undefined

function persistSettings(settings: Settings) {
  if (settingsTimer) clearTimeout(settingsTimer)
  settingsTimer = setTimeout(() => {
    invoke('save_settings', { settings }).catch(() => {
      /* 配置保存失败不打断操作 */
    })
  }, 250)
}

function buildProfile(
  base: Profile | undefined,
  portName: string,
  baudRate: number,
): Profile {
  return {
    id: base?.id ?? `adhoc-${Date.now()}`,
    name: base?.name ?? '临时连接',
    portName,
    baudRate,
    dataBits: base?.dataBits ?? 8,
    stopBits: base?.stopBits ?? '1',
    parity: base?.parity ?? 'none',
    flowControl: base?.flowControl ?? 'none',
    dtr: base?.dtr ?? true,
    rts: base?.rts ?? true,
    createdAt: base?.createdAt ?? Date.now(),
    updatedAt: Date.now(),
  }
}

export const useStore = create<AppStore>((set, get) => ({
  ready: false,
  ports: [],
  profiles: [],
  macros: [],
  settings: { ...fallbackSettings },
  selectedProfileId: null,
  draftPort: '',
  draftBaud: 115200,
  connection: null,
  status: null,
  busy: false,
  toast: null,
  loopingMacroId: null,

  async init() {
    try {
      const boot = await invoke<Bootstrap>('bootstrap')
      const settings: Settings = { ...fallbackSettings, ...boot.settings }
      if (!settings.highlightRules || settings.highlightRules.length === 0) {
        settings.highlightRules = defaultRules()
      }
      set({
        settings,
        profiles: boot.profiles,
        macros: boot.macros,
      })
      await get().refreshPorts()
      const selected =
        boot.profiles.find((p) => p.id === settings.lastProfileId) ??
        boot.profiles[0] ??
        null
      if (selected) {
        set({
          selectedProfileId: selected.id,
          draftPort: selected.portName,
          draftBaud: selected.baudRate,
        })
      }
      set({ ready: true })
    } catch (err) {
      set({ ready: true })
      get().notify('error', `初始化失败: ${errorText(err)}`)
    }
  },

  async refreshPorts() {
    try {
      const ports = await invoke<PortInfo[]>('list_ports')
      const current = get().draftPort
      const keep = current || ports[0]?.portName || ''
      set({ ports, draftPort: keep })
    } catch (err) {
      get().notify('error', `枚举串口失败: ${errorText(err)}`)
    }
  },

  applyProfile(profile) {
    set({
      selectedProfileId: profile.id,
      draftPort: profile.portName,
      draftBaud: profile.baudRate,
    })
    get().updateSettings({ lastProfileId: profile.id })
  },

  setDraft(patch) {
    set({
      draftPort: patch.port ?? get().draftPort,
      draftBaud: patch.baud ?? get().draftBaud,
    })
  },

  async connect() {
    const { draftPort, draftBaud, profiles, selectedProfileId } = get()
    if (!draftPort) {
      get().notify('error', '请选择串口')
      return
    }
    const base = profiles.find((p) => p.id === selectedProfileId)
    const profile = buildProfile(base, draftPort, draftBaud)
    try {
      set({ busy: true })
      const info = await invoke<ConnectInfo>('connect', { profile })
      set({
        connection: {
          sessionId: info.sessionId,
          portName: info.portName,
          baudRate: info.baudRate,
          sessionDir: info.sessionDir ?? null,
        },
        status: null,
      })
      if (base) get().updateSettings({ lastProfileId: base.id })
      get().notify('success', `已连接 ${info.portName} @ ${info.baudRate}`)
    } catch (err) {
      get().notify('error', errorText(err))
    } finally {
      set({ busy: false })
    }
  },

  async disconnect() {
    try {
      await invoke('disconnect')
    } catch {
      /* 端口可能已被拔出 */
    }
    set({ connection: null, status: null, loopingMacroId: null })
  },

  async send(payload, format, append) {
    if (!get().connection) {
      get().notify('error', '请先连接串口')
      return false
    }
    if (!payload) return false
    const data = format === 'text' ? payload + appendSuffix(append) : payload
    const display =
      format === 'hex' ? `HEX ${payload}` : payload + appendLabel(append)
    try {
      await invoke('send_input', {
        data,
        asHex: format === 'hex',
        log: true,
        display,
      })
      return true
    } catch (err) {
      get().notify('error', errorText(err))
      return false
    }
  },

  async sendMacro(macro) {
    return get().send(macro.payload, macro.format, macro.append)
  },

  terminalInput(data) {
    if (!get().connection || !data) return
    invoke('send_input', { data, asHex: false, log: false }).catch(() => {
      /* 断线由 status 事件兜底 */
    })
  },

  updateSettings(patch) {
    const settings = { ...get().settings, ...patch }
    set({ settings })
    persistSettings(settings)
  },

  setView(view) {
    if (get().settings.activeView === view) return
    get().updateSettings({ activeView: view })
  },

  async saveProfile(profile) {
    try {
      const profiles = await invoke<Profile[]>('upsert_profile', { profile })
      set({
        profiles,
        selectedProfileId: profile.id,
        draftPort: profile.portName,
        draftBaud: profile.baudRate,
      })
      get().updateSettings({ lastProfileId: profile.id })
      get().notify('success', '连接配置已保存')
    } catch (err) {
      get().notify('error', errorText(err))
    }
  },

  async deleteProfile(id) {
    try {
      const profiles = await invoke<Profile[]>('delete_profile', { id })
      set({ profiles })
      if (get().selectedProfileId === id) {
        set({ selectedProfileId: null })
      }
    } catch (err) {
      get().notify('error', errorText(err))
    }
  },

  async saveMacro(macro) {
    try {
      const macros = await invoke<Macro[]>('upsert_macro', { macroItem: macro })
      set({ macros })
      get().notify('success', '快捷命令已保存')
    } catch (err) {
      get().notify('error', errorText(err))
    }
  },

  async deleteMacro(id) {
    try {
      const macros = await invoke<Macro[]>('delete_macro', { id })
      set({ macros, loopingMacroId: null })
    } catch (err) {
      get().notify('error', errorText(err))
    }
  },

  setLooping(id) {
    set({ loopingMacroId: id })
  },

  notify(kind, text) {
    const id = Date.now() + Math.random()
    set({ toast: { id, kind, text } })
    setTimeout(() => {
      if (get().toast?.id === id) set({ toast: null })
    }, 3800)
  },

  dismissToast() {
    set({ toast: null })
  },
}))
