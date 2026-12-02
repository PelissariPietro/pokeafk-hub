# PokeAFK Hub

Gerenciador de contas do [pokeAFK](https://pokeafk.io) para Windows: até 4 contas lado a lado, cada uma na sua sessão, num app leve.

Feito com a liberação da administração do pokeAFK, **só como gerenciador de contas**. O Hub organiza as contas na tela e não joga por você.

> Projeto independente, não oficial. pokeAFK, o visual e as marcas do jogo pertencem aos seus donos.

## Baixar

Pegue o `PokeAFKHub-<versão>.exe` em **Releases** e abra. Não precisa instalar: as configurações ficam na pasta do seu usuário (veja abaixo). O Windows 10 e o 11 já vêm com o WebView2. Como o executável não é assinado, o Windows pode mostrar um aviso na primeira vez ("Mais informações" → "Executar assim mesmo"). Confira o SHA-256 publicado na release.

## O que ele faz

- **Até 4 contas**, o limite do jogo por IP. Cada conta fica numa vaga (C1 a C4) com login próprio, salvo entre aberturas.
- **Grade 2×2** ou **uma conta em destaque**. No destaque, as outras continuam abertas em segundo plano.
- Trilho lateral fino com o ícone de cada conta. O ícone pode ser uma imagem sua (PNG, JPG, GIF animado ou WEBP), que fica só no Hub e nunca vai para o jogo.
- Aparência **escura** (padrão, no visual do site do pokeAFK) ou **clara** (no visual do HUD claro do jogo), em Configurações. Não muda o tema do jogo, que tem o dele.
- Configurações e Desempenho em janelas próprias. O Desempenho mostra o uso de RAM, CPU, GPU e memória de vídeo do app, e a RAM e a CPU de cada parte (o jogo de cada vaga, a GPU, o navegador).
- **Escala do jogo**: no modo Auto, quando o quadro é pequeno (como na grade), o Hub diminui o zoom para o jogo continuar no layout de computador em vez do compacto. Também dá para fixar em 100%, 80% ou 67%.
- Mudo por conta e "Mutar todas", recarregar, apelidos, sair da conta e remover conta.
- Status de cada vaga: **Jogando**, **Carregando…**, **Erro** ou **Sem login**.
- Atalhos Ctrl+1 a Ctrl+4 para trocar a conta em destaque e Ctrl+0 para voltar à grade.
- Mostra quanto de RAM e CPU o app está usando.

## O que ele não faz

- **Não automatiza nada.** Não tem clique automático, bot, macro nem script rodando no jogo.
- **Não mexe nas páginas do jogo.** Nenhum código é injetado nelas. O Hub não lê nem guarda senha, e o login é feito na própria página do pokeAFK.
- **Não se esconde.** Não muda a identificação do navegador nem apaga os sinais que o jogo usa para detectar programas de terceiros.
- **Não passa de 4 contas** e não ajuda a burlar esse limite (proxy, VPN por conta ou qualquer outro meio).

## Como funciona, para quem quiser conferir

| O quê | Como | Onde no código |
| --- | --- | --- |
| Sessões separadas | Cada conta é um **perfil do WebView2** (cookies, armazenamento e cache próprios). Os 4 perfis rodam no **mesmo processo de navegador**, então o Hub não abre 4 navegadores. | `src-tauri/src/accounts.rs` (`open_account`) |
| Mudo | API do próprio WebView2 (`ICoreWebView2_8::SetIsMuted`), aplicada de fora da página. | `accounts.rs` (`set_webview_muted`) |
| Escala | Zoom do próprio WebView2 (`SetZoomFactor`), aplicado de fora da página, como o Ctrl− de um navegador. No Auto, o jogo enxerga pelo menos 1024×540 px, porque abaixo de 1001×521 ele usa o layout compacto. | `state.rs` (`zoom_for`), `accounts.rs` (`apply_layout`) |
| Status | Eventos do WebView2: início e fim da navegação, queda do processo e título da página. A página inicial do site (sem login) tem título "pokeAFK · …" e o jogo tem título "pokeAFK". | `accounts.rs` (`attach_native_events`), `state.rs` (`title_status`) |
| Permissões | As páginas do jogo não podem chamar nenhum comando do app. Só a interface local tem permissão (ACL do Tauri). | `src-tauri/capabilities/ui.json` |
| Navegação | Dentro do quadro abrem só pokeafk.io e as telas de login do Google e do Discord (no Google, inclusive os domínios por onde ele passa para gravar o login, como accounts.google.com.br). Pop-ups de login abrem numa janela no perfil da vaga. Outros links vão para o navegador padrão. | `accounts.rs` (`allowed_in_frame`, `is_login_host`) |
| Segundo plano | Os argumentos de navegador só mantêm os timers e a conexão das páginas em segundo plano (o jogo é idle). Contas que não estão na tela (as de fundo no modo "Uma conta" e todas com o Hub minimizado) ficam ocultas: o próprio jogo para de desenhar, como numa aba de fundo, e a caçada segue no servidor. | `accounts.rs` (`BASE_BROWSER_ARGS`, `set_shown`) |
| Limite | O app recusa a 5ª conta. | `src-tauri/src/commands.rs` (`add_account`) |
| Depuração | O executável de release não tem porta de depuração. Ela só existe em builds de debug, para os testes de interface. | `accounts.rs` (`browser_args`) |

Os dados ficam no seu computador:

- `%APPDATA%\local.pokeafkhub.desktop\settings.json`: vagas, apelidos, mudo e modo de visualização.
- `%APPDATA%\local.pokeafkhub.desktop\icones`: os ícones escolhidos para as contas. O Hub confere o formato pelo conteúdo do arquivo e limita a 2 MB.
- `%LOCALAPPDATA%\local.pokeafkhub.desktop\EBWebView`: os perfis do WebView2, um por vaga. "Sair da conta" apaga os dados do perfil da vaga e "Remover conta" apaga o perfil inteiro.

## Limitações conhecidas

- O status "Sem login" aparece enquanto a vaga mostra a página inicial do site ou a tela de login do Google ou do Discord. Na tela de entrada dentro do jogo (depois de clicar em "Jogar"), o Hub já mostra "Jogando", até você entrar.
- Só para Windows 10 e 11, porque usa o WebView2.

## Compilar

Requisitos: Windows 10 ou 11 com o WebView2 Runtime, [Rust](https://rustup.rs) estável e Node.js 18 ou mais novo.

```
npm install
npm run build    # gera src-tauri/target/release/pokeafk-hub.exe
npm test         # testes do Rust
```

Os testes de interface rodam numa cópia isolada, com pasta de dados própria, e usam o build de debug (`npm run build:debug`). Veja `scripts/dev/isolated_test.ps1`.

## Créditos

- O visual (cores, cantos e o botão 3D) foi tirado do CSS público de pokeafk.io e da Pokepédia, para o app parecer parte do jogo.
- O ícone do app é o ícone do pokeAFK publicado em pokeafk.io e pertence aos donos do jogo.
- Fonte [Pixel Operator](https://www.dafont.com/pixel-operator.font), de Jayvee Enaguas, em domínio público (CC0). Veja `ui/fonts/LICENSE.txt`.
- Feito com [Tauri](https://tauri.app).
