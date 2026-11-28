//! Нижняя панель плеера: обложка-заглушка, транспорт, громкость и эквалайзер.
//!
//! Изображения в TUI v1 запрещены, поэтому «обложка» — глиф темы. Все числа
//! фиксированной ширины, чтобы тик не двигал соседние элементы.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::{App, play_state};
use crate::model::{PlayState, Station};
use crate::text;
use crate::theme::{Theme, Transport};

use super::panel_block;

/// Нарисовать нижнюю панель.
pub fn draw(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let block = panel_block(theme, None);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width < 12 {
        return;
    }

    let [top, bottom] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(inner.height.saturating_sub(1).min(1)),
    ])
    .areas(inner);

    draw_station_line(frame, top, app, theme);
    if bottom.height > 0 {
        draw_transport_line(frame, bottom, app, theme);
    }
}

fn draw_station_line(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let station = app
        .status
        .as_ref()
        .and_then(|snapshot| snapshot.current_station());
    let right_width = 32.min(area.width / 2);
    let [left_area, right_area] =
        Layout::horizontal([Constraint::Min(1), Constraint::Length(right_width)]).areas(area);
    let name_width = left_area.width.saturating_sub(4) as usize;

    let mut left = vec![
        Span::raw(" "),
        Span::styled(theme.glyphs.cover(), theme.accent),
        Span::raw(" "),
    ];
    match station {
        Some(station) => {
            left.push(Span::styled(
                text::clean(&station.name, name_width.min(32)),
                theme.accent,
            ));
            let subtitle = subtitle(station);
            if !subtitle.is_empty() {
                left.push(Span::raw("  "));
                left.push(Span::styled(
                    text::clean(&subtitle, name_width.saturating_sub(34)),
                    theme.muted,
                ));
            }
        }
        None => left.push(Span::styled("Nothing playing", theme.muted)),
    }

    let state = play_state(app.status.as_ref());
    let percent = app
        .status
        .as_ref()
        .map_or(0, |snapshot| snapshot.volume_percent());
    let bar = volume_bar(percent, theme);
    let right = Line::from(vec![
        Span::styled(state.word().to_uppercase(), theme.status_style(state)),
        Span::raw("  vol "),
        Span::styled(bar, theme.text),
        Span::raw(format!(" {percent:>3}% ")),
    ])
    .alignment(Alignment::Right);

    frame.render_widget(Paragraph::new(Line::from(left)), left_area);
    frame.render_widget(Paragraph::new(right), right_area);
}

fn draw_transport_line(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let right_width = 24.min(area.width / 3);
    let [left_area, right_area] =
        Layout::horizontal([Constraint::Min(1), Constraint::Length(right_width)]).areas(area);
    let state = play_state(app.status.as_ref());
    let play_glyph = match state {
        PlayState::Playing => theme.glyphs.transport(Transport::Pause),
        _ => theme.glyphs.transport(Transport::Play),
    };
    let dim = theme.label;
    let key = theme.muted;

    let spans = vec![
        Span::raw(" "),
        Span::styled(theme.glyphs.transport(Transport::Shuffle), theme.accent),
        Span::styled("[r]", key),
        Span::raw("   "),
        Span::styled(theme.glyphs.transport(Transport::Previous), dim),
        Span::styled("[[]", key),
        Span::raw("   "),
        Span::styled(play_glyph, theme.accent),
        Span::styled("[Space]", key),
        Span::raw("   "),
        Span::styled(theme.glyphs.transport(Transport::Next), dim),
        Span::styled("[]]", key),
        Span::raw("   "),
        Span::styled(theme.glyphs.transport(Transport::Repeat), dim),
    ];
    frame.render_widget(Paragraph::new(Line::from(spans)), left_area);

    let bars = equalizer(app, right_area.width as usize, theme);
    frame.render_widget(Paragraph::new(Line::from(bars)), right_area);
}

fn subtitle(station: &Station) -> String {
    let tags: Vec<String> = station
        .tags
        .split(',')
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .take(2)
        .map(text::sanitize)
        .collect();
    if !tags.is_empty() {
        return tags.join(" · ");
    }
    let parts = [
        text::sanitize(&station.country),
        text::sanitize(&station.codec),
        format!("{}k", station.bitrate),
    ];
    parts
        .into_iter()
        .filter(|part| !part.is_empty() && part != "0k")
        .collect::<Vec<_>>()
        .join(" · ")
}

fn volume_bar(percent: u8, theme: &Theme) -> String {
    let width = 14;
    let filled = (percent as usize * width) / 100;
    format!(
        "{}{}",
        theme.glyphs.gauge_filled().repeat(filled),
        theme.glyphs.gauge_empty().repeat(width - filled)
    )
}

fn equalizer(app: &App, width: usize, theme: &Theme) -> Vec<Span<'static>> {
    let columns = width.saturating_sub(1).min(18);
    if columns == 0 {
        return Vec::new();
    }
    let playing = play_state(app.status.as_ref()) == PlayState::Playing;
    let mut spans = vec![Span::raw(" ")];
    for column in 0..columns {
        let index =
            (column * crate::visualizer::MAX_BARS / columns).min(crate::visualizer::MAX_BARS - 1);
        let value = app.viz.bars[index].clamp(0.0, 1.0);
        let glyph = match value {
            value if value > 0.85 => "█",
            value if value > 0.66 => "▇",
            value if value > 0.5 => "▆",
            value if value > 0.33 => "▅",
            value if value > 0.18 => "▃",
            value if value > 0.05 => "▂",
            _ => "▁",
        };
        let style = if playing {
            equalizer_style(value, theme)
        } else {
            theme.label
        };
        spans.push(Span::styled(glyph, style));
    }
    spans
}

fn equalizer_style(value: f32, theme: &Theme) -> Style {
    if value > 0.75 {
        theme.viz_high
    } else if value > 0.45 {
        theme.viz_mid
    } else {
        theme.viz_low
    }
}
