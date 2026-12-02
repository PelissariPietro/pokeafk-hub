// PokeAFK Hub: interface (barra lateral, molduras das contas, diálogos e menu).
// Os quadros do jogo são webviews nativas que o app posiciona dentro das molduras desenhadas
// aqui, abaixo da barra de cada conta. Esta página nunca fala com o jogo: só com o app.
(function () {
  'use strict';

  var internals = window.__TAURI_INTERNALS__;

  function invoke(cmd, args) {
    return internals.invoke(cmd, args || {});
  }

  function listen(event, handler) {
    return invoke('plugin:event|listen', {
      event: event,
      target: { kind: 'Any' },
      handler: internals.transformCallback(function (e) { handler(e.payload); })
    });
  }

  function run(cmd, args) {
    return invoke(cmd, args).catch(function (err) { console.error(cmd, err); });
  }

  // As quatro palavras de status do design, sempre com ponto + palavra.
  var STATUS = {
    playing: { text: 'Jogando', cls: 'pah-status--ok', color: 'var(--green-soft)' },
    loading: { text: 'Carregando…', cls: 'pah-status--loading', color: 'var(--gold-soft)' },
    error: { text: 'Erro', cls: 'pah-status--error', color: 'var(--red-soft)' },
    nologin: { text: 'Sem login', cls: '', color: 'var(--text-muted)' }
  };

  // Ícones de linha 24×24, traço de 2px e pontas quadradas (design system). Constantes deste
  // arquivo: nunca montados a partir de dados.
  var PATHS = {
    plus: '<path d="M12 5v14M5 12h14"></path>',
    muted: '<path d="M11 5 6 9H3v6h3l5 4z"></path><path d="m22 9-6 6M16 9l6 6"></path>',
    audible: '<path d="M11 5 6 9H3v6h3l5 4z"></path><path d="M15.5 8.5a5 5 0 0 1 0 7"></path><path d="M18.5 5.5a9 9 0 0 1 0 13"></path>',
    reload: '<path d="M21 12a9 9 0 1 1-2.64-6.36L21 8"></path><path d="M21 3v5h-5"></path>',
    focus: '<path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"></path>',
    grid: '<rect x="3" y="3" width="7" height="7"></rect><rect x="14" y="3" width="7" height="7"></rect><rect x="3" y="14" width="7" height="7"></rect><rect x="14" y="14" width="7" height="7"></rect>',
    single: '<rect x="3" y="4" width="18" height="16"></rect>',
    chip: '<rect x="6" y="6" width="12" height="12"></rect><path d="M9 2v4M15 2v4M9 18v4M15 18v4M2 9h4M2 15h4M18 9h4M18 15h4"></path>',
    pencil: '<path d="M4 20h4L19 9l-4-4L4 16z"></path><path d="m13 7 4 4"></path>',
    logout: '<path d="M10 4H4v16h6"></path><path d="m14 8 4 4-4 4M18 12H9"></path>',
    trash: '<path d="M4 7h16M10 11v6M14 11v6"></path><path d="m6 7 1 13h10l1-13M9 7V4h6v3"></path>',
    screen: '<rect x="3" y="5" width="18" height="14"></rect><path d="M12 9v6M9 12h6"></path>'
  };
  var MORE = '<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><rect x="3" y="10" width="4" height="4"></rect><rect x="10" y="10" width="4" height="4"></rect><rect x="17" y="10" width="4" height="4"></rect></svg>';

  function icon(name, size) {
    var s = size ? ' width="' + size + '" height="' + size + '"' : '';
    var width = name === 'plus' ? '2.4' : '2';
    return '<svg viewBox="0 0 24 24"' + s + ' fill="none" stroke="currentColor" stroke-width="' + width + '" stroke-linecap="square" aria-hidden="true">' + PATHS[name] + '</svg>';
  }

  var $ = function (id) { return document.getElementById(id); };
  var state = null;
  var keys = {};
  var layers = []; // diálogos e menus abertos: { node, openerKey }

  function el(tag, cls, text) {
    var node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text !== undefined && text !== null) node.textContent = text;
    return node;
  }

  function place(node, r) {
    node.style.left = r.x + 'px';
    node.style.top = r.y + 'px';
    node.style.width = r.w + 'px';
    node.style.height = r.h + 'px';
  }

  function badge(slot, size) {
    var b = el('span', 'slot-badge' + (size ? ' slot-badge--' + size : ''), 'C' + slot);
    b.dataset.slot = slot;
    b.setAttribute('aria-hidden', 'true');
    return b;
  }

  function statusBadge(status) {
    var info = STATUS[status] || STATUS.loading;
    return el('span', 'pah-status ' + info.cls, info.text);
  }

  // fk = chave estável do botão, para devolver o foco depois de redesenhar.
  function iconButton(iconHtml, label, onClick, opts) {
    var b = el('button', 'pah-icon-btn' + (opts && opts.cls ? ' ' + opts.cls : ''));
    b.type = 'button';
    b.innerHTML = iconHtml;
    b.setAttribute('aria-label', label);
    b.title = label;
    if (opts && opts.pressed !== undefined) b.setAttribute('aria-pressed', opts.pressed ? 'true' : 'false');
    if (opts && opts.fk) b.dataset.fk = opts.fk;
    b.addEventListener('click', onClick);
    return b;
  }

  function textButton(cls, iconHtml, label, onClick) {
    var b = el('button', cls);
    b.type = 'button';
    if (iconHtml) b.innerHTML = iconHtml;
    b.appendChild(document.createTextNode(label));
    if (onClick) b.addEventListener('click', onClick);
    return b;
  }

  function account(slot) {
    if (!state) return null;
    for (var i = 0; i < state.accounts.length; i++) {
      if (state.accounts[i].slot === slot) return state.accounts[i];
    }
    return null;
  }

  function fmtRam(mb) {
    if (mb >= 1024) return (mb / 1024).toLocaleString('pt-BR', { maximumFractionDigits: 1 }) + ' GB';
    return Math.round(mb).toLocaleString('pt-BR') + ' MB';
  }

  function fmtCpu(p) {
    return p < 1 ? '<1%' : Math.round(p) + '%';
  }

  // ---------------------------------------------------------------- barra lateral
  function renderSidebar(s) {
    var n = s.accounts.length;
    $('count').textContent = n + ' de ' + s.maxAccounts;

    var tabsKey = JSON.stringify([s.layout, s.focused, s.accounts.map(function (a) { return [a.slot, a.nickname, a.status]; })]);
    if (tabsKey !== keys.tabs) {
      keys.tabs = tabsKey;
      var focusedKey = document.activeElement && document.activeElement.dataset ? document.activeElement.dataset.fk : null;
      var tabs = $('tabs');
      tabs.textContent = '';
      for (var slot = 1; slot <= s.maxAccounts; slot++) {
        var item = el('div');
        item.setAttribute('role', 'listitem');
        var a = account(slot);
        if (a) {
          var t = el('button', 'pah-tab');
          t.type = 'button';
          t.dataset.slot = slot;
          t.dataset.fk = 'tab-' + slot;
          var current = s.layout === 'foco' && s.focused === slot;
          if (current) t.setAttribute('aria-current', 'true');
          t.title = 'Pôr ' + a.nickname + ' em destaque (Ctrl+' + slot + ')';
          var sl = el('span', 'pah-tab__slot', 'C' + slot);
          sl.setAttribute('aria-hidden', 'true');
          t.appendChild(sl);
          var text = el('span', 'pah-tab__text');
          text.appendChild(el('span', 'pah-tab__name', a.nickname));
          var meta = el('span', 'pah-tab__meta', (STATUS[a.status] || STATUS.loading).text);
          meta.style.color = (STATUS[a.status] || STATUS.loading).color;
          text.appendChild(meta);
          t.appendChild(text);
          t.setAttribute('aria-label', 'C' + slot + ', ' + a.nickname + ', ' + (STATUS[a.status] || STATUS.loading).text);
          t.addEventListener('click', (function (sl2) { return function () { run('focus_account', { slot: sl2 }); }; })(slot));
          item.appendChild(t);
        } else {
          var e = el('div', 'pah-tab is-empty');
          e.dataset.slot = slot;
          var es = el('span', 'pah-tab__slot', 'C' + slot);
          es.setAttribute('aria-hidden', 'true');
          e.appendChild(es);
          var et = el('span', 'pah-tab__text');
          et.appendChild(el('span', 'pah-tab__name', 'Vaga livre'));
          e.appendChild(et);
          e.setAttribute('aria-label', 'C' + slot + ', vaga livre');
          item.appendChild(e);
        }
        tabs.appendChild(item);
      }
      if (focusedKey) {
        var again = tabs.querySelector('[data-fk="' + focusedKey + '"]');
        if (again) again.focus();
      }
    }

    var add = $('add-btn');
    var full = s.freeSlot === null || s.freeSlot === undefined;
    var addKey = full ? 'full' : 'free-' + s.freeSlot;
    if (addKey !== keys.add) {
      keys.add = addKey;
      add.innerHTML = full ? '' : icon('plus');
      add.appendChild(document.createTextNode(full ? 'Limite de 4 contas' : 'Adicionar conta'));
      add.disabled = full;
      $('add-hint').hidden = !full;
    }

    var grade = s.layout !== 'foco';
    $('btn-grade').setAttribute('aria-pressed', grade ? 'true' : 'false');
    $('btn-foco').setAttribute('aria-pressed', grade ? 'false' : 'true');
    $('btn-foco').disabled = n === 0;

    $('bulk').hidden = n === 0;
    var anyAudible = s.accounts.some(function (x) { return !x.muted; });
    var muteKey = anyAudible ? 'mute' : 'unmute';
    if (muteKey !== keys.mute) {
      keys.mute = muteKey;
      var m = $('mute-all');
      m.innerHTML = icon(anyAudible ? 'muted' : 'audible');
      m.appendChild(document.createTextNode(anyAudible ? 'Mutar todas' : 'Ativar som'));
    }
  }

  function renderUsage(u) {
    $('ram').textContent = u ? fmtRam(u.ramMb) : '–';
    $('cpu').textContent = u ? fmtCpu(u.cpuPercent) : '–';
  }

  // ---------------------------------------------------------------- vagas e molduras
  function emptyCell(slot, rect, isNext) {
    var c = el('section', 'cell-empty' + (isNext ? ' is-next' : ''));
    c.dataset.slot = slot;
    c.setAttribute('aria-label', 'Vaga C' + slot);
    if (rect) place(c, rect);
    c.appendChild(badge(slot, 'lg'));
    if (isNext) {
      var art = el('span');
      art.innerHTML = '<svg width="56" height="56" viewBox="0 0 24 24" fill="none" stroke="#ffd36a" stroke-width="2" stroke-linecap="square" aria-hidden="true">' + PATHS.screen + '</svg>';
      c.appendChild(art);
      var first = !state || state.accounts.length === 0;
      c.appendChild(el('h2', 'title', first ? 'Comece pela C' + slot : 'Vaga C' + slot + ' livre'));
      c.appendChild(el('p', null, 'Dê um apelido para a conta e entre no jogo. O login acontece na própria página do pokeAFK.'));
      var b = textButton('pah-btn', icon('plus'), 'Adicionar conta', function () { openAddDialog(slot, b); });
      b.dataset.fk = 'add-cell-' + slot;
      c.appendChild(b);
    } else {
      c.appendChild(el('span', 'hud muted', 'Vaga livre'));
    }
    return c;
  }

  function frame(a, s) {
    var f = el('section', 'frame');
    f.dataset.slot = a.slot;
    f.setAttribute('aria-label', 'Conta C' + a.slot + ': ' + a.nickname);
    place(f, a.frame);

    var head = el('header', 'frame-head');
    head.appendChild(badge(a.slot));
    var title = el('div', 'frame-title');
    title.appendChild(el('span', 'body-strong frame-name', a.nickname));
    title.appendChild(statusBadge(a.status));
    head.appendChild(title);

    var tools = el('div', 'frame-tools');
    tools.appendChild(iconButton(icon(a.muted ? 'muted' : 'audible'), (a.muted ? 'Ativar som de ' : 'Mutar ') + a.nickname, function () {
      run('set_muted', { slot: a.slot, muted: !a.muted });
    }, { pressed: a.muted, fk: 'mute-' + a.slot }));
    tools.appendChild(iconButton(icon('reload'), 'Recarregar ' + a.nickname, function () {
      run('reload_account', { slot: a.slot });
    }, { fk: 'reload-' + a.slot }));
    if (s.layout === 'foco') {
      tools.appendChild(iconButton(icon('grid'), 'Voltar para a grade 2×2', function () {
        run('set_layout', { layout: 'grade' });
      }, { fk: 'grid-' + a.slot, cls: 'only-wide' }));
    } else {
      tools.appendChild(iconButton(icon('focus'), 'Pôr ' + a.nickname + ' em destaque', function () {
        run('focus_account', { slot: a.slot });
      }, { fk: 'focus-' + a.slot, cls: 'only-wide' }));
    }
    var more = iconButton(MORE, 'Mais opções de ' + a.nickname, function () { openMenu(more, a); }, { fk: 'more-' + a.slot });
    more.setAttribute('aria-haspopup', 'menu');
    tools.appendChild(more);
    head.appendChild(tools);
    f.appendChild(head);

    // O que aparece no lugar do jogo enquanto ele carrega, se dá erro ou com um diálogo aberto.
    var body = el('div', 'frame-body');
    if (a.status === 'loading') {
      var dots = el('span', 'dots');
      dots.setAttribute('aria-hidden', 'true');
      dots.appendChild(el('span'));
      dots.appendChild(el('span'));
      dots.appendChild(el('span'));
      body.appendChild(dots);
      body.appendChild(el('span', 'hud soft', 'Abrindo o pokeAFK…'));
    } else if (a.status === 'error') {
      body.appendChild(el('span', 'title', 'A página não respondeu'));
      body.appendChild(el('span', 'caption soft', 'A conta continua salva. Recarregue para voltar ao jogo.'));
      var r = textButton('pah-btn pah-btn--sm', null, 'Recarregar', function () { run('reload_account', { slot: a.slot }); });
      r.dataset.fk = 'reload-body-' + a.slot;
      body.appendChild(r);
    } else {
      body.appendChild(el('span', 'caption muted', 'O jogo desta conta continua aberto.'));
    }
    f.appendChild(body);
    return f;
  }

  function strip(s) {
    var nav = el('nav', 'strip');
    nav.setAttribute('aria-label', 'Outras contas');
    place(nav, s.strip);
    nav.appendChild(el('span', 'caption muted strip-label', 'Rodando em segundo plano'));
    s.accounts.forEach(function (a) {
      if (a.slot === s.focused) return;
      var chip = el('button', 'chip');
      chip.type = 'button';
      chip.dataset.slot = a.slot;
      chip.dataset.fk = 'chip-' + a.slot;
      chip.title = 'Pôr ' + a.nickname + ' em destaque (Ctrl+' + a.slot + ')';
      chip.appendChild(badge(a.slot, 'sm'));
      chip.appendChild(el('span', 'caption chip-name', a.nickname));
      chip.appendChild(statusBadge(a.status));
      chip.addEventListener('click', function () { run('focus_account', { slot: a.slot }); });
      nav.appendChild(chip);
    });
    nav.appendChild(el('span', 'caption muted strip-hint', 'Ctrl+1…4 troca de conta'));
    return nav;
  }

  function firstUse(s) {
    var stage = $('stage');
    stage.textContent = '';
    var head = el('div', 'first-head');
    var left = el('div');
    left.appendChild(el('h1', 'pah-display', 'Suas 4 vagas'));
    left.appendChild(el('p', null, 'O pokeAFK permite até 4 contas por IP. Cada vaga guarda o próprio login.'));
    head.appendChild(left);
    head.appendChild(el('span', 'pah-status', '0 de ' + s.maxAccounts + ' contas'));
    stage.appendChild(head);
    var grid = el('div', 'first-grid');
    for (var slot = 1; slot <= s.maxAccounts; slot++) grid.appendChild(emptyCell(slot, null, slot === s.freeSlot));
    stage.appendChild(grid);
  }

  function renderStage(s) {
    var empty = s.accounts.length === 0;
    var key = JSON.stringify({
      e: empty,
      l: s.layout,
      f: s.focused,
      c: s.cells,
      st: s.strip,
      n: s.freeSlot,
      a: s.accounts.map(function (a) { return [a.slot, a.nickname, a.muted, a.status, a.frame]; })
    });
    if (key === keys.stage) return;
    keys.stage = key;
    var focusedKey = document.activeElement && document.activeElement.dataset ? document.activeElement.dataset.fk : null;

    var frames = $('frames');
    frames.textContent = '';
    $('stage').hidden = !empty;
    if (empty) {
      firstUse(s);
    } else {
      $('stage').textContent = '';
      s.cells.forEach(function (cell) {
        var a = account(cell.slot);
        if (a && a.frame) frames.appendChild(frame(a, s));
        else if (!a) frames.appendChild(emptyCell(cell.slot, cell.rect, cell.slot === s.freeSlot));
      });
      if (s.strip) frames.appendChild(strip(s));
    }
    if (focusedKey) {
      var again = document.querySelector('[data-fk="' + focusedKey + '"]');
      if (again) again.focus();
    }
  }

  function render(s) {
    if (!s) return;
    state = s;
    renderSidebar(s);
    renderStage(s);
    renderUsage(s.usage);
  }

  // ---------------------------------------------------------------- diálogos e menu
  // Enquanto houver um aberto, o app tira os quadros do jogo da tela (o jogo continua rodando),
  // porque as webviews nativas ficariam por cima do diálogo.
  function openLayer(node, opener) {
    layers.push({ node: node, openerKey: opener && opener.dataset ? opener.dataset.fk || opener.id : null });
    $('layer').appendChild(node);
    if (layers.length === 1) run('set_overlay', { open: true });
  }

  function closeLayer(node) {
    var idx = -1;
    for (var i = 0; i < layers.length; i++) if (layers[i].node === node) idx = i;
    if (idx < 0) return;
    var entry = layers.splice(idx, 1)[0];
    node.remove();
    if (layers.length === 0) run('set_overlay', { open: false });
    if (entry.openerKey) {
      var back = document.querySelector('[data-fk="' + entry.openerKey + '"]') || $(entry.openerKey);
      if (back) back.focus();
    }
  }

  function dialogShell(slot, titleText) {
    var back = el('div', 'backdrop');
    var form = el('form', 'pah-panel dialog');
    form.setAttribute('role', 'dialog');
    form.setAttribute('aria-modal', 'true');
    form.setAttribute('aria-labelledby', 'dlg-title');
    form.noValidate = true;
    var head = el('div', 'dialog-head');
    head.appendChild(badge(slot));
    head.appendChild(el('h2', 'pah-panel__title', titleText)).id = 'dlg-title';
    form.appendChild(head);
    back.appendChild(form);
    back.addEventListener('mousedown', function (e) { if (e.target === back) closeLayer(back); });
    return { back: back, form: form };
  }

  function nicknameField(slot, value) {
    var field = el('div', 'field');
    var label = el('label', 'hud', 'Apelido da conta');
    label.htmlFor = 'apelido';
    var input = el('input');
    input.id = 'apelido';
    input.type = 'text';
    input.maxLength = 24;
    input.autocomplete = 'off';
    input.spellcheck = false;
    input.placeholder = 'Conta ' + slot;
    input.value = value || '';
    field.appendChild(label);
    field.appendChild(input);
    field.appendChild(el('span', 'caption muted', 'Só para você reconhecer a conta aqui no Hub. Não muda nada no jogo.'));
    return { field: field, input: input };
  }

  function actionsRow(cancelLabel, okLabel, onCancel) {
    var row = el('div', 'actions');
    var cancel = textButton('pah-btn pah-btn--ghost', null, cancelLabel, onCancel);
    var ok = el('button', 'pah-btn', okLabel);
    ok.type = 'submit';
    row.appendChild(cancel);
    row.appendChild(ok);
    return { row: row, ok: ok };
  }

  function errorLine() {
    var p = el('p', 'caption form-error');
    p.setAttribute('role', 'alert');
    p.hidden = true;
    return p;
  }

  function openAddDialog(slot, opener) {
    if (slot === null || slot === undefined) return;
    var d = dialogShell(slot, 'Nova conta na vaga C' + slot);
    var nick = nicknameField(slot, '');
    d.form.appendChild(nick.field);
    var steps = el('ol', 'steps');
    steps.appendChild(el('li', null, 'O Hub abre o pokeAFK no quadro da C' + slot + '.'));
    steps.appendChild(el('li', null, 'Você entra na sua conta na própria página do jogo.'));
    steps.appendChild(el('li', null, 'O login fica salvo só nesta vaga, separado das outras.'));
    d.form.appendChild(steps);
    var check = el('label', 'check');
    var box = el('input');
    box.type = 'checkbox';
    box.checked = true;
    check.appendChild(box);
    check.appendChild(document.createTextNode('Começar com o som desligado'));
    d.form.appendChild(check);
    var err = errorLine();
    d.form.appendChild(err);
    var acts = actionsRow('Cancelar', 'Entrar no jogo', function () { closeLayer(d.back); });
    d.form.appendChild(acts.row);
    d.form.addEventListener('submit', function (e) {
      e.preventDefault();
      acts.ok.disabled = true;
      invoke('add_account', { slot: slot, nickname: nick.input.value, muted: box.checked }).then(function () {
        closeLayer(d.back);
      }, function (msg) {
        err.textContent = String(msg);
        err.hidden = false;
        acts.ok.disabled = false;
      });
    });
    openLayer(d.back, opener);
    nick.input.focus();
  }

  function openRenameDialog(a, opener) {
    var d = dialogShell(a.slot, 'Renomear a C' + a.slot);
    var nick = nicknameField(a.slot, a.nickname);
    d.form.appendChild(nick.field);
    var err = errorLine();
    d.form.appendChild(err);
    var acts = actionsRow('Cancelar', 'Salvar', function () { closeLayer(d.back); });
    d.form.appendChild(acts.row);
    d.form.addEventListener('submit', function (e) {
      e.preventDefault();
      acts.ok.disabled = true;
      invoke('rename_account', { slot: a.slot, nickname: nick.input.value }).then(function () {
        closeLayer(d.back);
      }, function (msg) {
        err.textContent = String(msg);
        err.hidden = false;
        acts.ok.disabled = false;
      });
    });
    openLayer(d.back, opener);
    nick.input.focus();
    nick.input.select();
  }

  function openConfirm(a, opener, opts) {
    var d = dialogShell(a.slot, opts.title);
    d.form.appendChild(el('p', null, opts.text));
    var err = errorLine();
    d.form.appendChild(err);
    var acts = actionsRow('Cancelar', opts.ok, function () { closeLayer(d.back); });
    d.form.appendChild(acts.row);
    d.form.addEventListener('submit', function (e) {
      e.preventDefault();
      acts.ok.disabled = true;
      acts.ok.textContent = opts.busy;
      invoke(opts.cmd, { slot: a.slot }).then(function () {
        closeLayer(d.back);
      }, function (msg) {
        err.textContent = String(msg);
        err.hidden = false;
        acts.ok.disabled = false;
        acts.ok.textContent = opts.ok;
      });
    });
    openLayer(d.back, opener);
    acts.row.querySelector('button').focus();
  }

  function openMenu(btn, a) {
    var catcher = el('div', 'backdrop');
    catcher.style.background = 'transparent';
    var menu = el('div', 'menu pah-panel pah-panel--glass');
    menu.setAttribute('role', 'menu');
    menu.setAttribute('aria-label', 'Opções de ' + a.nickname);
    function item(iconName, label, onClick, danger) {
      var b = textButton('menu-item' + (danger ? ' is-danger' : ''), icon(iconName), label, function () {
        closeLayer(catcher);
        onClick();
      });
      b.setAttribute('role', 'menuitem');
      menu.appendChild(b);
      return b;
    }
    item('pencil', 'Renomear', function () { openRenameDialog(a, btn); });
    item('logout', 'Sair da conta', function () {
      openConfirm(a, btn, {
        title: 'Sair da conta na C' + a.slot + '?',
        text: 'O login salvo nesta vaga é apagado e o jogo volta para a tela de entrada. A sua conta no pokeAFK não é afetada.',
        ok: 'Sair da conta',
        busy: 'Saindo…',
        cmd: 'logout_account'
      });
    });
    menu.appendChild(el('div', 'menu-sep'));
    item('trash', 'Remover conta', function () {
      openConfirm(a, btn, {
        title: 'Remover a conta da C' + a.slot + '?',
        text: 'O apelido e o login salvo nesta vaga saem do Hub e a vaga fica livre. A sua conta no pokeAFK continua existindo.',
        ok: 'Remover conta',
        busy: 'Removendo…',
        cmd: 'remove_account'
      });
    }, true);
    catcher.appendChild(menu);
    catcher.addEventListener('mousedown', function (e) { if (e.target === catcher) closeLayer(catcher); });
    menu.addEventListener('keydown', function (e) {
      if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
      e.preventDefault();
      var items = Array.prototype.slice.call(menu.querySelectorAll('.menu-item'));
      var i = items.indexOf(document.activeElement);
      var next = e.key === 'ArrowDown' ? (i + 1) % items.length : (i - 1 + items.length) % items.length;
      items[next].focus();
    });
    var r = btn.getBoundingClientRect();
    menu.style.top = Math.min(r.bottom + 6, window.innerHeight - 200) + 'px';
    menu.style.left = Math.max(8, r.right - 220) + 'px';
    openLayer(catcher, btn);
    menu.querySelector('.menu-item').focus();
  }

  // ---------------------------------------------------------------- controles fixos
  function init() {
    $('btn-grade').innerHTML = icon('grid', 16);
    $('btn-grade').appendChild(document.createTextNode('Grade 2×2'));
    $('btn-foco').innerHTML = icon('single', 16);
    $('btn-foco').appendChild(document.createTextNode('Uma conta'));
    $('reload-all').innerHTML = icon('reload');
    $('reload-all').appendChild(document.createTextNode('Recarregar'));
    $('usage-icon').innerHTML = icon('chip', 15);

    $('btn-grade').addEventListener('click', function () { run('set_layout', { layout: 'grade' }); });
    $('btn-foco').addEventListener('click', function () {
      if (state && state.focused) run('focus_account', { slot: state.focused });
      else run('set_layout', { layout: 'foco' });
    });
    $('add-btn').addEventListener('click', function () {
      if (state) openAddDialog(state.freeSlot, $('add-btn'));
    });
    $('mute-all').addEventListener('click', function () {
      if (!state) return;
      var anyAudible = state.accounts.some(function (x) { return !x.muted; });
      run('set_all_muted', { muted: anyAudible });
    });
    $('reload-all').addEventListener('click', function () { run('reload_all'); });

    // Setas para cima/baixo na lista de contas.
    $('tabs').addEventListener('keydown', function (e) {
      if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
      var items = Array.prototype.slice.call($('tabs').querySelectorAll('button.pah-tab'));
      if (!items.length) return;
      e.preventDefault();
      var i = items.indexOf(document.activeElement);
      var next = e.key === 'ArrowDown' ? (i + 1) % items.length : (i - 1 + items.length) % items.length;
      items[next].focus();
    });

    document.addEventListener('keydown', function (e) {
      if (e.key === 'Escape' && layers.length) {
        e.preventDefault();
        closeLayer(layers[layers.length - 1].node);
        return;
      }
      // Ctrl+1…4 troca a conta em destaque (com o foco no jogo, o app trata o mesmo atalho).
      if (e.ctrlKey && !e.altKey && !e.shiftKey && /^[1-4]$/.test(e.key) && !layers.length) {
        var slot = Number(e.key);
        if (account(slot)) {
          e.preventDefault();
          run('focus_account', { slot: slot });
        }
      }
    });

    listen('state', render);
    invoke('get_state').then(render);
  }

  init();
})();
