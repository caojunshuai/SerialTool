import { create } from 'zustand'

import { clampScrollback, DEFAULT_SCROLLBACK } from './constants'
import { migrateRules } from './defaultRules'
import { appendLabel, appendSuffix, errorText } from './format'
import { invoke } from './ipc'
import {
  DEFAULT_FOCUS_SEND_SHORTCUT,
  DEFAULT_SEARCH_SHORTCUT,
  normalizeShortcut,
} from './shortcut'
import { applyTheme } from './theme'
import type {
  AppendMode,
  Bootstrap,
  ConnectInfo,
  Macro,
  MacroFormat,
  PortInfo,
  Profile,
  RecordingInfo,
  SessionInfo,
  SessionMeta,
  Settings,
  StatusInfo,
} from './types'

export interface ToastMsg {
  id: number
  kind: 'info' | 'error' | 'success'
  text: string
}

export const fallbackSettings: Settings = {
  maxLines: DEFAULT_SCROLLBACK,
  theme: 'dark',
  autoCopy: true,
  logMode: 'text',
  recordTimestamps: true,
  recordDir: null,
  localEcho: false,
  fontSize: 13,
  fontFamily: '',
  sidebarWidth: 290,
  timestamps: true,
  enhance: true,
  shortcutSearch: DEFAULT_SEARCH_SHORTCUT,
  shortcutFocusSend: DEFAULT_FOCUS_SEND_SHORTCUT,
  lastProfileId: null,
  highlightRules: null,
}

interface AppStore {
  ready: boolean
  ports: PortInfo[]
  profiles: Profile[]
  macros: Macro[]
  settings: Settings
  toast: ToastMsg | null
  loopingMacroId: string | null
  /** 已打开的会话（支持多个） */
  sessions: SessionMeta[]
  activeSessionId: number | null
  statuses: Record<number, StatusInfo>
  /** 各会话已接收行数，以及终端是否已发生回滚 */
  lineCounts: Record<number, { lines: number; rolled: boolean }>
  connectingProfileIds: string[]

  init: () => Promise<void>
  refreshPorts: () => Promise<void>
  updateSettings: (patch: Partial<Settings>) => void

  openProfile: (profileId: string) => Promise<void>
  closeSession: (sessionId: number) => Promise<void>
  setActiveSession: (sessionId: number | null) => void
  setSessionStatus: (sessionId: number, status: StatusInfo) => void
  setSessionLines: (sessionId: number, lines: number, rolled: boolean) => void
  setSessionConnection: (sessionId: number, connected: boolean) => void
  disconnectSession: (sessionId: number) => Promise<boolean>
  reconnectSession: (sessionId: number) => Promise<boolean>
  startRecording: (sessionId: number) => Promise<RecordingInfo | null>
  stopRecording: (sessionId: number) => Promise<RecordingInfo | null>

  saveProfile: (profile: Profile) => Promise<void>
  deleteProfile: (id: string) => Promise<void>
  saveMacro: (macro: Macro) => Promise<void>
  deleteMacro: (id: string) => Promise<void>

  send: (
    sessionId: number,
    payload: string,
    format: MacroFormat,
    append: AppendMode,
  ) => Promise<boolean>
  sendMacro: (macro: Macro) => Promise<boolean>
  terminalInput: (sessionId: number, data: string) => void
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

const LEGACY_DEFAULT_SCROLLBACK = 200_000

export const useStore = create<AppStore>((set, get) => ({
  ready: false,
  ports: [],
  profiles: [],
  macros: [],
  settings: { ...fallbackSettings },
  toast: null,
  loopingMacroId: null,
  sessions: [],
  activeSessionId: null,
  statuses: {},
  lineCounts: {},
  connectingProfileIds: [],

  async init() {
    try {
      const boot = await invoke<Bootstrap>('bootstrap')
      const settings: Settings = { ...fallbackSettings, ...boot.settings }
      settings.maxLines = clampScrollback(
        settings.maxLines || DEFAULT_SCROLLBACK,
      )
      // 旧版本的默认上限是 20 万行（xterm 按列数占内存，两个会话就是几百 MB）。
      // 只在仍是旧默认值时收回到 2 万行，用户手动改过的值不动。
      let scrollbackAdjusted = false
      if (settings.maxLines === LEGACY_DEFAULT_SCROLLBACK) {
        settings.maxLines = DEFAULT_SCROLLBACK
        scrollbackAdjusted = true
      }
      if (settings.logMode !== 'raw' && settings.logMode !== 'both') {
        settings.logMode = 'text'
      }
      if (settings.theme !== 'light' && settings.theme !== 'mixed') {
        settings.theme = 'dark'
      }
      settings.shortcutSearch = normalizeShortcut(
        settings.shortcutSearch,
        DEFAULT_SEARCH_SHORTCUT,
      )
      settings.shortcutFocusSend = normalizeShortcut(
        settings.shortcutFocusSend,
        DEFAULT_FOCUS_SEND_SHORTCUT,
      )
      if (settings.shortcutSearch === settings.shortcutFocusSend) {
        settings.shortcutSearch = DEFAULT_SEARCH_SHORTCUT
        settings.shortcutFocusSend = DEFAULT_FOCUS_SEND_SHORTCUT
      }
      settings.highlightRules = migrateRules(settings.highlightRules)
      applyTheme(settings.theme)
      set({
        settings,
        // 老数据没有 interactive 字段，默认按交互式处理
        profiles: boot.profiles.map((profile) => ({
          ...profile,
          interactive: profile.interactive !== false,
        })),
        macros: boot.macros,
      })
      if (scrollbackAdjusted) {
        persistSettings(settings)
        get().notify(
          'info',
          `回滚上限已从 ${LEGACY_DEFAULT_SCROLLBACK.toLocaleString('zh-CN')} 调整为 ${DEFAULT_SCROLLBACK.toLocaleString('zh-CN')} 行，可在设置中修改`,
        )
      }
      await get().refreshPorts()
      set({ ready: true })
    } catch (err) {
      set({ ready: true })
      get().notify('error', `初始化失败: ${errorText(err)}`)
    }
  },

  async refreshPorts() {
    try {
      const ports = await invoke<PortInfo[]>('list_ports')
      set({ ports })
    } catch (err) {
      get().notify('error', `枚举串口失败: ${errorText(err)}`)
    }
  },

  updateSettings(patch) {
    const settings = { ...get().settings, ...patch }
    applyTheme(settings.theme)
    set({ settings })
    persistSettings(settings)
  },

  async openProfile(profileId) {
    const { profiles, sessions } = get()
    const profile = profiles.find((item) => item.id === profileId)
    if (!profile) return

    const existing = sessions.find((item) => item.profileId === profileId)
    if (existing) {
      set({ activeSessionId: existing.id })
      return
    }
    if (get().connectingProfileIds.includes(profileId)) return

    set({
      connectingProfileIds: [...get().connectingProfileIds, profileId],
    })
    try {
      const info = await invoke<ConnectInfo>('connect', { profile })
      const meta: SessionMeta = {
        id: info.sessionId,
        profileId: profile.id,
        profileName: profile.name,
        portName: info.portName,
        baudRate: info.baudRate,
        sessionDir: info.sessionDir ?? null,
        interactive: info.interactive !== false,
        connected: true,
        recording: false,
      }
      set({
        sessions: [...get().sessions, meta],
        activeSessionId: meta.id,
      })
      get().updateSettings({ lastProfileId: profile.id })
      get().notify('success', `已连接 ${info.portName} @ ${info.baudRate}`)
    } catch (err) {
      get().notify('error', errorText(err))
    } finally {
      set({
        connectingProfileIds: get().connectingProfileIds.filter(
          (id) => id !== profileId,
        ),
      })
    }
  },

  async closeSession(sessionId) {
    try {
      await invoke('close_session', { sessionId })
    } catch {
      /* 端口可能已被拔出 */
    }
    const sessions = get().sessions.filter((item) => item.id !== sessionId)
    const statuses = { ...get().statuses }
    delete statuses[sessionId]
    const lineCounts = { ...get().lineCounts }
    delete lineCounts[sessionId]
    let active = get().activeSessionId
    if (active === sessionId) {
      active = sessions.length > 0 ? sessions[sessions.length - 1].id : null
    }
    set({
      sessions,
      statuses,
      lineCounts,
      activeSessionId: active,
      loopingMacroId: active === null ? null : get().loopingMacroId,
    })
  },

  setActiveSession(sessionId) {
    if (sessionId !== null && !get().sessions.some((s) => s.id === sessionId)) {
      return
    }
    set({ activeSessionId: sessionId })
  },

  setSessionStatus(sessionId, status) {
    if (!get().sessions.some((s) => s.id === sessionId)) return
    set({ statuses: { ...get().statuses, [sessionId]: status } })
  },

  setSessionLines(sessionId, lines, rolled) {
    if (!get().sessions.some((s) => s.id === sessionId)) return
    const prev = get().lineCounts[sessionId]
    if (prev && prev.lines === lines && prev.rolled === rolled) return
    set({
      lineCounts: { ...get().lineCounts, [sessionId]: { lines, rolled } },
    })
  },

  setSessionConnection(sessionId, connected) {
    if (!get().sessions.some((s) => s.id === sessionId)) return
    set({
      sessions: get().sessions.map((session) =>
        session.id === sessionId
          ? { ...session, connected, recording: connected ? session.recording : false }
          : session,
      ),
    })
  },

  async disconnectSession(sessionId) {
    try {
      await invoke('disconnect', { sessionId })
      get().setSessionConnection(sessionId, false)
      return true
    } catch (err) {
      get().notify('error', errorText(err))
      return false
    }
  },

  async reconnectSession(sessionId) {
    try {
      const info = await invoke<SessionInfo>('reconnect', { sessionId })
      set({
        sessions: get().sessions.map((session) =>
          session.id === sessionId
            ? {
                ...session,
                connected: true,
                interactive: info.interactive,
                sessionDir: info.sessionDir ?? session.sessionDir,
                recording: info.recording,
              }
            : session,
        ),
      })
      return true
    } catch (err) {
      get().notify('error', errorText(err))
      return false
    }
  },

  async startRecording(sessionId) {
    try {
      const info = await invoke<RecordingInfo>('start_recording', { sessionId })
      set({
        sessions: get().sessions.map((session) =>
          session.id === sessionId
            ? { ...session, recording: true, sessionDir: info.dir }
            : session,
        ),
      })
      get().notify('success', '开始录制会话日志')
      return info
    } catch (err) {
      get().notify('error', errorText(err))
      return null
    }
  },

  async stopRecording(sessionId) {
    try {
      const info = await invoke<RecordingInfo | null>('stop_recording', {
        sessionId,
      })
      set({
        sessions: get().sessions.map((session) =>
          session.id === sessionId ? { ...session, recording: false } : session,
        ),
      })
      if (info) get().notify('info', '已停止录制')
      return info
    } catch (err) {
      get().notify('error', errorText(err))
      return null
    }
  },

  async saveProfile(profile) {
    try {
      const profiles = await invoke<Profile[]>('upsert_profile', { profile })
      set({ profiles })
      get().updateSettings({ lastProfileId: profile.id })
      get().notify('success', '连接配置已保存')
    } catch (err) {
      get().notify('error', errorText(err))
    }
  },

  async deleteProfile(id) {
    const name = get().profiles.find((item) => item.id === id)?.name
    try {
      const profiles = await invoke<Profile[]>('delete_profile', { id })
      set({ profiles })
      get().notify('success', `已删除连接配置「${name ?? id}」`)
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
    const name = get().macros.find((item) => item.id === id)?.name
    try {
      const macros = await invoke<Macro[]>('delete_macro', { id })
      set({ macros, loopingMacroId: null })
      get().notify('success', `已删除快捷命令「${name ?? id}」`)
    } catch (err) {
      get().notify('error', errorText(err))
    }
  },

  async send(sessionId, payload, format, append) {
    if (!payload) return false
    const data = format === 'text' ? payload + appendSuffix(append) : payload
    const display =
      format === 'hex' ? `HEX ${payload}` : payload + appendLabel(append)
    try {
      await invoke('send_input', {
        sessionId,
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
    const sessionId = get().activeSessionId
    if (sessionId === null) {
      get().notify('error', '请先在左侧打开一个连接')
      return false
    }
    return get().send(sessionId, macro.payload, macro.format, macro.append)
  },

  terminalInput(sessionId, data) {
    if (!data) return
    invoke('send_input', { sessionId, data, asHex: false, log: false }).catch(
      () => {
        /* 断线由 status 事件兜底 */
      },
    )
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
