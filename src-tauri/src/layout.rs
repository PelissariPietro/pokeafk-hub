//! Posição de cada moldura e de cada quadro do jogo, em pixels lógicos da janela.
//!
//! A interface desenha a moldura (borda na cor da vaga e a barra da conta); o quadro do jogo
//! fica DENTRO da moldura, abaixo da barra. A barra nunca fica por cima do jogo.

use crate::state::Rect;

/// Largura do trilho lateral (ui/style.css usa o mesmo valor em `--sidebar-w`).
pub const SIDEBAR: f64 = 72.0;
/// Margem da área das contas (`space-3`).
pub const PAD: f64 = 12.0;
/// Vão entre molduras (`space-2`).
pub const GAP: f64 = 8.0;
/// Borda da moldura na cor da vaga (ui/style.css: `--frame-border`).
pub const BORDER: f64 = 3.0;
/// Altura da barra da conta, com a linha de baixo (ui/style.css: `--frame-head`).
pub const HEADER: f64 = 50.0;
/// Altura da faixa "Rodando em segundo plano" do modo foco (ui/style.css: `--strip-h`).
pub const STRIP: f64 = 56.0;
/// Quadros fora da tela continuam "visíveis" para o WebView2 (o jogo segue rodando).
pub const OFFSCREEN_X: f64 = -20000.0;

/// Área das contas, à direita da barra lateral.
pub fn stage(win_w: f64, win_h: f64) -> Rect {
    Rect {
        x: SIDEBAR + PAD,
        y: PAD,
        w: (win_w - SIDEBAR - 2.0 * PAD).max(0.0),
        h: (win_h - 2.0 * PAD).max(0.0),
    }
}

/// Grade 2×2: cada vaga tem um canto fixo (C1 e C2 em cima, C3 e C4 embaixo).
pub fn grid_cell(stage: Rect, slot: u8) -> Rect {
    let i = slot.saturating_sub(1).min(3) as f64;
    let col = i % 2.0;
    let row = (i / 2.0).floor();
    let w = ((stage.w - GAP) / 2.0).max(1.0);
    let h = ((stage.h - GAP) / 2.0).max(1.0);
    Rect { x: stage.x + col * (w + GAP), y: stage.y + row * (h + GAP), w, h }
}

/// Modo foco: a conta em destaque ocupa a área toda, menos a faixa das outras contas.
pub fn focus_main(stage: Rect, with_strip: bool) -> Rect {
    if !with_strip {
        return stage;
    }
    Rect { h: (stage.h - STRIP - GAP).max(1.0), ..stage }
}

pub fn strip(stage: Rect) -> Rect {
    Rect { x: stage.x, y: stage.y + stage.h - STRIP, w: stage.w, h: STRIP }
}

/// Quadro do jogo dentro da moldura: abaixo da barra da conta, dentro da borda.
pub fn game_rect(frame: Rect) -> Rect {
    Rect {
        x: frame.x + BORDER,
        y: frame.y + BORDER + HEADER,
        w: (frame.w - 2.0 * BORDER).max(1.0),
        h: (frame.h - 2.0 * BORDER - HEADER).max(1.0),
    }
}

pub fn offscreen(w: f64, h: f64) -> Rect {
    Rect { x: OFFSCREEN_X, y: 0.0, w: w.max(1.0), h: h.max(1.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(inner: Rect, outer: Rect) -> bool {
        inner.x >= outer.x - 0.01
            && inner.y >= outer.y - 0.01
            && inner.x + inner.w <= outer.x + outer.w + 0.01
            && inner.y + inner.h <= outer.y + outer.h + 0.01
    }

    fn overlap(a: Rect, b: Rect) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }

    #[test]
    fn grade_tem_quatro_cantos_sem_sobreposicao() {
        let s = stage(1440.0, 900.0);
        let cells: Vec<Rect> = (1..=4).map(|slot| grid_cell(s, slot)).collect();
        for (i, a) in cells.iter().enumerate() {
            assert!(inside(*a, s));
            for b in cells.iter().skip(i + 1) {
                assert!(!overlap(*a, *b));
            }
        }
        assert!(cells[1].x > cells[0].x && cells[1].y == cells[0].y, "C2 à direita da C1");
        assert!(cells[2].y > cells[0].y && cells[2].x == cells[0].x, "C3 embaixo da C1");
    }

    #[test]
    fn jogo_fica_abaixo_da_barra() {
        let frame = grid_cell(stage(1440.0, 900.0), 1);
        let g = game_rect(frame);
        assert!(inside(g, frame));
        assert!(g.y >= frame.y + HEADER, "a barra da conta nunca fica por cima do jogo");
    }

    #[test]
    fn foco_deixa_espaco_para_a_faixa() {
        let s = stage(1440.0, 900.0);
        let main = focus_main(s, true);
        assert!(!overlap(main, strip(s)));
        assert_eq!(focus_main(s, false), s);
    }

    #[test]
    fn fora_da_tela_mantem_o_tamanho() {
        let r = offscreen(800.0, 500.0);
        assert!(r.x + r.w < 0.0);
        assert_eq!((r.w, r.h), (800.0, 500.0));
    }
}
