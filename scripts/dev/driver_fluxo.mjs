// Teste de ponta a ponta do PokeAFK Hub numa cópia isolada (rodado por isolated_test.ps1).
// Mexe só na INTERFACE do Hub: adiciona 4 contas, troca grade/foco, mudo, menu, renomear,
// sair da conta e remover. Das páginas do jogo lê apenas título, URL e o contexto do navegador
// (para conferir que cada conta está num perfil separado). Nada é executado nas páginas do jogo.
// Uso: node driver_fluxo.mjs <porta> <pasta-de-saída> <pasta-do-perfil> <pid-do-app>
import { writeFileSync, mkdirSync, existsSync, readdirSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const [port, outDir, profileDir, appPid] = process.argv.slice(2);
mkdirSync(outDir, { recursive: true });
const here = dirname(fileURLToPath(import.meta.url));
const base = `http://127.0.0.1:${port}`;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const log = (...a) => console.log(new Date().toISOString().slice(11, 19), ...a);
let failures = 0;
const check = (ok, what) => { log(ok ? 'OK  ' : 'FALHOU', what); if (!ok) failures++; };

async function targets() {
  for (let i = 0; i < 60; i++) {
    try { const r = await fetch(`${base}/json/list`); if (r.ok) return await r.json(); } catch {}
    await sleep(1000);
  }
  throw new Error('porta de depuração não respondeu');
}

async function connect(url) {
  const ws = new WebSocket(url);
  await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
  let id = 0;
  const pending = new Map();
  ws.onmessage = (ev) => { const m = JSON.parse(ev.data); if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); } };
  const send = (method, params = {}) => new Promise((res) => { const mid = ++id; pending.set(mid, res); ws.send(JSON.stringify({ id: mid, method, params })); });
  return {
    ws,
    send,
    evaluate: async (e) => {
      const r = await send('Runtime.evaluate', { expression: e, returnByValue: true, awaitPromise: true });
      return r.result?.result?.value ?? r.result?.exceptionDetails?.exception?.description ?? r.result?.exceptionDetails?.text;
    },
    shot: async (n) => { const r = await send('Page.captureScreenshot', { format: 'png' }); if (r.result?.data) writeFileSync(join(outDir, n), Buffer.from(r.result.data, 'base64')); }
  };
}

// Janela inteira (interface + quadros do jogo), como aparece na tela.
function windowShot(name) {
  try {
    const out = execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', join(here, 'capture_window.ps1'), '-ProcessId', String(appPid), '-Out', join(outDir, name)], { encoding: 'utf8' });
    log(out.trim());
  } catch (e) { log('captura falhou', e.message); }
}

function browserProcesses() {
  const ps = `Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Where-Object { $_.CommandLine -like '*${profileDir.replace(/'/g, "''")}*' } | ForEach-Object { if ($_.CommandLine -match '--type=([a-z-]+)') { $matches[1] } else { 'browser' } }`;
  const out = execFileSync('powershell', ['-NoProfile', '-Command', ps], { encoding: 'utf8' });
  const kinds = out.split(/\r?\n/).filter(Boolean);
  const count = {};
  for (const k of kinds) count[k] = (count[k] || 0) + 1;
  return count;
}

function profileFolders() {
  const dir = join(profileDir, 'webview', 'EBWebView');
  if (!existsSync(dir)) return [];
  return readdirSync(dir).filter((n) => n.startsWith('WV2Profile_'));
}

const main = async () => {
  const list = await targets();
  const uiTarget = list.find((t) => t.type === 'page' && /tauri\.localhost|index\.html/.test(t.url));
  const ui = await connect(uiTarget.webSocketDebuggerUrl);
  const state = () => ui.evaluate(`window.__TAURI_INTERNALS__.invoke('get_state')`);
  const waitState = async (pred, what, ms = 30000) => {
    const t0 = Date.now();
    let s;
    while (Date.now() - t0 < ms) { s = await state(); if (pred(s)) { check(true, what); return s; } await sleep(500); }
    check(false, `${what} (estado: ${JSON.stringify(s?.accounts?.map((a) => [a.slot, a.nickname, a.status, a.muted]))})`);
    return s;
  };
  const click = (sel) => ui.evaluate(`(() => { const b = document.querySelector(${JSON.stringify(sel)}); if (!b) return 'sem ' + ${JSON.stringify(sel)}; b.click(); return 'ok'; })()`);
  await sleep(2500);

  // 1. Primeiro uso
  const s0 = await state();
  check(s0.accounts.length === 0 && s0.freeSlot === 1, 'primeiro uso: 0 contas, C1 livre');
  check((await ui.evaluate(`document.querySelector('#stage h1')?.textContent`)) === 'Suas 4 vagas', 'tela "Suas 4 vagas"');
  windowShot('01-primeiro-uso.png');

  // 2. Adicionar 4 contas pelo diálogo
  const names = ['Ash Principal', 'Farm Kanto', 'Shiny Hunter', 'Conta reserva'];
  for (let i = 0; i < names.length; i++) {
    log('clique em adicionar:', await click('#add-btn'));
    await sleep(500);
    if (i === 0) await ui.shot('02-dialogo-adicionar.png');
    log('enviar:', await ui.evaluate(`(() => { const i = document.getElementById('apelido'); i.value = ${JSON.stringify(names[i])}; i.closest('form').requestSubmit(); return 'ok'; })()`));
    await sleep(1500);
  }
  const s1 = await waitState((s) => s.accounts.length === 4, '4 contas adicionadas', 15000);
  check(s1.freeSlot === null, 'sem vaga livre com 4 contas');
  check((await ui.evaluate(`document.getElementById('add-btn').disabled`)) === true, 'botão "Limite de 4 contas" desativado');
  const fifth = await ui.evaluate(`window.__TAURI_INTERNALS__.invoke('add_account', { slot: null, nickname: 'quinta', muted: true }).then(() => 'aceitou', e => String(e))`);
  check(fifth === 'O pokeAFK permite até 4 contas por IP.', `5ª conta recusada pelo app ("${fifth}")`);

  // 3. Páginas carregadas: sem login, a página inicial do site aparece em cada vaga
  const s2 = await waitState((s) => s.accounts.every((a) => a.status === 'nologin'), 'as 4 vagas mostram "Sem login"', 60000);
  check(s2.accounts.every((a) => a.muted), 'as 4 começam mutadas');
  windowShot('03-grade-4-contas.png');

  // 4. Um processo de navegador e um perfil (contexto) por conta
  const browser = await connect((await (await fetch(`${base}/json/version`)).json()).webSocketDebuggerUrl);
  const all = (await browser.send('Target.getTargets')).result.targetInfos.filter((t) => t.type === 'page');
  const games = all.filter((t) => /^https:\/\/([a-z0-9-]+\.)*pokeafk\.io\//.test(t.url));
  log('páginas do jogo:', JSON.stringify(games.map((t) => ({ titulo: t.title, url: t.url, contexto: t.browserContextId.slice(0, 8) }))));
  check(games.length === 4, '4 páginas do jogo abertas');
  check(new Set(games.map((t) => t.browserContextId)).size === 4, 'cada conta num contexto (perfil) próprio');
  const uiCtx = all.find((t) => t.url === uiTarget.url)?.browserContextId;
  check(!games.some((t) => t.browserContextId === uiCtx), 'nenhuma conta no perfil da interface');
  const procs = browserProcesses();
  log('processos WebView2 desta cópia:', JSON.stringify(procs));
  check(procs.browser === 1, 'um único processo de navegador');
  const folders = profileFolders();
  check(folders.length === 4, `4 pastas de perfil (${folders.length})`);
  browser.ws.close();

  // 5. Memória com 4 contas (média de 4 leituras)
  await sleep(10000);
  const rams = [];
  for (let i = 0; i < 4; i++) { const s = await state(); if (s.usage) rams.push(s.usage.ramMb); await sleep(5000); }
  log('uso de memória (MB):', rams.map(Math.round).join(', '), '→ média', Math.round(rams.reduce((a, b) => a + b, 0) / rams.length));
  log('interface mostra:', await ui.evaluate(`document.querySelector('.usage').innerText`));

  // 6. Mudo por conta e "Mutar todas"
  log('mudo C1:', await click('[data-fk="mute-1"]'));
  await waitState((s) => s.accounts.find((a) => a.slot === 1).muted === false, 'C1 com som');
  log('mutar todas:', await click('#mute-all'));
  await waitState((s) => s.accounts.every((a) => a.muted), 'todas mutadas de novo');

  // 7. Modo foco: clique na aba da C2, depois Ctrl+3
  log('aba C2:', await click('[data-fk="tab-2"]'));
  await waitState((s) => s.layout === 'foco' && s.focused === 2 && s.strip, 'C2 em destaque com a faixa das outras');
  await sleep(1500);
  windowShot('04-foco-c2.png');
  await ui.evaluate(`document.dispatchEvent(new KeyboardEvent('keydown', { key: '3', ctrlKey: true, bubbles: true }))`);
  await waitState((s) => s.focused === 3, 'Ctrl+3 põe a C3 em destaque');
  log('voltar à grade:', await click('#btn-grade'));
  await waitState((s) => s.layout === 'grade', 'grade 2×2');

  // 8. Menu e renomear
  log('menu C4:', await click('[data-fk="more-4"]'));
  await sleep(800);
  check((await state()).overlay === true, 'menu aberto tira os quadros da tela');
  windowShot('05-menu-c4.png');
  log('renomear:', await ui.evaluate(`[...document.querySelectorAll('.menu-item')].find(b => b.textContent.includes('Renomear')).click() ?? 'ok'`));
  await sleep(400);
  await ui.shot('06-renomear.png');
  await ui.evaluate(`(() => { const i = document.getElementById('apelido'); i.value = '  Reserva\\n 2  '; i.closest('form').requestSubmit(); })()`);
  await waitState((s) => s.accounts.find((a) => a.slot === 4).nickname === 'Reserva 2' && !s.overlay, 'C4 renomeada (apelido limpo) e quadros de volta');

  // 9. Sair da conta (C4): apaga o login da vaga e reabre o jogo
  await click('[data-fk="more-4"]');
  await sleep(400);
  await ui.evaluate(`[...document.querySelectorAll('.menu-item')].find(b => b.textContent.includes('Sair da conta')).click()`);
  await sleep(400);
  await ui.evaluate(`document.querySelector('.dialog').requestSubmit()`);
  await waitState((s) => !s.overlay && s.accounts.find((a) => a.slot === 4)?.status === 'nologin', 'C4 saiu da conta e voltou para a tela de entrada', 60000);

  // 10. Remover a C3: some da lista e a pasta do perfil é apagada
  const before = profileFolders();
  await click('[data-fk="more-3"]');
  await sleep(400);
  await ui.evaluate(`[...document.querySelectorAll('.menu-item')].find(b => b.textContent.includes('Remover')).click()`);
  await sleep(400);
  await ui.evaluate(`document.querySelector('.dialog').requestSubmit()`);
  const s4 = await waitState((s) => s.accounts.length === 3 && s.freeSlot === 3, 'C3 removida, vaga C3 livre', 15000);
  let after = profileFolders();
  for (let i = 0; i < 30 && after.length !== before.length - 1; i++) { await sleep(1000); after = profileFolders(); }
  check(after.length === before.length - 1, `pasta do perfil da C3 apagada (${before.length} → ${after.length})`);
  await sleep(1500);
  windowShot('07-c3-removida.png');
  log('estado final:', JSON.stringify(s4.accounts.map((a) => [a.slot, a.nickname, a.status])));
  log(failures === 0 ? 'RESULTADO: tudo certo' : `RESULTADO: ${failures} falha(s)`);
  ui.ws.close();
};
main().catch((e) => { log('ERRO', e.stack || e.message); process.exitCode = 1; });
