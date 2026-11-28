//! Правая панель Now Playing: станция, визуализатор, LIVE-шкала и метаданные.
//!
//! Позиции трека в контракте `status` нет, поэтому полоса показывает `LIVE`
//! (эфир идёт) или состояние транспорта, а не выдуманный прогресс. Остаток
//! таймера сна берётся из `status.sleep`.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::{App, format_remaining, play_state};
use crate::model::{PlayState, Station};
use crate::text;
use crate::theme::Theme;
use crate::visualizer;

use super::{panel, panel_block};

/// Нарисовать панель Now Playing.
pub fn draw(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let inner = panel(frame, area, theme, Some(" NOW PLAYING "));
    if inner.width < 8 || inner.height < 4 {
        return;
    }
    let Some(station) = app
        .status
        .as_ref()
        .and_then(|snapshot| snapshot.current_station())
    else {
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from(Span::styled("Nothing playing", theme.muted)),
                Line::from(Span::styled("press / to search", theme.label)),
            ])
            .alignment(Alignment::Center),
            inner,
        );
        return;
    };

    let show_next = inner.height >= 15;
    let meta_height = if show_next { 6 } else { 4 };
    let [head, scene, meta] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(0),
        Constraint::Length(meta_height.min(inner.height)),
    ])
    .areas(inner);

    draw_head(frame, head, station, theme);

    if scene.height >= 3 && scene.width >= 8 {
        visualizer::render(frame, scene, app.visualizer, &app.viz, theme);
    }

    let mut lines = live_lines(app, inner.width as usize, theme);
    if show_next
        && let Some((label, next)) =
            next_in_list(app)
                .map(|s| (" Next in list:", s))
                .or_else(|| {
                    app.selected_station()
                        .map(|station| (" Selected:", station))
                        .filter(|(_, station)| station.uuid != station_uuid(app))
                })
    {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(label, theme.label)));
        lines.push(Line::from(Span::styled(
            format!(
                " {}",
                text::clean(&next.name, inner.width.saturating_sub(2) as usize)
            ),
            theme.text,
        )));
    }
    frame.render_widget(Paragraph::new(lines), meta);
}

fn draw_head(frame: &mut Frame, area: Rect, station: &Station, theme: &Theme) {
    let width = area.width.saturating_sub(2) as usize;
    let name = text::clean(&station.name, width);
    let place = match (station.country.is_empty(), station.countrycode.is_empty()) {
        (false, false) => format!(
            "{} ({})",
            text::sanitize(&station.country),
            text::sanitize(&station.countrycode)
        ),
        (false, true) => text::sanitize(&station.country),
        (true, false) => text::sanitize(&station.countrycode),
        (true, true) => "unknown location".to_owned(),
    };
    let genre = station
        .tags
        .split(',')
        .map(str::trim)
        .find(|tag| !tag.is_empty())
        .map(|tag| text::clean(tag, width))
        .unwrap_or_default();

    let lines = vec![
        Line::from(Span::styled(name, theme.accent)).alignment(Alignment::Center),
        Line::from(Span::styled(place, theme.muted)).alignment(Alignment::Center),
        Line::from(Span::styled(genre, theme.text)).alignment(Alignment::Center),
    ];
    frame.render_widget(Paragraph::new(lines), area);
}

fn live_lines(app: &App, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let state = play_state(app.status.as_ref());
    let (label, style) = match state {
        PlayState::Playing => (format!("{} LIVE", theme.glyphs.live()), theme.playing),
        PlayState::Paused => (
            format!("{} PAUSED", theme.glyphs.state(state)),
            theme.paused,
        ),
        PlayState::Buffering => (
            format!("{} BUFFERING", theme.glyphs.spinner(app.tick)),
            theme.buffering,
        ),
        PlayState::Reconnecting => (
            format!("{} RECONNECT", theme.glyphs.state(state)),
            theme.reconnect,
        ),
        PlayState::Error => (format!("{} ERROR", theme.glyphs.state(state)), theme.error),
        PlayState::Stopped => (
            format!("{} STOPPED", theme.glyphs.state(state)),
            theme.stopped,
        ),
    };
    let label_width = visual_width(&label);
    let bar_width = width.saturating_sub(label_width + 2);
    let filled = if state == PlayState::Playing {
        bar_width
    } else {
        0
    };
    let bar = format!(
        "{}{}",
        theme.glyphs.gauge_filled().repeat(filled),
        theme.glyphs.gauge_empty().repeat(bar_width - filled)
    );

    let mut bar_spans = vec![
        Span::styled(label, style),
        Span::raw(" "),
        Span::styled(
            bar,
            if state == PlayState::Playing {
                theme.accent
            } else {
                theme.label
            },
        ),
    ];
    if let Some(sleep) = app
        .status
        .as_ref()
        .and_then(|snapshot| snapshot.sleep.as_ref())
    {
        bar_spans.push(Span::raw(" "));
        bar_spans.push(Span::styled(
            format_remaining(sleep.remaining_secs),
            theme.warning,
        ));
    }

    let station = app
        .status
        .as_ref()
        .and_then(|snapshot| snapshot.current_station());
    let mut meta = vec![Span::styled(" ", theme.muted)];
    if let Some(station) = station {
        if station.bitrate > 0 {
            meta.push(Span::styled(
                format!("{} kbps", station.bitrate),
                theme.text,
            ));
            meta.push(Span::styled(" · ", theme.label));
        }
        if !station.codec.is_empty() {
            meta.push(Span::styled(text::sanitize(&station.codec), theme.text));
            meta.push(Span::styled(" · ", theme.label));
        }
        meta.push(Span::styled(text::sanitize(&station.source), theme.muted));
        if station.favorite {
            meta.push(Span::raw(" "));
            meta.push(Span::styled(theme.glyphs.favorite(true), theme.favorite));
        }
    }

    vec![Line::from(bar_spans), Line::from(meta)]
}

/// Компактная карточка для пресета `focus`: одна-две строки без рамки.
pub fn draw_compact(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let block = panel_block(theme, None);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let Some(station) = app
        .status
        .as_ref()
        .and_then(|snapshot| snapshot.current_station())
    else {
        frame.render_widget(
            Paragraph::new(Span::styled("Nothing playing", theme.muted)),
            inner,
        );
        return;
    };
    let state = play_state(app.status.as_ref());
    let line = Line::from(vec![
        Span::raw(" "),
        Span::styled(theme.glyphs.state(state), theme.status_style(state)),
        Span::raw(" "),
        Span::styled(
            text::clean(&station.name, inner.width.saturating_sub(16) as usize),
            theme.accent,
        ),
        Span::raw("  "),
        Span::styled(text::sanitize(&station.countrycode), theme.muted),
        Span::raw("  "),
        Span::styled(format!("{}k", station.bitrate), theme.muted),
        Span::raw("  "),
        Span::styled(theme.glyphs.favorite(station.favorite), theme.favorite),
    ]);
    frame.render_widget(Paragraph::new(line), inner);
}

/// UUID играющей станции.
fn station_uuid(app: &App) -> &str {
    app.status
        .as_ref()
        .and_then(|snapshot| snapshot.current_station())
        .map(|station| station.uuid.as_str())
        .unwrap_or_default()
}

/// Следующая станция в видимом списке после играющей (не очередь ядра).
fn next_in_list(app: &App) -> Option<&Station> {
    let playing = app
        .status
        .as_ref()
        .and_then(|snapshot| snapshot.current_station())?
        .uuid
        .as_str();
    let stations = app.visible_stations();
    let index = stations
        .iter()
        .position(|station| station.uuid == playing)?;
    stations.get(index + 1).copied()
}

fn visual_width(value: &str) -> usize {
    use unicode_width::UnicodeWidthStr;
    UnicodeWidthStr::width(value)
}
