// PokeAFK Hub: interface (trilho lateral, molduras das contas, diálogos e menu).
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

  // As quatro palavras de status do design, sempre com ponto + palavra (no trilho, a palavra
  // fica no nome acessível e na dica do ícone).
  var STATUS = {
    playing: { text: 'Jogando', cls: 'pah-status--ok', dot: 'is-ok' },
    loading: { text: 'Carregando…', cls: 'pah-status--loading', dot: 'is-loading' },
    error: { text: 'Erro', cls: 'pah-status--error', dot: 'is-error' },
    nologin: { text: 'Sem login', cls: '', dot: '' }
  };
  function statusInfo(s) { return STATUS[s] || STATUS.loading; }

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
    gear: '<path d="M10 2h4l1 3 3 1.5 3-1 2 3.5-2.5 2v2l2.5 2-2 3.5-3-1L15 19l-1 3h-4l-1-3-3-1.5-3 1-2-3.5 2.5-2v-2L1 9l2-3.5 3 1L9 5z"></path><rect x="9" y="9" width="6" height="6"></rect>',
    pencil: '<path d="M4 20h4L19 9l-4-4L4 16z"></path><path d="m13 7 4 4"></path>',
    logout: '<path d="M10 4H4v16h6"></path><path d="m14 8 4 4-4 4M18 12H9"></path>',
    trash: '<path d="M4 7h16M10 11v6M14 11v6"></path><path d="m6 7 1 13h10l1-13M9 7V4h6v3"></path>',
    image: '<rect x="3" y="4" width="18" height="16"></rect><path d="m3 17 5-5 4 4 3-3 6 6"></path><rect x="14" y="7" width="3" height="3"></rect>',
    screen: '<rect x="3" y="5" width="18" height="14"></rect><path d="M12 9v6M9 12h6"></path>',
    sun: '<rect x="8" y="8" width="8" height="8"></rect><path d="M12 2v3M12 19v3M2 12h3M19 12h3M5 5l2 2M17 17l2 2M5 19l2-2M17 7l2-2"></path>',
    moon: '<path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z"></path>'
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
  var live = {};   // referências dos diálogos que se atualizam sozinhos (configurações, desempenho)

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
    var info = statusInfo(status);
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

  // GPU e memória de vídeo vêm dos contadores do Windows: podem faltar (null).
  function fmtPct(p) {
    return typeof p === 'number' ? fmtCpu(p) : '–';
  }

  function fmtOptRam(mb) {
    return typeof mb === 'number' ? fmtRam(mb) : '–';
  }

  function pct(z) { return Math.round(z * 100) + '%'; }

  // ---------------------------------------------------------------- ícones das contas
  // A imagem vem do app só quando o nome do arquivo muda (o estado traz só o nome).
  var iconCache = {}; // vaga -> { name, url }

  function ensureIcons(s) {
    s.accounts.forEach(function (a) {
      var c = iconCache[a.slot];
      if (!a.icon) { delete iconCache[a.slot]; return; }
      if (c && c.name === a.icon) return;
      var name = a.icon;
      iconCache[a.slot] = { name: name, url: null };
      invoke('get_account_icon', { slot: a.slot }).then(function (url) {
        var cur = iconCache[a.slot];
        if (!cur || cur.name !== name) return;
        cur.url = url || null;
        keys = {};
        render(state);
      }, function (err) { console.error('ícone', err); });
    });
    Object.keys(iconCache).forEach(function (k) {
      if (!account(Number(k))) delete iconCache[k];
    });
  }

  function iconUrl(a) {
    var c = a && iconCache[a.slot];
    return c && c.name === a.icon ? c.url : null;
  }

  function initial(nickname) {
    var ch = Array.from((nickname || '').trim())[0];
    return ch ? ch.toLocaleUpperCase('pt-BR') : '?';
  }

  // Ícone da conta: a imagem escolhida ou a inicial do apelido sobre a cor da vaga.
  function avatar(slot, nickname, url, opts) {
    opts = opts || {};
    var node = el(opts.button ? 'button' : 'span', 'avatar' + (opts.size ? ' avatar--' + opts.size : '') + (url ? ' has-image' : ''));
    if (opts.button) node.type = 'button';
    node.dataset.slot = slot;
    if (url) {
      var img = el('img');
      img.alt = '';
      img.src = url;
      node.appendChild(img);
    } else {
      node.appendChild(document.createTextNode(initial(nickname)));
    }
    if (opts.status) {
      var dot = el('span', 'avatar-dot ' + statusInfo(opts.status).dot);
      dot.setAttribute('aria-hidden', 'true');
      node.appendChild(dot);
    }
    if (!opts.button) node.setAttribute('aria-hidden', 'true');
    return node;
  }

  // Lê a imagem escolhida. GIF fica como está (mantém a animação, até 2 MB); os outros
  // formatos são recortados no centro e reduzidos para 256 px (imagens pequenas, como sprites,
  // são ampliadas para 128 px sem borrar).
  var ICON_MAX = 2 * 1024 * 1024;
  function processIconFile(file) {
    return new Promise(function (resolve, reject) {
      if (!file) return reject('Nenhuma imagem escolhida.');
      if (!/^image\//.test(file.type)) return reject('Escolha uma imagem PNG, JPG, GIF ou WEBP.');
      var isGif = file.type === 'image/gif';
      if (isGif && file.size > ICON_MAX) return reject('O GIF passa de 2 MB. Escolha um menor.');
      if (file.size > 20 * 1024 * 1024) return reject('A imagem passa de 20 MB.');
      var reader = new FileReader();
      reader.onerror = function () { reject('Não foi possível ler a imagem.'); };
      reader.onload = function () {
        var url = reader.result;
        if (isGif) return resolve(url);
        var img = new Image();
        img.onerror = function () { reject('Formato de imagem não suportado.'); };
        img.onload = function () {
          var side = Math.min(img.naturalWidth, img.naturalHeight);
          if (!side) return reject('Imagem vazia.');
          var small = side < 128;
          var size = small ? 128 : Math.min(256, side);
          var canvas = el('canvas');
          canvas.width = size;
          canvas.height = size;
          var g = canvas.getContext('2d');
          g.imageSmoothingEnabled = !small;
          g.imageSmoothingQuality = 'high';
          g.drawImage(img, (img.naturalWidth - side) / 2, (img.naturalHeight - side) / 2, side, side, 0, 0, size, size);
          var out = canvas.toDataURL('image/png');
          if (out.length > ICON_MAX * 1.37) return reject('A imagem ficou grande demais.');
          resolve(out);
        };
        img.src = url;
      };
      reader.readAsDataURL(file);
    });
  }

  // ---------------------------------------------------------------- trilho lateral
  function renderRail(s) {
    var railKey = JSON.stringify([s.layout, s.focused, s.freeSlot, s.accounts.map(function (a) {
      return [a.slot, a.nickname, a.status, iconUrl(a) ? a.icon : ''];
    })]);
    if (railKey !== keys.rail) {
      keys.rail = railKey;
      var focusedKey = document.activeElement && document.activeElement.dataset ? document.activeElement.dataset.fk : null;
      var box = $('slots');
      box.textContent = '';
      for (var slot = 1; slot <= s.maxAccounts; slot++) {
        var item = el('div', 'rail-slot');
        item.setAttribute('role', 'listitem');
        item.dataset.slot = slot;
        var a = account(slot);
        if (a) {
          var info = statusInfo(a.status);
          var b = avatar(slot, a.nickname, iconUrl(a), { button: true, status: a.status });
          b.dataset.fk = 'avatar-' + slot;
          var current = s.layout === 'foco' && s.focused === slot;
          if (current) b.setAttribute('aria-current', 'true');
          b.setAttribute('aria-label', 'C' + slot + ', ' + a.nickname + ', ' + info.text + (current ? ', em destaque' : ''));
          b.title = 'C' + slot + ' · ' + a.nickname + ' · ' + info.text + '\n' +
            (current ? 'Clique para voltar à grade' : 'Clique para pôr em destaque (Ctrl+' + slot + ')') + '. Botão direito: opções.';
          b.addEventListener('click', (function (sl, cur) {
            return function () { run(cur ? 'set_layout' : 'focus_account', cur ? { layout: 'grade' } : { slot: sl }); };
          })(slot, current));
          b.addEventListener('contextmenu', (function (sl, btn) {
            return function (e) { e.preventDefault(); var acc = account(sl); if (acc) openMenu(btn, acc, 'right'); };
          })(slot, b));
          item.appendChild(b);
          item.appendChild(el('span', 'rail-slot-label', 'C' + slot)).setAttribute('aria-hidden', 'true');
        } else {
          var add = el('button', 'avatar avatar--empty');
          add.type = 'button';
          add.dataset.slot = slot;
          add.dataset.fk = 'avatar-add-' + slot;
          add.innerHTML = icon('plus');
          add.setAttribute('aria-label', 'Adicionar conta na vaga C' + slot);
          add.title = 'Vaga C' + slot + ' livre: adicionar conta';
          add.addEventListener('click', (function (sl, btn) { return function () { openAddDialog(sl, btn); }; })(slot, add));
          item.appendChild(add);
          item.appendChild(el('span', 'rail-slot-label is-free', 'C' + slot)).setAttribute('aria-hidden', 'true');
        }
        box.appendChild(item);
      }
      if (focusedKey) {
        var again = box.querySelector('[data-fk="' + focusedKey + '"]');
        if (again) again.focus();
      }
    }

    // Atalho de tema no trilho: no escuro mostra o sol (mudar para claro); no claro, a lua.
    var light = s.theme === 'claro';
    if (keys.theme !== s.theme) {
      keys.theme = s.theme;
      var tb = $('btn-theme');
      tb.innerHTML = icon(light ? 'moon' : 'sun');
      tb.setAttribute('aria-label', light ? 'Mudar para o tema escuro' : 'Mudar para o tema claro');
      tb.title = light ? 'Tema escuro' : 'Tema claro';
    }

    var grade = s.layout !== 'foco';
    $('btn-grade').setAttribute('aria-pressed', grade ? 'true' : 'false');
    $('btn-foco').setAttribute('aria-pressed', grade ? 'false' : 'true');
    $('btn-foco').disabled = s.accounts.length === 0;
    var u = s.usage;
    $('rail-ram').textContent = u ? fmtRam(u.ramMb) : '–';
    $('btn-perf').setAttribute('aria-label', 'Desempenho' + (u ? ': ' + fmtRam(u.ramMb) + ' de RAM, ' + fmtCpu(u.cpuPercent) + ' de CPU, ' + fmtPct(u.gpuPercent) + ' de GPU' : ''));
  }

  function zoomText(s) {
    var withZoom = s.accounts.filter(function (a) { return typeof a.zoom === 'number'; });
    if (!withZoom.length) return s.gameScale === 0 ? 'Ajusta o jogo ao tamanho do quadro.' : '';
    var first = pct(withZoom[0].zoom);
    var same = withZoom.every(function (a) { return pct(a.zoom) === first; });
    if (same) return 'Zoom atual: ' + first;
    return 'Zoom atual: ' + withZoom.map(function (a) { return 'C' + a.slot + ' ' + pct(a.zoom); }).join(' · ');
  }

  // ---------------------------------------------------------------- vagas e molduras
  function emptyCell(slot, rect, isNext) {
    var c = el('section', 'cell-empty' + (isNext ? ' is-next' : ''));
    c.dataset.slot = slot;
    c.setAttribute('aria-label', 'Vaga C' + slot);
    if (rect) place(c, rect);
    c.appendChild(badge(slot, 'lg'));
    if (isNext) {
      var art = el('span', 'cell-art');
      art.innerHTML = '<svg width="56" height="56" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="square" aria-hidden="true">' + PATHS.screen + '</svg>';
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
    var url = iconUrl(a);
    if (url) title.appendChild(avatar(a.slot, a.nickname, url, { size: 'sm' }));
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
      tools.appendChild(iconButton(icon('grid'), 'Voltar para a grade 2×2 (Ctrl+0)', function () {
        run('set_layout', { layout: 'grade' });
      }, { fk: 'grid-' + a.slot, cls: 'only-wide' }));
    } else {
      tools.appendChild(iconButton(icon('focus'), 'Pôr ' + a.nickname + ' em destaque (Ctrl+' + a.slot + ')', function () {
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
    nav.appendChild(el('span', 'caption muted strip-hint', 'Ctrl+1…4 troca de conta · Ctrl+0 grade'));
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
      a: s.accounts.map(function (a) { return [a.slot, a.nickname, a.muted, a.status, a.frame, iconUrl(a) ? a.icon : '']; })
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
    document.documentElement.dataset.theme = s.theme === 'claro' ? 'claro' : 'escuro';
    ensureIcons(s);
    renderRail(s);
    renderStage(s);
    refreshLive(s);
  }

  // ---------------------------------------------------------------- diálogos e menu
  // Enquanto houver um aberto, o app tira os quadros do jogo da tela (o jogo continua rodando),
  // porque as webviews nativas ficariam por cima do diálogo.
  function openLayer(node, opener) {
    layers.push({ node: node, openerKey: opener ? (opener.dataset && opener.dataset.fk) || opener.id : null });
    $('layer').appendChild(node);
    if (layers.length === 1) run('set_overlay', { open: true });
  }

  function closeLayer(node) {
    var idx = -1;
    for (var i = 0; i < layers.length; i++) if (layers[i].node === node) idx = i;
    if (idx < 0) return;
    var entry = layers.splice(idx, 1)[0];
    node.remove();
    if (node === (live.settings && live.settings.back)) live.settings = null;
    if (node === (live.perf && live.perf.back)) live.perf = null;
    if (layers.length === 0) run('set_overlay', { open: false });
    if (entry.openerKey) {
      var back = document.querySelector('[data-fk="' + entry.openerKey + '"]') || $(entry.openerKey);
      if (back) back.focus();
    }
  }

  // headNode: o ícone da conta ou um ícone do diálogo.
  function dialogShell(headNode, titleText) {
    var back = el('div', 'backdrop');
    var form = el('form', 'pah-panel dialog');
    form.setAttribute('role', 'dialog');
    form.setAttribute('aria-modal', 'true');
    form.setAttribute('aria-labelledby', 'dlg-title');
    form.noValidate = true;
    var head = el('div', 'dialog-head');
    head.appendChild(headNode);
    head.appendChild(el('h2', 'pah-panel__title', titleText)).id = 'dlg-title';
    form.appendChild(head);
    back.appendChild(form);
    back.addEventListener('mousedown', function (e) { if (e.target === back) closeLayer(back); });
    return { back: back, form: form };
  }

  function dialogIcon(name) {
    var box = el('span', 'dialog-icon');
    box.innerHTML = icon(name);
    box.setAttribute('aria-hidden', 'true');
    return box;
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

  function showError(line, msg) {
    line.textContent = String(msg);
    line.hidden = false;
  }

  // Escolha do ícone: prévia grande, "Escolher imagem" e "Remover imagem".
  // change(): undefined = sem mudança, null = remover, string = imagem nova (data URL).
  function iconPicker(slot, nickname, currentUrl, err) {
    var change;
    var wrap = el('div', 'icon-picker');
    var previewBox = el('span');
    wrap.appendChild(previewBox);
    var side = el('div', 'icon-picker-side');
    side.appendChild(el('span', 'hud soft', 'Ícone da conta'));
    var row = el('div', 'row');
    var file = el('input');
    file.type = 'file';
    file.accept = 'image/png,image/jpeg,image/gif,image/webp';
    file.hidden = true;
    var pick = textButton('pah-btn pah-btn--sm pah-btn--blue', icon('image'), 'Escolher imagem', function () { file.click(); });
    var remove = textButton('pah-btn pah-btn--sm pah-btn--ghost', null, 'Remover', function () {
      change = currentUrl ? null : undefined;
      refresh();
    });
    row.appendChild(pick);
    row.appendChild(remove);
    side.appendChild(row);
    side.appendChild(el('span', 'caption muted', 'PNG, JPG, GIF ou WEBP. GIF animado continua animado (até 2 MB).'));
    side.appendChild(file);
    wrap.appendChild(side);

    function shownUrl() { return change === undefined ? currentUrl : change; }
    function refresh() {
      previewBox.textContent = '';
      previewBox.appendChild(avatar(slot, nicknameFn(), shownUrl(), { size: 'lg' }));
      remove.hidden = !shownUrl();
    }
    var nicknameFn = function () { return nickname; };
    file.addEventListener('change', function () {
      var f = file.files && file.files[0];
      file.value = '';
      if (!f) return;
      processIconFile(f).then(function (url) {
        change = url;
        err.hidden = true;
        refresh();
      }, function (msg) { showError(err, msg); });
    });
    refresh();
    return {
      node: wrap,
      change: function () { return change; },
      setNickname: function (fn) { nicknameFn = fn; refresh(); },
      refresh: refresh
    };
  }

  function openAddDialog(slot, opener) {
    if (slot === null || slot === undefined) return;
    var err = errorLine();
    var nick = nicknameField(slot, '');
    var picker = iconPicker(slot, '', null, err);
    var d = dialogShell(badge(slot), 'Nova conta na vaga C' + slot);
    d.form.appendChild(nick.field);
    d.form.appendChild(picker.node);
    picker.setNickname(function () { return nick.input.value || 'Conta ' + slot; });
    nick.input.addEventListener('input', picker.refresh);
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
    d.form.appendChild(err);
    var acts = actionsRow('Cancelar', 'Entrar no jogo', function () { closeLayer(d.back); });
    d.form.appendChild(acts.row);
    d.form.addEventListener('submit', function (e) {
      e.preventDefault();
      acts.ok.disabled = true;
      var image = picker.change();
      invoke('add_account', { slot: slot, nickname: nick.input.value, muted: box.checked }).then(function (used) {
        if (typeof image !== 'string') return null;
        return invoke('set_account_icon', { slot: used, image: image });
      }).then(function () {
        closeLayer(d.back);
      }, function (msg) {
        showError(err, msg);
        acts.ok.disabled = false;
      });
    });
    openLayer(d.back, opener);
    nick.input.focus();
  }

  function openEditDialog(a, opener) {
    var err = errorLine();
    var nick = nicknameField(a.slot, a.nickname);
    var picker = iconPicker(a.slot, a.nickname, iconUrl(a), err);
    var d = dialogShell(badge(a.slot), 'Editar a C' + a.slot);
    d.form.appendChild(picker.node);
    d.form.appendChild(nick.field);
    picker.setNickname(function () { return nick.input.value || a.nickname; });
    nick.input.addEventListener('input', picker.refresh);
    d.form.appendChild(err);
    var acts = actionsRow('Cancelar', 'Salvar', function () { closeLayer(d.back); });
    d.form.appendChild(acts.row);
    d.form.addEventListener('submit', function (e) {
      e.preventDefault();
      acts.ok.disabled = true;
      var image = picker.change();
      invoke('rename_account', { slot: a.slot, nickname: nick.input.value }).then(function () {
        if (image === undefined) return null;
        return invoke('set_account_icon', { slot: a.slot, image: image });
      }).then(function () {
        closeLayer(d.back);
      }, function (msg) {
        showError(err, msg);
        acts.ok.disabled = false;
      });
    });
    openLayer(d.back, opener);
    nick.input.focus();
    nick.input.select();
  }

  function openConfirm(a, opener, opts) {
    var d = dialogShell(avatar(a.slot, a.nickname, iconUrl(a)), opts.title);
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
        showError(err, msg);
        acts.ok.disabled = false;
        acts.ok.textContent = opts.ok;
      });
    });
    openLayer(d.back, opener);
    acts.row.querySelector('button').focus();
  }

  // side 'right': abre à direita do ícone (trilho); senão, abaixo e alinhado à direita (barra).
  function openMenu(anchor, a, side) {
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
    item('pencil', 'Editar conta', function () { openEditDialog(a, anchor); });
    item('logout', 'Sair da conta', function () {
      openConfirm(a, anchor, {
        title: 'Sair da conta na C' + a.slot + '?',
        text: 'O login salvo nesta vaga é apagado e o jogo volta para a tela de entrada. A sua conta no pokeAFK não é afetada.',
        ok: 'Sair da conta',
        busy: 'Saindo…',
        cmd: 'logout_account'
      });
    });
    menu.appendChild(el('div', 'menu-sep'));
    item('trash', 'Remover conta', function () {
      openConfirm(a, anchor, {
        title: 'Remover a conta da C' + a.slot + '?',
        text: 'O apelido, o ícone e o login salvo nesta vaga saem do Hub e a vaga fica livre. A sua conta no pokeAFK continua existindo.',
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
    var r = anchor.getBoundingClientRect();
    if (side === 'right') {
      menu.style.top = Math.max(8, Math.min(r.top, window.innerHeight - 200)) + 'px';
      menu.style.left = (r.right + 10) + 'px';
    } else {
      menu.style.top = Math.min(r.bottom + 6, window.innerHeight - 200) + 'px';
      menu.style.left = Math.max(8, r.right - 220) + 'px';
    }
    openLayer(catcher, anchor);
    menu.querySelector('.menu-item').focus();
  }

  // ---------------------------------------------------------------- configurações e desempenho
  function openSettings(opener) {
    if (live.settings) return;
    var d = dialogShell(dialogIcon('gear'), 'Configurações');

    var look = el('section', 'section');
    look.appendChild(el('span', 'hud section-title', 'Aparência'));
    var themeSeg = el('div', 'segmented');
    themeSeg.setAttribute('role', 'group');
    themeSeg.setAttribute('aria-label', 'Aparência do Hub');
    [['escuro', 'Escuro'], ['claro', 'Claro']].forEach(function (o) {
      var b = el('button', 'seg', o[1]);
      b.type = 'button';
      b.dataset.theme = o[0];
      b.addEventListener('click', function () { run('set_theme', { theme: o[0] }); });
      themeSeg.appendChild(b);
    });
    look.appendChild(themeSeg);
    look.appendChild(el('span', 'caption muted', 'Só a aparência do Hub. O jogo tem a dele, nas configurações do próprio jogo (HUD → Aparência).'));
    d.form.appendChild(look);

    var scale = el('section', 'section');
    scale.appendChild(el('span', 'hud section-title', 'Escala do jogo'));
    var seg = el('div', 'segmented');
    seg.setAttribute('role', 'group');
    seg.setAttribute('aria-label', 'Escala do jogo');
    [[0, 'Auto', 'Auto: diminui o zoom quando o quadro é pequeno, para o jogo manter o layout de computador.'], [100, '100%'], [80, '80%'], [67, '67%']].forEach(function (o) {
      var b = el('button', 'seg', o[1]);
      b.type = 'button';
      b.dataset.scale = o[0];
      b.title = o[2] || 'Jogo em ' + o[1];
      b.addEventListener('click', function () { run('set_game_scale', { scale: o[0] }); });
      seg.appendChild(b);
    });
    scale.appendChild(seg);
    var zoomNow = el('span', 'caption muted');
    scale.appendChild(zoomNow);
    d.form.appendChild(scale);

    var all = el('section', 'section');
    all.appendChild(el('span', 'hud section-title', 'Todas as contas'));
    var row = el('div', 'row');
    var mute = textButton('pah-btn pah-btn--ghost pah-btn--sm', null, 'Mutar todas', function () {
      if (!state) return;
      var anyAudible = state.accounts.some(function (x) { return !x.muted; });
      run('set_all_muted', { muted: anyAudible });
    });
    mute.id = 'mute-all';
    var reload = textButton('pah-btn pah-btn--blue pah-btn--sm', icon('reload'), 'Recarregar todas', function () { run('reload_all'); });
    reload.id = 'reload-all';
    row.appendChild(mute);
    row.appendChild(reload);
    all.appendChild(row);
    d.form.appendChild(all);

    var keysSec = el('section', 'section');
    keysSec.appendChild(el('span', 'hud section-title', 'Atalhos'));
    keysSec.appendChild(el('span', 'caption soft', 'Ctrl+1…4 põe a conta em destaque · Ctrl+0 volta para a grade · botão direito no ícone da conta abre as opções.'));
    d.form.appendChild(keysSec);

    var about = el('section', 'section');
    about.appendChild(el('span', 'hud section-title', 'Sobre'));
    about.appendChild(el('p', 'caption note', 'O pokeAFK permite até 4 contas por IP. O Hub só organiza as contas: não joga nem clica por você, e não mexe nas páginas do jogo.'));
    var version = el('span', 'caption muted');
    about.appendChild(version);
    d.form.appendChild(about);

    var acts = el('div', 'actions');
    var close = el('button', 'pah-btn', 'Fechar');
    close.type = 'submit';
    acts.appendChild(close);
    d.form.appendChild(acts);
    d.form.addEventListener('submit', function (e) { e.preventDefault(); closeLayer(d.back); });

    live.settings = { back: d.back, seg: seg, themeSeg: themeSeg, zoomNow: zoomNow, mute: mute, reload: reload, version: version };
    openLayer(d.back, opener);
    refreshLive(state);
    close.focus();
  }

  function stat(label) {
    var box = el('div', 'stat');
    var value = el('span', 'stat-value', '–');
    box.appendChild(value);
    box.appendChild(el('span', 'caption muted', label));
    return { box: box, value: value };
  }

  function openPerformance(opener) {
    if (live.perf) return;
    var d = dialogShell(dialogIcon('chip'), 'Desempenho');
    var stats = el('div', 'stats');
    var ram = stat('Memória (RAM)');
    var cpu = stat('CPU');
    var gpu = stat('GPU');
    var vram = stat('Memória de vídeo');
    stats.appendChild(ram.box);
    stats.appendChild(cpu.box);
    stats.appendChild(gpu.box);
    stats.appendChild(vram.box);
    d.form.appendChild(stats);
    var procs = el('p', 'caption muted');
    d.form.appendChild(procs);

    var partsSec = el('section', 'section');
    partsSec.appendChild(el('span', 'hud section-title', 'Por parte'));
    var parts = el('ul', 'parts');
    partsSec.appendChild(parts);
    d.form.appendChild(partsSec);

    var zoomSec = el('section', 'section');
    zoomSec.appendChild(el('span', 'hud section-title', 'Zoom de cada vaga'));
    var list = el('ul', 'zoom-list');
    zoomSec.appendChild(list);
    d.form.appendChild(zoomSec);

    var acts = el('div', 'actions');
    var close = el('button', 'pah-btn', 'Fechar');
    close.type = 'submit';
    acts.appendChild(close);
    d.form.appendChild(acts);
    d.form.addEventListener('submit', function (e) { e.preventDefault(); closeLayer(d.back); });

    live.perf = { back: d.back, ram: ram.value, cpu: cpu.value, gpu: gpu.value, vram: vram.value, procs: procs, list: list, listKey: '', parts: parts };
    openLayer(d.back, opener);
    refreshLive(state);
    close.focus();
  }

  // Atualiza os diálogos abertos com o estado novo (sem redesenhar o diálogo inteiro).
  function refreshLive(s) {
    if (!s) return;
    var st = live.settings;
    if (st) {
      Array.prototype.forEach.call(st.seg.querySelectorAll('.seg'), function (b) {
        b.setAttribute('aria-pressed', Number(b.dataset.scale) === s.gameScale ? 'true' : 'false');
      });
      Array.prototype.forEach.call(st.themeSeg.querySelectorAll('.seg'), function (b) {
        b.setAttribute('aria-pressed', b.dataset.theme === (s.theme || 'escuro') ? 'true' : 'false');
      });
      st.zoomNow.textContent = zoomText(s);
      var none = s.accounts.length === 0;
      var anyAudible = s.accounts.some(function (x) { return !x.muted; });
      st.mute.textContent = anyAudible ? 'Mutar todas' : 'Ativar som em todas';
      st.mute.disabled = none;
      st.reload.disabled = none;
      st.version.textContent = 'PokeAFK Hub ' + s.version;
    }
    var pf = live.perf;
    if (pf) {
      pf.ram.textContent = s.usage ? fmtRam(s.usage.ramMb) : '–';
      pf.cpu.textContent = s.usage ? fmtCpu(s.usage.cpuPercent) : '–';
      pf.gpu.textContent = s.usage ? fmtPct(s.usage.gpuPercent) : '–';
      pf.vram.textContent = s.usage ? fmtOptRam(s.usage.vramMb) : '–';
      pf.procs.textContent = (s.usage ? s.usage.processes + ' processos. ' : '') +
        'Medido como no Gerenciador de Tarefas: o Hub mais o navegador WebView2 que todas as contas compartilham. GPU é o motor da placa de vídeo mais usado. Atualiza a cada 5 segundos.';
      pf.parts.textContent = '';
      var groups = (s.usage && s.usage.groups) || [];
      if (!groups.length) pf.parts.appendChild(el('li', 'caption muted', 'Medindo…'));
      else {
        var head = el('li', 'parts-head');
        head.setAttribute('aria-hidden', 'true');
        head.appendChild(el('span', 'caption grow'));
        head.appendChild(el('span', 'part-bar')).style.visibility = 'hidden';
        ['RAM', 'CPU', 'GPU'].forEach(function (t) { head.appendChild(el('span', 'caption part-num', t)); });
        pf.parts.appendChild(head);
      }
      var maxRam = groups.reduce(function (m, g) { return Math.max(m, g.ramMb); }, 1);
      groups.forEach(function (g) {
        var li = el('li');
        var slot = /^c([1-4])$/.exec(g.key);
        if (slot) li.appendChild(badge(Number(slot[1]), 'sm'));
        li.appendChild(el('span', 'caption grow', g.label + (g.processes > 1 ? ' (' + g.processes + ' processos)' : '')));
        var bar = el('span', 'part-bar');
        bar.setAttribute('aria-hidden', 'true');
        var fill = el('span');
        fill.style.width = Math.max(2, Math.round((g.ramMb / maxRam) * 100)) + '%';
        bar.appendChild(fill);
        li.appendChild(bar);
        li.appendChild(el('span', 'caption part-num', fmtRam(g.ramMb)));
        li.appendChild(el('span', 'caption part-num', fmtCpu(g.cpuPercent)));
        li.appendChild(el('span', 'caption part-num', fmtPct(g.gpuPercent)));
        li.setAttribute('aria-label', g.label + ': ' + fmtRam(g.ramMb) + ' de RAM, ' + fmtCpu(g.cpuPercent) + ' de CPU, ' + fmtPct(g.gpuPercent) + ' de GPU');
        pf.parts.appendChild(li);
      });
      var listKey = JSON.stringify(s.accounts.map(function (a) { return [a.slot, a.nickname, a.zoom, a.status, iconUrl(a) ? a.icon : '']; }));
      if (listKey !== pf.listKey) {
        pf.listKey = listKey;
        pf.list.textContent = '';
        if (!s.accounts.length) pf.list.appendChild(el('li', 'caption muted', 'Nenhuma conta aberta.'));
        s.accounts.forEach(function (a) {
          var li = el('li');
          li.appendChild(badge(a.slot, 'sm'));
          li.appendChild(el('span', 'caption grow', a.nickname));
          li.appendChild(statusBadge(a.status));
          li.appendChild(el('span', 'hud', typeof a.zoom === 'number' ? pct(a.zoom) : '–'));
          pf.list.appendChild(li);
        });
      }
    }
  }

  // ---------------------------------------------------------------- controles fixos
  function init() {
    $('btn-grade').innerHTML = icon('grid');
    $('btn-foco').innerHTML = icon('single');
    $('btn-config').innerHTML = icon('gear');
    $('perf-icon').innerHTML = icon('chip');

    $('btn-grade').addEventListener('click', function () { run('set_layout', { layout: 'grade' }); });
    $('btn-foco').addEventListener('click', function () {
      if (state && state.focused) run('focus_account', { slot: state.focused });
      else run('set_layout', { layout: 'foco' });
    });
    $('btn-config').addEventListener('click', function () { openSettings($('btn-config')); });
    $('btn-theme').addEventListener('click', function () {
      run('set_theme', { theme: state && state.theme === 'claro' ? 'escuro' : 'claro' });
    });
    $('btn-perf').addEventListener('click', function () { openPerformance($('btn-perf')); });

    // Setas para cima/baixo entre os ícones das contas.
    $('slots').addEventListener('keydown', function (e) {
      if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
      var items = Array.prototype.slice.call($('slots').querySelectorAll('button.avatar'));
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
      // Ctrl+1…4 põe a conta em destaque e Ctrl+0 volta para a grade (com o foco no jogo, o
      // app trata os mesmos atalhos).
      if (e.ctrlKey && !e.altKey && !e.shiftKey && /^[0-4]$/.test(e.key) && !layers.length) {
        var slot = Number(e.key);
        if (slot === 0) {
          e.preventDefault();
          run('set_layout', { layout: 'grade' });
        } else if (account(slot)) {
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
