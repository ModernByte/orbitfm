//! Таблица станций: заголовки колонок, выделение и индикатор качества.
//!
//! Таблица собрана из `Paragraph`, а не `Table`, чтобы фон выбранной строки
//! покрывал всю ширину панели (эскиз `docs/ui/audit`): выделение — цельная
//! полоса акцента, как в макете.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::{App, Screen};
use crate::model::{PlayState, Station};
use crate::text;
use crate::theme::{GlyphSet, Theme};

use super::pad_line;

/// Какой список рисует панель.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Активный экран (`f`/`h`/поиск) с учётом локальных фильтров.
    Active,
}

/// Нарисовать активный список.
pub fn draw(frame: &mut Frame, area: Rect, app: &App, theme: &Theme, _mode: Mode) {
    let stations = app.visible_stations();
    let title = match app.screen {
        Screen::Search => " STATIONS ",
        Screen::History => " RECENTLY PLAYED ",
        Screen::Favorites => " FAVORITES ",
        Screen::Help => " STATIONS ",
    };
    let query = (app.screen == Screen::Search).then_some(app.search_input.as_str());
    render(
        frame,
        area,
        app,
        theme,
        &stations,
        title,
        Some(app.selection),
        true,
        query,
    );
}

/// Нарисовать произвольный список (пресет `library`/`dashboard`).
#[allow(clippy::too_many_arguments)]
pub fn draw_list(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    theme: &Theme,
    stations: &[Station],
    title: &str,
    selected: Option<usize>,
    focused: bool,
) {
    let refs: Vec<&Station> = stations.iter().collect();
    render(
        frame, area, app, theme, &refs, title, selected, focused, None,
    );
}

#[allow(clippy::too_many_arguments)]
fn render(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    theme: &Theme,
    stations: &[&Station],
    title: &str,
    selected: Option<usize>,
    focused: bool,
    query: Option<&str>,
) {
    let block = {
        let mut block = super::panel_block(theme, Some(title));
        if focused {
            block = block.border_style(theme.border_focus);
        }
        block
    };
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height < 2 || inner.width < 12 {
        return;
    }

    let width = inner.width as usize;
    let layout = Columns::new(width);
    let mut lines: Vec<Line<'static>> = Vec::new();

    if let Some(query) = query {
        lines.push(Line::from(vec![
            Span::raw(" /"),
            Span::styled(text::sanitize(query), theme.accent),
            Span::styled("_", theme.accent),
        ]));
    }
    lines.push(header_line(&layout, theme));

    let rows_height = inner.height.saturating_sub(lines.len() as u16) as usize;
    let offset = selected
        .map(|selection| selection.saturating_sub(rows_height.saturating_sub(1)))
        .unwrap_or(0);

    let playing_uuid = app
        .status
        .as_ref()
        .and_then(|snapshot| snapshot.current_station())
        .map(|station| station.uuid.as_str());

    if stations.is_empty() {
        lines.push(Line::from(Span::styled(
            empty_hint(app.screen),
            theme.muted,
        )));
    } else {
        for (index, station) in stations.iter().enumerate().skip(offset) {
            if lines.len() >= inner.height as usize {
                break;
            }
            let is_selected = selected == Some(index);
            let line = row_line(
                &layout,
                station,
                is_selected,
                playing_uuid == Some(station.uuid.as_str()),
                theme,
            );
            lines.push(pad_line(line, width));
        }
    }

    if let Some(error) = app
        .search
        .as_ref()
        .and_then(|frame| frame.error.as_ref())
        .filter(|_| app.screen == Screen::Search)
    {
        lines.push(Line::from(Span::styled(
            format!("! {}", text::sanitize(error)),
            theme.error,
        )));
    }

    frame.render_widget(Paragraph::new(lines), inner);
}

/// Колонки таблицы; на узком экране часть колонок убирается.
struct Columns {
    name: usize,
    location: usize,
    genre: usize,
    signal: usize,
}

impl Columns {
    fn new(width: usize) -> Self {
        let signal = 5;
        if width >= 64 {
            let location = ((width as f32 * 0.22) as usize).clamp(12, 22);
            let genre = ((width as f32 * 0.16) as usize).clamp(8, 16);
            Self {
                name: width.saturating_sub(location + genre + signal + 6),
                location,
                genre,
                signal,
            }
        } else if width >= 44 {
            let location = ((width as f32 * 0.28) as usize).clamp(8, 16);
            Self {
                name: width.saturating_sub(location + signal + 4),
                location,
                genre: 0,
                signal,
            }
        } else {
            Self {
                name: width.saturating_sub(signal + 4),
                location: 0,
                genre: 0,
                signal,
            }
        }
    }
}

fn header_line(layout: &Columns, theme: &Theme) -> Line<'static> {
    let mut spans = vec![Span::styled(
        format!(" {:<width$}", "Station", width = layout.name + 1),
        theme.label,
    )];
    if layout.location > 0 {
        spans.push(Span::styled(
            format!("{:<width$}", "Location", width = layout.location + 1),
            theme.label,
        ));
    }
    if layout.genre > 0 {
        spans.push(Span::styled(
            format!("{:<width$}", "Genre", width = layout.genre + 1),
            theme.label,
        ));
    }
    spans.push(Span::styled(
        format!(" {:>width$} ", "Sig", width = layout.signal),
        theme.label,
    ));
    Line::from(spans)
}

fn row_line(
    layout: &Columns,
    station: &Station,
    selected: bool,
    playing: bool,
    theme: &Theme,
) -> Line<'static> {
    let marker = if playing {
        theme.glyphs.state(PlayState::Playing)
    } else if selected {
        theme.glyphs.selection()
    } else {
        " "
    };
    let star = if station.favorite {
        theme.glyphs.favorite(true)
    } else {
        ""
    };
    let mut name = text::clean(&station.name, layout.name);
    if !star.is_empty() {
        name.push(' ');
        name.push_str(star);
    }
    let text_style = if selected {
        Style::default()
    } else {
        theme.text
    };
    let muted_style = if selected {
        Style::default()
    } else {
        theme.muted
    };
    let marker_style = if selected {
        Style::default()
    } else if playing {
        theme.playing
    } else {
        theme.accent
    };

    let mut spans = vec![
        Span::styled(format!("{marker} "), marker_style),
        Span::styled(format!("{name:<width$}", width = layout.name), text_style),
    ];
    if layout.location > 0 {
        let location = text::clean(&station.country, layout.location);
        spans.push(Span::raw(" "));
        spans.push(Span::styled(
            format!("{location:<width$}", width = layout.location),
            muted_style,
        ));
    }
    if layout.genre > 0 {
        let genre = station
            .tags
            .split(',')
            .map(str::trim)
            .find(|tag| !tag.is_empty())
            .unwrap_or("—");
        spans.push(Span::raw(" "));
        spans.push(Span::styled(
            format!(
                "{:<width$}",
                text::clean(genre, layout.genre),
                width = layout.genre
            ),
            muted_style,
        ));
    }
    spans.push(Span::raw(" "));
    spans.push(Span::styled(
        signal_glyphs(station.bitrate, theme.glyphs),
        if selected {
            Style::default()
        } else {
            signal_style(station.bitrate, theme)
        },
    ));

    let line = Line::from(spans);
    if selected {
        line.style(theme.selection)
    } else {
        line
    }
}

/// Пять ячеек уровня качества по битрейту.
fn signal_glyphs(bitrate: u32, glyphs: GlyphSet) -> String {
    let level = signal_level(bitrate);
    format!(
        "{}{}",
        glyphs.gauge_filled().repeat(level),
        glyphs.gauge_empty().repeat(5 - level)
    )
}

fn signal_level(bitrate: u32) -> usize {
    match bitrate {
        0..=63 => 1,
        64..=95 => 2,
        96..=127 => 3,
        128..=191 => 4,
        _ => 5,
    }
}

fn signal_style(bitrate: u32, theme: &Theme) -> Style {
    match signal_level(bitrate) {
        0..=2 => theme.viz_low,
        3 => theme.viz_mid,
        _ => theme.viz_high,
    }
}

fn empty_hint(screen: Screen) -> &'static str {
    match screen {
        Screen::Search => "  type / and press Enter to search",
        Screen::History => "  nothing played yet",
        _ => "  no favorites yet — press a on a station",
    }
}
