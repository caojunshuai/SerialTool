import { createRoot } from 'react-dom/client'
import '@xterm/xterm/css/xterm.css'

import './index.css'
import App from './App'
import { DetachedSession } from './components/DetachedSession'
import { restoreTheme } from './lib/theme'

restoreTheme()

// WebView2 的原生右键菜单（刷新/另存为/检查）样式和界面割裂，全局关掉；
// 日志终端区域由 SessionPane 自己弹自绘菜单。
window.addEventListener('contextmenu', (event) => event.preventDefault())

const container = document.getElementById('root')
if (!container) throw new Error('#root not found')

// `?session=<id>` 由「在新窗口打开」使用，只渲染单个会话
const sessionParam = Number(
  new URLSearchParams(window.location.search).get('session'),
)

createRoot(container).render(
  Number.isFinite(sessionParam) && sessionParam > 0 ? (
    <DetachedSession sessionId={sessionParam} />
  ) : (
    <App />
  ),
)
