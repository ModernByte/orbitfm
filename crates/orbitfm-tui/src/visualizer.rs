//! Визуализаторы: модель столбцов и отрисовка.
//!
//! `bars` — в стиле cava: один столбец на ячейку, суб-ячеечная точность
//! (восьмые блоки `▁▂▃▄▅▆▇█`), вертикальный градиент зелёный→жёлтый→красный,
//! плавное падение (гравитация) и метки пиков. `docs/ui/tui-design-system.md` §5.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::model::{SpectrumFrame, VisualizerKind};
use crate::theme::Theme;

/// Максимум столбцов модели (фиксированный буфер, без аллокаций в кадре).
pub const MAX_BARS: usize = 128;

/// Восьмые блоки снизу вверх: 1/8 ... 7/8 высоты ячейки.
const EIGHTHS: [&str; 7] = ["▁", "▂", "▃", "▄", "▅", "▆", "▇"];
/// Полная ячейка.
const FULL: &str = "█";
/// Метка пика.
const PEAK: &str = "▔";

/// Модель столбцов: атака, гравитация и пики.
#[derive(Clone, Debug)]
pub struct VisualizerModel {
    /// Текущая высота столбцов, `0.0..=1.0`.
    pub bars: [f32; MAX_BARS],
    /// Пики столбцов, `0.0..=1.0`.
    pub peaks: [f32; MAX_BARS],
    /// Максимум по столбцам — для `pulse`/`ring`.
    pub level: f32,
    phase: f32,
}

impl VisualizerModel {
    pub fn new() -> Self {
        Self {
            bars: [0.0; MAX_BARS],
            peaks: [0.0; MAX_BARS],
            level: 0.0,
            phase: 0.0,
        }
    }

    /// Шаг модели. `frame` — reactive-кадр; иначе procedural при `playing`.
    pub fn tick(&mut self, dt: f32, frame: Option<&SpectrumFrame>, playing: bool) {
        let dt = dt.clamp(0.0, 0.1);
        self.phase = (self.phase + dt) % 1000.0;
        let base = match frame {
            Some(frame) => frame.level.clamp(0.0, 1.0),
            None if playing => procedural(self.phase),
            None => (0.02 + 0.015 * self.phase.sin()).max(0.0),
        };
        let bands = frame.and_then(|frame| frame.bands);
        for index in 0..MAX_BARS {
            let position = index as f32 / (MAX_BARS - 1) as f32;
            let target = match bands {
                Some(bands) => {
                    let band = if position < 0.33 {
                        bands.bass
                    } else if position < 0.66 {
                        bands.mid
                    } else {
                        bands.high
                    };
                    base * (0.55 + 0.45 * band.clamp(0.0, 1.0))
                }
                None => {
                    // Подвижный «спектр»: низкие частоты слева, высокие справа.
                    let wobble = 0.5 + 0.5 * (self.phase * 2.7 + index as f32 * 0.42).sin().abs();
                    let envelope =
                        0.55 + 0.45 * (index as f32 * 0.11 - self.phase * 0.9).sin().abs();
                    base * (0.28 + 0.72 * wobble * envelope)
                }
            };
            let bar = &mut self.bars[index];
            // Атака быстрая, спад — гравитацией (как у cava).
            if target > *bar {
                *bar += (target - *bar) * 0.60;
            } else {
                *bar = (*bar - 2.4 * dt).max(target);
            }
            let peak = &mut self.peaks[index];
            if *bar > *peak {
                *peak = *bar;
            } else {
                *peak = (*peak - 0.55 * dt).max(*bar);
            }
        }
        self.level = self.bars.iter().copied().fold(0.0_f32, f32::max);
    }

    fn bar(&self, column: usize, columns: usize) -> f32 {
        if columns == 0 {
            return 0.0;
        }
        self.bars[(column * MAX_BARS / columns).min(MAX_BARS - 1)]
    }

    fn peak(&self, column: usize, columns: usize) -> f32 {
        if columns == 0 {
            return 0.0;
        }
        self.peaks[(column * MAX_BARS / columns).min(MAX_BARS - 1)]
    }
}

impl Default for VisualizerModel {
    fn default() -> Self {
        Self::new()
    }
}

fn procedural(phase: f32) -> f32 {
    (0.78 + 0.18 * (phase * 1.3).sin() + 0.04 * (phase * 3.1).sin()).clamp(0.55, 1.0)
}

/// Отрисовать визуализатор в зоне (пустая/малая зона — ничего).
pub fn render(
    frame: &mut Frame,
    area: Rect,
    kind: VisualizerKind,
    model: &VisualizerModel,
    theme: &Theme,
) {
    if area.height < 3 || area.width < 8 {
        return;
    }
    match kind {
        VisualizerKind::Bars => render_bars(frame, area, model, theme),
        VisualizerKind::Pulse => render_pulse(frame, area, model, theme),
        VisualizerKind::Scope => render_scope(frame, area, model, theme),
        VisualizerKind::Ring => render_ring(frame, area, model, theme),
    }
}

/// cava-стиль: столбцы в одну ячейку, восьмые блоки, градиент и пики.
fn render_bars(frame: &mut Frame, area: Rect, model: &VisualizerModel, theme: &Theme) {
    // Один столбец отступа по краям, чтобы столбцы не липли к рамке.
    let padded = Rect {
        x: area.x + 1,
        y: area.y,
        width: area.width.saturating_sub(2),
        height: area.height,
    };
    if padded.width < 8 || padded.height < 2 {
        return;
    }
    let columns = padded.width as usize;
    let height = padded.height as usize;
    let mut lines: Vec<Line> = Vec::with_capacity(height);

    for row in 0..height {
        let from_bottom = height - 1 - row;
        let zone = zone_style(from_bottom, height, theme);
        let mut spans: Vec<Span> = Vec::with_capacity(columns);
        for column in 0..columns {
            let value = model.bar(column, columns).clamp(0.0, 1.0);
            let eighths = (value * height as f32 * 8.0).round() as usize;
            let full = eighths / 8;
            let remainder = eighths % 8;

            // Метка пика — на ячейку выше столбца.
            let peak = model.peak(column, columns).clamp(0.0, 1.0);
            let peak_cell = ((peak * height as f32).round() as usize).min(height - 1);
            if from_bottom > full && from_bottom == peak_cell && peak > value + 0.02 && peak > 0.03
            {
                spans.push(Span::styled(PEAK, theme.accent));
                continue;
            }

            if from_bottom < full {
                spans.push(Span::styled(FULL, zone));
            } else if from_bottom == full && remainder > 0 {
                spans.push(Span::styled(EIGHTHS[remainder - 1], zone));
            } else {
                spans.push(Span::raw(" "));
            }
        }
        lines.push(Line::from(spans));
    }
    frame.render_widget(Paragraph::new(lines), padded);
}

/// Компактный индикатор для узкого экрана и `motion=off`.
fn render_pulse(frame: &mut Frame, area: Rect, model: &VisualizerModel, theme: &Theme) {
    let width = area.width.saturating_sub(2) as usize;
    let eighths = (model.level.clamp(0.0, 1.0) * width as f32 * 8.0).round() as usize;
    let full = eighths / 8;
    let remainder = eighths % 8;
    let mut spans = vec![Span::styled(
        format!("{} ", theme.glyphs.live()),
        theme.playing,
    )];
    for column in 0..width {
        let (glyph, style) = if column < full {
            (FULL, zone_style(column, width.max(1), theme))
        } else if column == full && remainder > 0 {
            (
                EIGHTHS[remainder - 1],
                zone_style(column, width.max(1), theme),
            )
        } else {
            (theme.glyphs.gauge_empty(), theme.label)
        };
        spans.push(Span::styled(glyph.to_owned(), style));
    }
    let [_, middle, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);
    frame.render_widget(Paragraph::new(Line::from(spans)), middle);
}

/// Осциллограмма: точки по высоте столбцов.
fn render_scope(frame: &mut Frame, area: Rect, model: &VisualizerModel, theme: &Theme) {
    let height = area.height as usize;
    let width = area.width as usize;
    let mut grid = vec![vec![' '; width]; height];
    for column in 0..width {
        let value = model.bar(column, width).clamp(0.0, 1.0);
        let row = height - 1 - (value * (height - 1) as f32).round() as usize;
        if let Some(line) = grid.get_mut(row.min(height - 1))
            && let Some(cell) = line.get_mut(column)
        {
            *cell = '*';
        }
    }
    let lines: Vec<Line> = grid
        .into_iter()
        .map(|row| Line::from(row.into_iter().collect::<String>()))
        .collect();
    frame.render_widget(Paragraph::new(lines).style(theme.accent), area);
}

/// Орбитальное кольцо: радиус от уровня, пульс от пика.
fn render_ring(frame: &mut Frame, area: Rect, model: &VisualizerModel, theme: &Theme) {
    let width = area.width as usize;
    let height = area.height as usize;
    let center_x = width as f32 / 2.0;
    let center_y = height as f32 / 2.0;
    let radius = (width.min(height * 2) as f32 * 0.3) * (0.55 + 0.45 * model.level);
    let thickness = 0.5 + model.level;
    let mut grid = vec![vec![' '; width]; height];
    for (row, line) in grid.iter_mut().enumerate() {
        for (column, cell) in line.iter_mut().enumerate() {
            let dx = column as f32 - center_x;
            let dy = (row as f32 - center_y) * 2.0;
            if ((dx * dx + dy * dy).sqrt() - radius).abs() <= thickness {
                *cell = '*';
            }
        }
    }
    let lines: Vec<Line> = grid
        .into_iter()
        .map(|row| Line::from(row.into_iter().collect::<String>()))
        .collect();
    frame.render_widget(Paragraph::new(lines).style(theme.viz_mid), area);
}

fn zone_style(from_bottom: usize, height: usize, theme: &Theme) -> Style {
    let ratio = from_bottom as f32 / height.max(1) as f32;
    if ratio < 0.5 {
        theme.viz_low
    } else if ratio < 0.8 {
        theme.viz_mid
    } else {
        theme.viz_high
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attack_then_release_is_monotonic_within_limits() {
        let mut model = VisualizerModel::new();
        let frame = SpectrumFrame {
            level: 1.0,
            ..SpectrumFrame::default()
        };
        model.tick(0.1, Some(&frame), true);
        let raised = model.level;
        assert!(raised > 0.0);
        model.tick(0.05, None, false);
        assert!(model.level <= raised);
        assert!(model.peaks.iter().all(|peak| (0.0..=1.0).contains(peak)));
    }

    #[test]
    fn idle_breathing_stays_low() {
        let mut model = VisualizerModel::new();
        for _ in 0..30 {
            model.tick(0.1, None, false);
        }
        assert!(model.level <= 0.1);
    }

    #[test]
    fn bar_sampling_is_in_range() {
        let mut model = VisualizerModel::new();
        for _ in 0..10 {
            model.tick(0.05, None, true);
        }
        assert!((0.0..=1.0).contains(&model.bar(0, 40)));
        assert!((0.0..=1.0).contains(&model.bar(39, 40)));
        assert_eq!(model.bar(0, 0), 0.0);
    }

    #[test]
    fn eighth_blocks_cover_sub_cell_precision() {
        // 40% при высоте 10 = 32 восьмых = 4 полных ячейки ровно.
        assert_eq!((0.4_f32 * 10.0 * 8.0).round() as usize / 8, 4);
        // 0.45 при высоте 10 = 36 восьмых = 4 полных + 4/8.
        assert_eq!((0.45_f32 * 10.0 * 8.0).round() as usize % 8, 4);
        assert_eq!(EIGHTHS[3], "▄");
    }
}
