/**
 * Real Chromium integration smoke test against the production bundle.
 * Run: npm run build && node scripts/ui-smoke.mjs
 * One-time browser setup: npx playwright install --with-deps chromium
 * Optional: UI_BASE_URL (existing server), UI_CHROMIUM_PATH, UI_ARTIFACTS_DIR.
 * No app-only testing hooks or simulated native filesystem actions are used.
 */
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { mkdir, readFile, writeFile } from 'node:fs/promises'
import { resolve } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { chromium } from 'playwright'

const artifacts = resolve(process.env.UI_ARTIFACTS_DIR || 'artifacts/ui')
const baseUrl = process.env.UI_BASE_URL || 'http://127.0.0.1:4173'
const workspaceKey = 'diff-ex.workspace.v1'
const ownServer = !process.env.UI_BASE_URL
const errors = []
const dialogMessages = []
const serverLog = []
const checks = []
let browser
let page
let server
let lastInputAttempt
await mkdir(artifacts, { recursive: true })

async function screenshot(name) {
  await page.screenshot({ path: resolve(artifacts, `${name}.png`), fullPage: true })
}
async function state() {
  return page.evaluate(key => JSON.parse(localStorage.getItem(key) || 'null'), workspaceKey)
}
async function activeSession() {
  const workspace = await state()
  return workspace?.sessions.find(session => session.id === workspace.activeId)
}
async function waitState(predicate, label) {
  const deadline = Date.now() + 15_000
  while (Date.now() < deadline) {
    const current = await state()
    if (predicate(current)) return current
    await delay(100)
  }
  throw new Error(`Timed out waiting for persisted state: ${label}`)
}
async function waitEnabled(locator) {
  await locator.waitFor({ state: 'visible' })
  const deadline = Date.now() + 15_000
  while (Date.now() < deadline) {
    if (await locator.isEnabled()) return
    await delay(100)
  }
  throw new Error('Comparison did not finish rendering its first mergeable hunk.')
}
const activeView = () => page.locator('.session-view:visible')
async function pasteText(text) {
  // Input.insertText is typed input to Monaco: multiline text can trigger
  // on-enter indentation and automatic closing brackets. A real clipboard
  // paste uses Monaco's paste path and must preserve the supplied document.
  await page.evaluate(value => navigator.clipboard.writeText(value), text)
  await page.keyboard.press('ControlOrMeta+V')
}
async function typeSource(side, text) {
  const pane = activeView().locator('.structure-editors .monaco-editor').nth(side === 'left' ? 0 : 1)
  await pane.locator('textarea.inputarea, .native-edit-context').first().focus()
  await page.keyboard.press('ControlOrMeta+A')
  lastInputAttempt = { side, method: 'clipboard-paste', expected: text }
  await pasteText(text)
  await waitState(w => w?.sessions.find(s => s.id === w.activeId)?.[side].content === text, `pasted ${side} source`)
}
async function openSettings() {
  await page.getByRole('button', { name: 'Settings', exact: true }).click()
  return page.getByRole('dialog', { name: 'Settings', exact: true })
}

try {
  if (ownServer) {
    server = spawn(process.execPath, ['node_modules/vite/bin/vite.js', 'preview', '--host', '127.0.0.1', '--port', '4173', '--strictPort'], { stdio: ['ignore', 'pipe', 'pipe'] })
    server.stdout.on('data', data => serverLog.push(data.toString()))
    server.stderr.on('data', data => serverLog.push(data.toString()))
    server.on('error', cause => serverLog.push(String(cause)))
  }
  let serving = false
  for (let attempt = 0; attempt < 100; attempt++) {
    try { if ((await fetch(baseUrl)).ok) { serving = true; break } } catch {}
    if (server && server.exitCode !== null) throw new Error(`Preview server exited: ${serverLog.join('')}`)
    await delay(100)
  }
  assert.ok(serving, `Preview unavailable at ${baseUrl}`)
  browser = await chromium.launch({
    headless: true,
    ...(process.env.UI_CHROMIUM_PATH ? { executablePath: process.env.UI_CHROMIUM_PATH } : {}),
  })
  const context = await browser.newContext({ viewport: { width: 1440, height: 1000 }, locale: 'en-US', acceptDownloads: true })
  await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: new URL(baseUrl).origin })
  page = await context.newPage()
  page.on('pageerror', cause => errors.push(cause.message))
  page.on('dialog', async dialog => {
    dialogMessages.push(dialog.message())
    try { await dialog.accept() } catch (cause) { errors.push('Dialog acceptance failed: '+String(cause)) }
  })
  await page.goto(baseUrl, { waitUntil: 'networkidle' })
  await page.getByRole('button', { name: 'Open example', exact: true }).waitFor()
  assert.equal(await page.locator('.comparison-card').count(), 14, 'Keep all existing workspaces on the overview.')
  assert.equal(await page.locator('.comparison-nav .nav-item').count(), 14, 'Keep all workspaces reachable from the navigation.')
  await page.setViewportSize({width: 860, height: 580})
  assert.equal(await page.locator('.sidebar-footer').evaluate(el => { const r = el.getBoundingClientRect(); return r.top >= 0 && r.bottom <= innerHeight }), true, 'Sidebar footer remains within the viewport at compact height.')
  await page.locator('.comparison-nav').getByRole('button', {name: 'Large text compare', exact: true}).scrollIntoViewIfNeeded()
  assert.equal(await page.locator('.comparison-nav').getByRole('button', {name: 'Large text compare', exact: true}).isVisible(), true)
  await page.setViewportSize({width: 1440, height: 1000})
  assert.equal(await page.title(), 'EX Diff', 'The browser title uses the renamed product.')
  assert.equal((await page.locator('.brand > span').first().innerText()).trim(), 'EX Diff')
  await screenshot('01-overview')

  // Real Monaco worker + merge/undo + persistence: no direct model mutation.
  await page.getByRole('button', { name: 'Open example', exact: true }).click()
  const mergeRight = page.getByRole('button', { name: 'To right', exact: true })
  await waitEnabled(mergeRight)
  const initial = await waitState(w => w?.sessions.length === 1, 'example session')
  const example = initial.sessions[0]
  await mergeRight.click()
  await waitState(w => w?.sessions[0].right.content !== example.right.content, 'hunk merge')
  assert.equal((await activeSession()).left.content, example.left.content, 'Merging right must leave the source unchanged.')
  // Switching tabs must retain this model's undo stack.
  await page.getByRole('button', { name: 'New text comparison', exact: true }).click()
  await waitState(w => w?.sessions.length === 2 && w.activeId !== example.id, 'new scratch tab')
  await page.locator('.comparison-tab .tab-select').filter({ hasText: example.title }).click()
  await waitState(w => w?.activeId === example.id, 'return to original tab')
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await waitState(w => w?.sessions.find(s => s.id === example.id)?.right.content === example.right.content, 'undo after tab switch restores exact original content')
  await page.locator('.comparison-tab').nth(1).getByRole('button', { name: 'Close tab', exact: true }).click()
  await waitState(w => w?.sessions.length === 1 && w.activeId === example.id, 'scratch tab closed')
  await page.getByRole('button', { name: 'Next difference', exact: true }).click()
  await screenshot('02-text-comparison')
  checks.push('Monaco renders; hunk merge changes only target; switching tabs retains undo and restores exact text.')

  // A metadata-only change must show dirty state and become clean after export.
  const rightHeader = activeView().locator('.file-header.right')
  await rightHeader.locator('.file-menu summary').click()
  await rightHeader.getByLabel('Write BOM', { exact: true }).check()
  await waitState(w => w?.sessions[0].right.bom === true, 'BOM metadata edit')
  await rightHeader.locator('.dirty-dot').waitFor()
  await page.locator('.comparison-tab.active .dirty-dot').waitFor()
  await rightHeader.locator('.file-menu summary').click()
  let downloading = page.waitForEvent('download')
  await activeView().getByRole('button', { name: 'Save right file', exact: true }).click()
  let download = await downloading
  await download.saveAs(resolve(artifacts, 'exported-bom.txt'))
  const bomBytes = await readFile(resolve(artifacts, 'exported-bom.txt'))
  assert.equal(bomBytes.subarray(0, 3).toString('hex'), 'efbbbf')
  assert.equal(bomBytes.subarray(3).toString('utf8'), example.right.content)
  await waitState(w => w?.sessions[0].savedRightMetadata === JSON.stringify(['utf-8', true, 'lf']), 'saved metadata baseline')
  assert.equal(await rightHeader.locator('.dirty-dot').count(), 0)
  assert.equal(await page.locator('.comparison-tab.active .dirty-dot').count(), 0)

  // File import with mixed EOL requires an explicit output convention.
  await page.getByRole('button', { name: 'New text comparison', exact: true }).click()
  await waitState(w => w?.sessions.length === 2 && w.activeId !== example.id, 'mixed-EOL scratch tab')
  const picking = page.waitForEvent('filechooser')
  await activeView().getByRole('button', { name: 'Open right file', exact: true }).click()
  await (await picking).setFiles({ name: 'mixed.txt', mimeType: 'text/plain', buffer: Buffer.from('alpha\r\nbeta\ngamma\r') })
  await waitState(w => w?.sessions.find(s => s.id === w.activeId)?.right.lineEnding === 'mixed', 'mixed-EOL import')
  await activeView().getByRole('button', { name: 'Save right file', exact: true }).click()
  await page.getByRole('status').filter({ hasText: 'This file has mixed line endings' }).waitFor()
  const mixedHeader = activeView().locator('.file-header.right')
  await mixedHeader.locator('.file-menu summary').click()
  await mixedHeader.getByLabel('Save line endings', { exact: true }).selectOption('lf')
  await mixedHeader.locator('.file-menu summary').click()
  downloading = page.waitForEvent('download')
  await activeView().getByRole('button', { name: 'Save right file', exact: true }).click()
  download = await downloading
  await download.saveAs(resolve(artifacts, 'exported-lf.txt'))
  assert.equal(await readFile(resolve(artifacts, 'exported-lf.txt'), 'utf8'), 'alpha\nbeta\ngamma\n')
  await waitState(w => w?.sessions.find(s => s.id === w.activeId)?.savedRightMetadata === JSON.stringify(['utf-8', false, 'lf']), 'mixed-EOL saved baseline')
  assert.equal(await mixedHeader.locator('.dirty-dot').count(), 0)
  await page.locator('.comparison-tab.active').getByRole('button', { name: 'Close tab', exact: true }).click()
  await waitState(w => w?.sessions.length === 1 && w.activeId === example.id, 'mixed-EOL scratch tab closed')
  checks.push('Metadata-only edits set dirty badges; BOM and selected line endings export correctly and reset saved baselines; mixed EOL requires a choice.')

  // Comparison rules and a named snapshot must survive a reload.
  await page.getByRole('button', { name: 'Rules', exact: true }).click()
  await page.getByLabel('Ignore case', { exact: true }).check()
  await page.getByRole('button', { name: 'Rules', exact: true }).click()
  await page.getByRole('button', { name: 'Save session', exact: true }).click()
  const named = page.locator('.name-modal')
  await named.getByLabel('Session name', { exact: true }).fill('Configuration review')
  await named.getByRole('button', { name: 'Save session', exact: true }).click()
  await waitState(w => w?.savedSessions.some(s => s.name === 'Configuration review' && s.session.textOptions.ignoreCase), 'named session with rules')
  await page.reload({ waitUntil: 'networkidle' })
  await waitEnabled(page.getByRole('button', { name: 'To right', exact: true }))
  assert.equal((await activeSession()).right.content, example.right.content)
  await page.locator('.saved-session').getByRole('button', { name: 'Configuration review', exact: true }).click()
  const restored = await waitState(w => w?.sessions.length === 2, 'saved snapshot restore into its own tab')
  assert.equal(restored.sessions[1].textOptions.ignoreCase, true)
  assert.notEqual(restored.sessions[0].id, restored.sessions[1].id)
  checks.push('Workspace reload restores documents and rules; a saved snapshot opens with a new session identity.')

  // Persisted theme/language settings and compact-window layout.
  let settings = await openSettings()
  await settings.getByRole('button', { name: 'Soft light', exact: true }).click()
  await settings.getByLabel('Language', { exact: false }).selectOption('zh-CN')
  await page.getByRole('button', { name: '完成', exact: true }).click()
  await waitState(w => w?.preferences.theme === 'light' && w.preferences.locale === 'zh-CN', 'theme and locale')
  await page.reload({ waitUntil: 'networkidle' })
  await page.getByRole('button', { name: '合并到右侧', exact: true }).waitFor()
  assert.equal(await page.locator('html').getAttribute('data-theme'), 'light')
  assert.equal(await page.locator('html').getAttribute('lang'), 'zh-CN')
  await page.setViewportSize({ width: 1100, height: 760 })
  await screenshot('03-light-chinese')
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth + 1), false, 'Workspace should not create a horizontal page scrollbar.')
  await page.getByRole('button', { name: '设置', exact: true }).click()
  await page.locator('#language-setting').selectOption('en')
  await page.getByRole('dialog', { name: 'Settings', exact: true }).getByRole('button', { name: 'Midnight', exact: true }).click()
  await page.getByRole('button', { name: 'Done', exact: true }).click()
  await page.setViewportSize({ width: 1440, height: 1000 })
  checks.push('Theme and Chinese locale persist across reload; compact viewport has no page overflow.')

  // Ignore selected line prefixes in a real editable comparison.
  await page.locator('.comparison-tab .tab-select').first().click()
  await activeView().locator('.text-workspace').waitFor()
  await page.getByRole('button', { name: 'Rules', exact: true }).click()
  const prefix = activeView().getByLabel('Ignore line prefixes', { exact: true })
  await prefix.fill('//')
  await prefix.blur()
  await waitState(w => w?.sessions.find(s => s.id === w.activeId)?.textOptions.ignoreLinePrefixes?.[0] === '//', 'prefix rule persisted')
  assert.equal(await activeView().getByLabel('Ignore lines matching regex', { exact: true }).isDisabled(), true, 'regex uses native engine only')
  await prefix.fill('')
  await prefix.blur()
  await page.getByRole('button', { name: 'Rules', exact: true }).click()
  checks.push('Line-prefix filter is editable and persisted; browser does not claim native regex support.')

  // Real editor input -> semantic equality, accurate errors, then recovery.
  await page.locator('.sidebar').getByRole('button', { name: 'Structured compare', exact: true }).click()
  await activeView().locator('.structure-editors .monaco-editor').first().waitFor()
  await activeView().getByText('Open or paste two documents to compare.', { exact: true }).waitFor()
  assert.equal(await activeView().locator('.parse-error').count(), 0, 'A new empty comparison should show the start state.')
  const leftJson = '{\n  "name": "EX Diff",\n  "version": 1,\n  "enabled": true,\n  "features": ["text", "folders"]\n}'
  const reorderedJson = '{"features":["text","folders"],"enabled":true,"version":1,"name":"EX Diff"}'
  await typeSource('left', leftJson)
  await typeSource('right', reorderedJson)
  await page.getByText('Structurally equal', { exact: true }).waitFor()
  await typeSource('right', '{"name":"EX Diff","version":"1","features":["text","folders","json"],"new":null}')
  await activeView().locator('.change-row').first().waitFor()
  await activeView().locator('.kind-pill.typeChanged').first().waitFor()
  await activeView().locator('.change-row').first().click()
  await activeView().locator('.change-detail').waitFor()
  await screenshot('04-structured-comparison')
  await page.getByRole('button', { name: 'Canonical JSON', exact: true }).click()
  // The canonical view is read-only and does not change either persisted source.
  const canonicalState = await activeSession()
  const canonicalInput = activeView().locator('.structure-editors .monaco-editor').first().locator('textarea.inputarea, .native-edit-context').first()
  const renderedCanonical = activeView().locator('.structure-editors .monaco-editor').first().locator('.view-lines')
  await renderedCanonical.locator('.view-line').filter({ hasText: '"enabled"' }).first().waitFor({ state: 'visible' })
  const canonicalText = await renderedCanonical.textContent()
  assert.ok(canonicalText?.includes('"enabled"'), 'Canonical JSON must finish rendering before testing read-only behavior.')
  await canonicalInput.focus()
  await page.keyboard.press('ControlOrMeta+A')
  await pasteText('SHOULD_NOT_EDIT_CANONICAL')
  assert.equal(await renderedCanonical.textContent(), canonicalText, 'Canonical content must reject pasted edits.')
  await page.keyboard.insertText('x')
  assert.equal(await renderedCanonical.textContent(), canonicalText, 'Canonical content must reject ordinary typing.')
  await page.getByRole('button', { name: 'Original', exact: true }).click()
  assert.equal((await activeSession()).left.content, canonicalState.left.content)
  assert.equal((await activeSession()).right.content, canonicalState.right.content)
  await typeSource('right', '{"broken":')
  await page.getByRole('alert').filter({ hasText: 'Cannot compare this document' }).waitFor()
  await screenshot('05-parse-error')
  await typeSource('right', reorderedJson)
  await page.getByText('Structurally equal', { exact: true }).waitFor()
  assert.equal(await activeView().locator('.parse-error').count(), 0)
  checks.push('JSON ignores object order, detects type changes, keeps canonical output read-only, and recovers after parse errors.')
  // Apply a selected JSON member without touching another large integer.
  await typeSource('left', '{"n":900719925474099312345,"keep":1}')
  await typeSource('right', '{"n":0,"keep":2}')
  const nChange = activeView().locator('.change-row').filter({ has: page.locator('.change-path', { hasText: /^\/n$/ }) })
  await nChange.waitFor()
  await nChange.click()
  await activeView().getByRole('button', { name: 'To right', exact: true }).click()
  await waitState(w => w?.sessions.find(s => s.id === w.activeId)?.right.content === '{"n":900719925474099312345,"keep":2}', 'lossless selected node merge')
  await activeView().getByRole('button', { name: 'Undo', exact: true }).click()
  await waitState(w => w?.sessions.find(s => s.id === w.activeId)?.right.content === '{"n":0,"keep":2}', 'undo selected node merge')
  checks.push('Selected JSON node merge preserves large numbers, unrelated values and undo.')


  // Switch all locales through the actual settings UI. Verify a real localized
  // control, selected preference and document language without reloading editors.
  const localeCases = [
    ['en','Settings'], ['zh-CN','设置'], ['zh-TW','設定'], ['ja','設定'],
    ['ko','설정'], ['de','Einstellungen'], ['fr','Paramètres'], ['es','Configuración'],
    ['pt-BR','Configurações'], ['ru','Настройки'], ['ms','Tetapan'], ['id','Pengaturan'],
  ]
  await page.locator('.comparison-tab .tab-select').first().click()
  await activeView().locator('.text-workspace').waitFor()
  await waitState(w => w?.activeId === w?.sessions[0]?.id, 'return to text comparison before switching locales')
  const editorSnapshot = await activeSession()
  await page.locator('.header-actions button').last().click()
  const languageSelect = page.locator('#language-setting')
  assert.equal(await languageSelect.locator('option').count(), 13, '12 languages plus system language')
  for (const [locale, settingsLabel] of localeCases) {
    await languageSelect.selectOption(locale)
    await page.locator('html[lang="'+locale+'"]').waitFor()
    await page.getByRole('dialog', { name: settingsLabel, exact: true }).waitFor()
    await waitState(w => w?.preferences.locale === locale, 'language '+locale)
  }
  await page.locator('.settings-modal footer button').click()
  await page.reload({ waitUntil: 'networkidle' })
  await page.getByRole('button', { name: 'Pengaturan', exact: true }).waitFor()
  assert.equal((await activeSession()).left.content, editorSnapshot.left.content)
  assert.equal((await activeSession()).right.content, editorSnapshot.right.content)
  await page.getByRole('button', { name: 'Pengaturan', exact: true }).click()
  await page.locator('#language-setting').selectOption('en')
  await page.locator('.settings-modal footer button').click()
  // Verify each selected theme changes the actual UI surface and editor.
  const themeCases = [
    ['black','rgb(0, 0, 0)'], ['gray','rgb(42, 44, 48)'],
    ['white','rgb(255, 255, 255)'], ['light','rgb(250, 248, 243)'],
    ['dark','rgb(21, 27, 37)'],
  ]
  for (const [theme, expectedEditor] of themeCases) {
    await page.getByRole('button', { name: 'Settings', exact: true }).click()
    await page.locator('[data-theme-option="'+theme+'"]').click()
    await page.locator('.settings-modal footer button').click()
    await page.locator('html[data-theme="'+theme+'"]').waitFor()
    await waitState(w => w?.preferences.theme === theme, 'theme '+theme)
    const actual = await activeView().locator('.monaco-editor-background').first().evaluate(el => getComputedStyle(el).backgroundColor)
    assert.equal(actual, expectedEditor, 'editor color for '+theme)
    await screenshot('theme-'+theme)
  }
  checks.push('All 12 interface languages switch and persist, and all five themes apply to the Monaco editor without losing documents.')


  // Open real files in each new comparison workspace, not direct state injection.
  const assetInput = side => activeView().locator('[data-asset-side="'+side+'"]')
  const file = (name, mimeType, data) => ({ name, mimeType, buffer: Buffer.from(data) })
  const selectAsset = async (side, fixture) => assetInput(side).setInputFiles(fixture)

  await page.locator('.sidebar').getByRole('button',{name:'Binary compare',exact:true}).click()
  await activeView().locator('.binary-workspace').waitFor()
  const binaryLeft=Buffer.alloc(1200,65),binaryRight=Buffer.alloc(1201,65)
  binaryRight[2]=90;binaryRight[700]=91
  await selectAsset('left',file('left.bin','application/octet-stream',binaryLeft))
  await selectAsset('right',file('right.bin','application/octet-stream',binaryRight))
  await activeView().locator('.hex-row .changed').first().waitFor()
  await activeView().getByRole('button',{name:'Scan whole file',exact:true}).click()
  await activeView().locator('.binary-summary').filter({hasText:'Total byte differences: 3'}).waitFor()
  await activeView().getByRole('button',{name:/Last difference/}).click()
  await waitState(w=>w?.sessions.find(s=>s.id===w.activeId)?.assetSettings?.binaryOffset===1024,'binary jump to final page')
  await activeView().locator('.hex-address').filter({hasText:'00000400'}).waitFor()
  await screenshot('06-binary-comparison')
  checks.push('Binary file picker, streaming byte scan, exact tail difference counts and offset navigation.')

  await page.locator('.sidebar').getByRole('button',{name:'Image compare',exact:true}).click()
  await activeView().locator('.image-workspace').waitFor()
  async function pngFixture(name,changed){
    const data=await page.evaluate(changed=>{
      const canvas=document.createElement('canvas');canvas.width=16;canvas.height=16
      const ctx=canvas.getContext('2d');ctx.fillStyle='#102030';ctx.fillRect(0,0,16,16)
      if(changed){ctx.fillStyle='#ff2030';ctx.fillRect(0,0,4,4)}
      return canvas.toDataURL('image/png').split(',')[1]
    },changed)
    return file(name,'image/png',Buffer.from(data,'base64'))
  }
  await selectAsset('left',await pngFixture('left.png',false))
  await selectAsset('right',await pngFixture('right.png',true))
  await activeView().locator('.asset-status').filter({hasText:'Pixel differences: 16'}).waitFor()
  for(const mode of ['Overlay','Split view','Heatmap']){
    await activeView().getByRole('button',{name:mode,exact:true}).click()
    await activeView().locator('.image-single canvas').waitFor()
  }
  await screenshot('07-image-heatmap')
  await activeView().getByLabel('Tolerance',{exact:true}).press('End')
  await activeView().locator('.asset-status').filter({hasText:'Equal under current rules'}).waitFor()
  checks.push('Real PNG decoding, exact pixel differences, overlay/split/heatmap and channel tolerance.')

  await page.locator('.sidebar').getByRole('button',{name:'Table compare',exact:true}).click()
  await activeView().locator('.table-workspace').waitFor()
  await selectAsset('left',file('left.csv','text/csv','id,name,n\n1,a,7\n2,b,8\n3,c,9'))
  await selectAsset('right',file('right.csv','text/csv','name,id,n\nb,2,10\na,1,7\nd,4,11'))
  await activeView().locator('.table-summary').waitFor()
  await activeView().getByLabel('Align columns',{exact:true}).selectOption('header')
  await activeView().getByLabel('Match rows',{exact:true}).selectOption('key')
  await activeView().getByLabel('Key column',{exact:true}).selectOption('header:id')
  await activeView().locator('.table-summary').filter({hasText:'Cell differences: 7'}).waitFor()
  assert.equal(await activeView().locator('.sheet-grid tbody tr').count(),3)
  await activeView().locator('.sheet-grid .cell-changed').first().click()
  await activeView().locator('.cell-detail').waitFor()
  await screenshot('08-table-comparison')
  await selectAsset('right',file('duplicate.csv','text/csv','name,id,n\nb,2,10\na,2,7'))
  await activeView().getByRole('alert').filter({hasText:'Duplicate key'}).waitFor()
  checks.push('CSV file picker, header and primary-key matching, cell detail inspection and duplicate key refusal.')

  // Browser file handles are intentionally not persisted. Restoring a session
  // shows the saved reference, but requires reselecting the local file.
  await waitState(w=>w?.sessions.find(s=>s.id===w.activeId)?.assetSources?.right?.name==='duplicate.csv','asset file descriptors persisted')
  await page.reload({waitUntil:'networkidle'})
  await activeView().locator('.asset-source-name').filter({hasText:'Open this file again to restore the comparison.'}).first().waitFor()
  checks.push('Browser asset session restoration requires explicit file reselection rather than fake file contents.')


  // Three-way merge uses the real workspace inputs and resolution controls.
  await page.locator('.sidebar').getByRole('button',{name:'Three-way merge',exact:true}).click()
  await activeView().locator('.merge-workspace').waitFor()
  const baseSource='header\nvalue\nmid\nend\n'
  const leftSource='header\nL\nmid\nend\n'
  const rightSource='header\nR\nmid\nEND\n'
  for(const [side,content] of [['base',baseSource],['left',leftSource],['right',rightSource]]){
    await activeView().locator('[data-merge-source="'+side+'"]').fill(content)
  }
  await activeView().getByRole('button',{name:'Generate merge',exact:true}).click()
  await activeView().locator('.merge-workspace').getByText('Unresolved conflicts: 1 / 1',{exact:true}).waitFor()
  assert.equal(await activeView().getByRole('button',{name:'Save file',exact:true}).isDisabled(),true)
  await screenshot('09-three-way-conflict')
  await activeView().getByRole('button',{name:'Use left',exact:true}).click()
  const mergeResult=activeView().getByLabel('Merge result',{exact:true})
  await mergeResult.waitFor()
  assert.equal(await mergeResult.inputValue(),'header\nL\nmid\nEND\n')
  await activeView().getByRole('button',{name:'Reset resolution',exact:true}).click()
  assert.equal(await activeView().getByRole('button',{name:'Save file',exact:true}).isDisabled(),true)
  await activeView().getByRole('button',{name:'Manual resolution',exact:true}).click()
  await activeView().getByLabel('Manual resolution',{exact:true}).fill('custom\n')
  await activeView().getByRole('button',{name:'Apply resolution',exact:true}).click()
  await mergeResult.waitFor()
  assert.equal(await mergeResult.inputValue(),'header\ncustom\nmid\nEND\n')
  await mergeResult.fill('header\ncustom\nmid\nEND\nmanual tail\n')
  await waitState(w=>w?.sessions.find(s=>s.id===w.activeId)?.merge?.output?.content==='header\ncustom\nmid\nEND\nmanual tail\n','merge result persisted')
  await page.reload({waitUntil:'networkidle'})
  await activeView().locator('.merge-workspace').waitFor()
  await activeView().getByLabel('Merge result',{exact:true}).waitFor()
  assert.equal(await activeView().getByLabel('Merge result',{exact:true}).inputValue(),'header\ncustom\nmid\nEND\nmanual tail\n')
  assert.equal(await activeView().locator('[data-merge-source="base"]').inputValue(),baseSource)
  assert.equal(await activeView().locator('[data-merge-source="left"]').inputValue(),leftSource)
  assert.equal(await activeView().locator('[data-merge-source="right"]').inputValue(),rightSource)
  const mergedDownload=page.waitForEvent('download')
  await activeView().getByRole('button',{name:'Save file',exact:true}).click()
  const outputDownload=await mergedDownload
  assert.equal(outputDownload.suggestedFilename(),'merged.txt')
  assert.equal(await readFile(await outputDownload.path(),'utf8'),'header\ncustom\nmid\nEND\nmanual tail\n')
  await screenshot('10-three-way-result')
  await activeView().locator('[data-merge-source="left"]').fill('changed after merge\n')
  await activeView().getByText('The previous result is retained until you regenerate.',{exact:true}).waitFor()
  assert.equal(await activeView().getByRole('button',{name:'Save file',exact:true}).isDisabled(),true)
  checks.push('Three-way workspace handles independent edits, explicit conflicts, reset/manual choices, persisted editable result, safe export and stale input invalidation.')

  // Archive decoding uses native Rust, so browser preview must never fake an
  // archive result. Native archive tests exercise actual ZIP/TAR/GZIP/7Z.
  await page.locator('.sidebar').getByRole('button',{name:'Archive compare',exact:true}).click()
  await activeView().locator('.archive-workspace').waitFor()
  await activeView().getByText('Archive comparison requires the desktop app.',{exact:true}).waitFor()
  assert.equal(await activeView().getByRole('button',{name:'Compare archives',exact:true}).isDisabled(),true)
  await screenshot('11-archive-preview')
  checks.push('Archive workspace declares the native-only boundary and refuses unsupported browser comparison.')


  // Native-only boundaries and actual connection configuration controls.
  await page.locator('.sidebar').getByRole('button',{name:'Git compare',exact:true}).click()
  await activeView().locator('.git-workspace').waitFor()
  await activeView().locator('[data-git-repo="left"]').fill('/test/repo')
  await activeView().locator('[data-git-repo="right"]').fill('/test/repo')
  await activeView().locator('[data-git-revision="right"]').fill('refs/heads/feature')
  assert.equal(await activeView().getByRole('button',{name:'Compare versions',exact:true}).isDisabled(),true)
  await waitState(w=>w?.sessions.find(s=>s.id===w.activeId)?.gitSources?.right?.revision==='refs/heads/feature','Git selectors persist')
  await screenshot('12-git-preview')
  await page.locator('.sidebar').getByRole('button',{name:'Remote compare',exact:true}).click()
  await activeView().locator('.remote-workspace').waitFor()
  await activeView().locator('[data-connection-name="right"]').fill('Test connection')
  await activeView().locator('[data-ssh-host="right"]').fill('example.invalid')
  await activeView().locator('label').filter({hasText:'Username'}).locator('input').fill('reader')
  await activeView().locator('label').filter({hasText:'Authentication'}).locator('select').selectOption('password')
  await activeView().locator('[data-ssh-secret="right"]').fill('synthetic-secret-not-persisted')
  await activeView().getByRole('button',{name:'Save connection',exact:true}).click()
  await waitState(w=>w?.preferences.remoteProfiles?.some(p=>p.name==='Test connection'),'saved SSH profile')
  assert.ok(!JSON.stringify(await state()).includes('synthetic-secret-not-persisted'),'SSH passwords are not persisted')
  assert.equal(await activeView().getByRole('button',{name:'Compare sources',exact:true}).isDisabled(),true)
  await screenshot('13-remote-preview')
  await page.setViewportSize({width: 920, height: 600})
  const remotePanel = activeView().locator('.remote-workspace')
  assert.equal(await remotePanel.evaluate(el => Math.abs(el.getBoundingClientRect().height - el.parentElement.getBoundingClientRect().height) <= 2), true, 'Remote workspace fills its tab.')
  await remotePanel.locator('[data-remote-path="right"]').scrollIntoViewIfNeeded()
  assert.equal(await remotePanel.locator('[data-remote-path="right"]').evaluate(el => {const r=el.getBoundingClientRect();return r.bottom <= el.closest('.version-source').getBoundingClientRect().bottom+1}),true,'Remote path is reachable in compact source panel.')
  assert.equal(await remotePanel.getByRole('button',{name:'Compare sources',exact:true}).evaluate(el=>{const r=el.getBoundingClientRect();return r.bottom<=innerHeight-20}),true,'Compare toolbar stays on screen.')
  await screenshot('19-remote-compact')
  await page.setViewportSize({width:1440,height:1000})
  await page.reload({waitUntil:'networkidle'})
  await activeView().locator('.remote-workspace').waitFor()
  assert.equal(await activeView().locator('[data-ssh-secret="right"]').inputValue(),'')
  await page.locator('.sidebar').getByRole('button',{name:'Document compare',exact:true}).click()
  await activeView().locator('.document-workspace').waitFor()
  await activeView().getByText('Document comparison requires the desktop app.',{exact:true}).waitFor()
  assert.equal(await activeView().getByRole('button',{name:'Compare documents',exact:true}).isDisabled(),true)
  await screenshot('14-document-preview')
  checks.push('Git/SFTP/document selectors, reusable SSH profiles, nonpersistent passwords and native-only boundaries.')


  await page.locator('.sidebar').getByRole('button',{name:'Database compare',exact:true}).click()
  await activeView().locator('.database-workspace').waitFor()
  await activeView().locator('[data-db-file="left"]').fill('/test/a.db')
  await activeView().locator('[data-db-relation="left"]').fill('items')
  await activeView().locator('[data-db-engine="right"]').selectOption('mysql')
  await activeView().locator('[data-db-name="right"]').fill('Example DB')
  await activeView().locator('[data-db-database="right"]').fill('fixture')
  await activeView().locator('[data-db-secret="right"]').fill('fixture-secret-only')
  await activeView().getByRole('button',{name:'Save connection',exact:true}).last().click()
  await waitState(w=>w?.preferences.dbProfiles?.some(p=>p.name==='Example DB'),'saved database profile')
  assert.ok(!JSON.stringify(await state()).includes('fixture-secret-only'),'DB password is not persisted')
  assert.equal(await activeView().getByRole('button',{name:'Compare databases',exact:true}).isDisabled(),true)
  await screenshot('15-database-preview')
  await page.setViewportSize({width:920,height:600})
  const databasePanel=activeView().locator('.database-workspace')
  assert.equal(await databasePanel.evaluate(el=>Math.abs(el.getBoundingClientRect().height-el.parentElement.getBoundingClientRect().height)<=2),true,'Database workspace fills its tab.')
  await databasePanel.locator('[data-db-relation="right"]').scrollIntoViewIfNeeded()
  assert.equal(await databasePanel.locator('[data-db-relation="right"]').evaluate(el=>{const r=el.getBoundingClientRect();return r.bottom<=el.closest('.version-source').getBoundingClientRect().bottom+1}),true,'Database relation input is reachable.')
  assert.equal(await databasePanel.getByRole('button',{name:'Compare databases',exact:true}).evaluate(el=>{const r=el.getBoundingClientRect();return r.bottom<=innerHeight-20}),true,'Database compare toolbar stays on screen.')
  await screenshot('20-database-compact')
  await page.setViewportSize({width:1440,height:1000})
  await page.reload({waitUntil:'networkidle'})
  await activeView().locator('.database-workspace').waitFor()
  assert.equal(await activeView().locator('[data-db-secret="right"]').inputValue(),'')
  await page.locator('.sidebar').getByRole('button',{name:'Batch comparison',exact:true}).click()
  await activeView().locator('.batch-workspace').waitFor()
  await activeView().getByRole('button',{name:'Add task',exact:true}).click()
  await activeView().locator('[data-batch-path="left"]').fill('/tmp/a.txt')
  await activeView().locator('[data-batch-path="right"]').fill('/tmp/b.txt')
  await waitState(w=>w?.sessions.find(s=>s.id===w.activeId)?.batchItems?.[0]?.right==='/tmp/b.txt','batch task persisted')
  assert.equal(await activeView().getByRole('button',{name:'Run batch',exact:true}).isDisabled(),true)
  const manifestDownload=page.waitForEvent('download')
  await activeView().getByRole('button',{name:'Export manifest',exact:true}).click()
  const manifestFile=await manifestDownload
  const manifest=JSON.parse(await readFile(await manifestFile.path(),'utf8'))
  assert.equal(manifestFile.suggestedFilename(),'diff-ex-batch.diffexbatch')
  assert.equal(manifest.version,1)
  assert.equal(manifest.tasks[0].left,'/tmp/a.txt')
  assert.equal(manifest.tasks[0].right,'/tmp/b.txt')
  await screenshot('16-batch-preview')
  checks.push('Database profiles, transient passwords, native-only boundary and reusable batch manifest export.')


  // Import a real batch manifest through the file input. No task runs merely
  // because the manifest is opened.
  const manifestChooser=page.waitForEvent('filechooser')
  await activeView().getByRole('button',{name:'Import manifest',exact:true}).click()
  const chooser=await manifestChooser
  const dialogsBeforeImport = dialogMessages.length
  await chooser.setFiles({name:'import.diffexbatch',mimeType:'application/json',buffer:Buffer.from(JSON.stringify({version:1,tasks:[{id:'imported',kind:'git',left:'/tmp/repo',right:'/tmp/repo',leftRevision:'HEAD',rightRevision:'WORKTREE'}]}))})
  const imported = await waitState(w=>w?.sessions.find(s=>s.id===w.activeId)?.batchItems?.[0]?.id==='imported','imported batch')
  assert.equal(dialogMessages.length,dialogsBeforeImport+1,'Replacing a batch must request one explicit confirmation.')
  assert.equal(dialogMessages.at(-1),'Replace the current batch tasks?')
  const importedTask=imported.sessions.find(s=>s.id===imported.activeId).batchItems[0]
  assert.equal(importedTask.leftRevision,'HEAD')
  assert.equal(importedTask.rightRevision,'WORKTREE')
  assert.equal(await activeView().getByRole('button',{name:'Run batch',exact:true}).isDisabled(),true)
  checks.push('Dedicated manifest extension and explicit import preserve Git options without executing tasks.')


  // A detached table draft is a real editable result, not a simulated native
  // write. Use a real browser file selection, merge by named columns, export
  // and restore the result after the original File objects are gone.
  await page.locator('.sidebar').getByRole('button',{name:'Table compare',exact:true}).click()
  await activeView().locator('.table-workspace').waitFor()
  await selectAsset('left',file('source.csv','text/csv','id,name,n\r\n1,a,7\r\n2,b,8'))
  await selectAsset('right',file('other.csv','text/csv','name,id,n\r\nb,2,10\r\na,1,7\r\nd,4,11'))
  await activeView().getByLabel('Align columns',{exact:true}).selectOption('header')
  await activeView().getByLabel('Match rows',{exact:true}).selectOption('key')
  await activeView().getByLabel('Key column',{exact:true}).selectOption('header:id')
  await activeView().getByRole('button',{name:'Edit copy',exact:true}).click()
  await waitState(w=>!!w?.sessions.find(s=>s.id===w.activeId)?.assetSettings?.tableDraft,'table draft')
  const row2=activeView().locator('.sheet-grid tbody tr').filter({has:page.locator('.row-ids strong').filter({hasText:/^2$/})})
  await row2.locator('td').first().click()
  await activeView().getByRole('button',{name:'Copy opposite row',exact:true}).click()
  await waitState(w=>w?.sessions.find(s=>s.id===w.activeId)?.assetSettings?.tableDraft?.sheet.rows[2][2].value==='10','merged row')
  await activeView().getByRole('button',{name:'Undo',exact:true}).click()
  await waitState(w=>w?.sessions.find(s=>s.id===w.activeId)?.assetSettings?.tableDraft?.sheet.rows[2][2].value==='8','undo table row')
  await activeView().getByRole('button',{name:'Redo',exact:true}).click()
  await waitState(w=>w?.sessions.find(s=>s.id===w.activeId)?.assetSettings?.tableDraft?.sheet.rows[2][2].value==='10','redo table row')
  await activeView().locator('.table-edit-fields input[type=number]').nth(0).fill('2')
  await activeView().locator('.table-edit-fields input[type=number]').nth(1).fill('2')
  const tableValue=activeView().getByRole('textbox',{name:'Cell value',exact:true})
  await tableValue.fill('edited,"value"')
  assert.equal(await tableValue.inputValue(),'edited,"value"','coordinate input must not prepend the old cell value')
  await activeView().getByRole('button',{name:'Apply edit',exact:true}).click()
  await waitState(w=>w?.sessions.find(s=>s.id===w.activeId)?.assetSettings?.tableDraft?.sheet.rows[1][1].value==='edited,"value"','edited table cell')
  await screenshot('17-table-edit')
  await page.reload({waitUntil:'networkidle'})
  await activeView().locator('.table-workspace').waitFor()
  await activeView().locator('.draft-preview').getByText('edited,"value"',{exact:true}).waitFor()
  const tableDownload=page.waitForEvent('download')
  await activeView().getByRole('button',{name:'Export new file',exact:true}).click()
  const tableFile=await tableDownload
  assert.equal(tableFile.suggestedFilename(),'source-edited.csv')
  assert.equal(await readFile(await tableFile.path(),'utf8'),'id,name,n\r\n1,"edited,""value""",7\r\n2,b,10\r\n')
  await waitState(w=>w?.sessions.find(s=>s.id===w.activeId)?.assetSettings?.tableDraft?.dirty===false,'table exported')
  checks.push('Detached table editing, keyed row merge, undo/redo, draft restoration and exact CSV export.')

  // Disk-backed line comparisons use the same asset selector and retain only
  // descriptors in the browser preview. No native data results are simulated.
  await page.locator('.sidebar').getByRole('button',{name:'Large text compare',exact:true}).click()
  await activeView().locator('.large-text-workspace').waitFor()
  await selectAsset('left',file('large-left.log','text/plain','first\nsecond\n'))
  await selectAsset('right',file('large-right.log','text/plain','first\nchanged\n'))
  await activeView().getByText('Large text indexing requires the desktop app.',{exact:true}).waitFor()
  assert.equal(await activeView().getByRole('button',{name:'Index and compare',exact:true}).isDisabled(),true)
  await waitState(w=>w?.sessions.find(s=>s.id===w.activeId)?.assetSources?.right?.name==='large-right.log','large text file descriptors')
  const tabVisible = () => page.locator('.comparison-tab.active').evaluate(el=>{const tab=el.getBoundingClientRect();const strip=el.parentElement.getBoundingClientRect();return tab.left>=strip.left-2 && tab.right<=strip.right+2})
  assert.equal(await tabVisible(),true,'Active tab stays fully visible when source filenames expand its title.')
  await page.setViewportSize({width:920,height:600})
  // ResizeObserver repositions the active tab when the strip itself becomes narrower.
  await page.waitForFunction(()=>{const el=document.querySelector('.comparison-tab.active');if(!el)return false;const tab=el.getBoundingClientRect(),strip=el.parentElement.getBoundingClientRect();return tab.left>=strip.left-2 && tab.right<=strip.right+2})
  assert.equal(await tabVisible(),true,'Active tab stays visible after narrowing the window.')
  await page.setViewportSize({width:1440,height:1000})
  assert.equal(await page.locator('.comparison-tab.active .tab-select').getAttribute('aria-current'),'page')
  await screenshot('18-large-text-preview')
  checks.push('Large text workspace uses descriptor-only recovery and clear native-only boundary.')

  assert.deepEqual(errors, [], 'No uncaught browser errors are permitted.')
  await writeFile(resolve(artifacts, 'report.json'), JSON.stringify({ ok: true, checks, errors }, null, 2))
  console.log(checks.map(check => `PASS ${check}`).join('\n'))
} catch (cause) {
  if (page) await screenshot('failure').catch(() => {})
  // Only this smoke test's synthetic editor fixture is included. Keeping the
  // expected and persisted bytes makes input-path regressions diagnosable.
  let inputDiagnostics
  if (page && lastInputAttempt) {
    const current = await activeSession().catch(() => undefined)
    const observed = current?.[lastInputAttempt.side]?.content
    inputDiagnostics = { ...lastInputAttempt, observed, expectedLength: lastInputAttempt.expected.length, observedLength: observed?.length, activeSessionKind: current?.kind }
  }
  await writeFile(resolve(artifacts, 'report.json'), JSON.stringify({ ok: false, checks, errors, failure: String(cause), inputDiagnostics, serverLog: serverLog.join('') }, null, 2))
  console.error(cause)
  process.exitCode = 1
} finally {
  await browser?.close()
  server?.kill('SIGTERM')
}
