import { mount } from 'svelte'
import './app.css'
import App from './App.svelte'
import { commands } from './lib/ipc'
import { installExternalLinkHandler } from './lib/externalLinks'
import { isFramed } from './lib/appOrigin'
import { installCspViolationRecorder } from './lib/cspViolations'
import { installNativeInsets } from './lib/nativeInsets'
import { refreshLocale } from './lib/refreshLocale'

// CSP 違反を記録する(Issue #612)。違反イベントは非同期に届くので、import 中に起きた分も拾える。
installCspViolationRecorder()

// 外部リンクは WebView 自身で開かず OS 側で開く。モーダル内など click の伝播を止める祖先の下でも
// 効くよう捕捉フェーズで受ける(Issue #657)。
installExternalLinkHandler()

// WebView既定の右クリックメニュー(「戻る」「ページの検証」等、デスクトップアプリには
// そぐわないブラウザ由来の項目)を隠す(Issue #7)。ただし入力欄(投稿欄等)では
// 貼り付け/コピー/切り取りに右クリックメニューを使いたいので、そこだけは残す。
window.addEventListener('contextmenu', (e) => {
  const tag = (e.target as HTMLElement | null)?.tagName
  if (tag !== 'TEXTAREA' && tag !== 'INPUT') e.preventDefault()
})

// Ctrl/Cmd+A の既定「全選択」は user-select:none を無視して文書全体(ヘッダーや
// ボタンラベルまで)を選択してしまう(Issue #67)。入力欄以外では発火させない。
window.addEventListener('keydown', (e) => {
  if (!(e.ctrlKey || e.metaKey) || e.key.toLowerCase() !== 'a') return
  const tag = (e.target as HTMLElement | null)?.tagName
  if (tag !== 'TEXTAREA' && tag !== 'INPUT') e.preventDefault()
})

// 右クリックの「検証」メニューを隠した代わりに、開発ビルド限定でF12からDevToolsを開けるようにする。
// Rust側 open_devtools コマンドもデバッグビルド限定(リリースビルドでは無害なno-op)。
if (import.meta.env.DEV) {
  window.addEventListener('keydown', (e) => {
    if (e.key === 'F12') void commands.openDevtools()
  })
}

// Android のネイティブが渡す、キーボード・セーフエリアの生の値を CSS px にして反映する口(Issue #425)。
// 埋め込み先(isFramed)では登録しない。アプリの起動を iframe の中で行わない方針と同じ。
if (!isFramed()) installNativeInsets()

// 言語が決まってから描画する(別の言語で一瞬表示されないように)。
async function start() {
  await refreshLocale()
  mount(App, { target: document.getElementById('app')! })
}

// iframe の中では起動しない。URL プレビューのプレイヤーがアプリ自身を読み込むと、boot() が
// 二重に走るため(Issue #613)。
if (!isFramed()) void start()
