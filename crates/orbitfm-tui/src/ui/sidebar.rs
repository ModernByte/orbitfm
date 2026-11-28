//! Левая панель библиотеки: входы, жанры-«коллекции» и локальные фильтры.
//!
//! Содержимое выводится из уже загруженной библиотеки (`library`): TUI не
//! ходит в каталог и не придумывает счётчики — числа честные (0..20).

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::{App, Screen};
use crate::text;
use crate::theme::Theme;

use super::{pad_line, panel};

/// Нарисовать панель `LIBRARY`.
pub fn draw(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let inner = panel(frame, area, theme, Some(" LIBRARY "));
    if inner.height < 3 || inner.width < 10 {
        return;
    }
    let width = inner.width as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();

    let active = active_screen(app.screen);
    let entries = [
        (
            Screen::Search,
            theme.glyphs.station(),
            "Discover",
            app.search.as_ref().map_or(0, |frame| frame.results.len()),
        ),
        (
            Screen::Favorites,
            theme.glyphs.station(),
            "Favorites",
            app.library.favorites.len(),
        ),
        (
            Screen::History,
            theme.glyphs.station(),
            "Recently Played",
            app.library.history.len(),
        ),
    ];
    for (screen, glyph, label, count) in entries {
        let selected = active == screen;
        let mut line = Line::from(vec![
            Span::raw(" "),
            Span::styled(glyph.to_owned(), theme.accent),
            Span::raw(" "),
            Span::styled(label.to_owned(), theme.text),
            Span::raw(" "),
            Span::styled(format!("{count:>3}"), theme.muted),
        ]);
        if selected {
            line = line.style(theme.selection);
        }
        lines.push(pad_line(line, width));
    }

    lines.push(Line::from(""));

    let collections = app.collections();
    lines.push(Line::from(Span::styled(" COLLECTIONS", theme.label)));
    let collection_slots = (inner.height as usize)
        .saturating_sub(lines.len() + 1 + 1 + 3)
        .max(1);
    if collections.is_empty() {
        lines.push(Line::from(Span::styled("  no genres yet", theme.muted)));
    } else {
        for (tag, count) in collections.iter().take(collection_slots) {
            let selected = app
                .collection
                .as_ref()
                .is_some_and(|current| current.eq_ignore_ascii_case(tag));
            let style = if selected { theme.accent } else { theme.text };
            let mut line = Line::from(vec![
                Span::raw("  "),
                Span::styled(theme.glyphs.station().to_owned(), style),
                Span::raw(" "),
                Span::styled(text::clean(tag, width.saturating_sub(10)), style),
                Span::raw(" "),
                Span::styled(format!("{count:>3}"), theme.muted),
            ]);
            if selected {
                line = line.style(theme.selection);
            }
            lines.push(pad_line(line, width));
        }
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(" FILTERS", theme.label)));
    let filters = [
        ("High Quality", app.filters.high_quality, "1"),
        ("Favorites Only", app.filters.favorites_only, "2"),
        ("Around the World", app.filters.worldwide, "3"),
    ];
    for (label, on, key) in filters {
        let mut line = Line::from(vec![
            Span::raw("  "),
            Span::styled(
                format!("{} ", theme.glyphs.toggle(on)),
                if on { theme.accent } else { theme.label },
            ),
            Span::styled(label.to_owned(), theme.text),
            Span::raw(" "),
            Span::styled(key.to_owned(), theme.label),
        ]);
        if on {
            line = line.style(theme.selection);
        }
        lines.push(pad_line(line, width));
    }

    frame.render_widget(Paragraph::new(lines), inner);
}

/// Какой вход подсветить: Help не имеет своего входа, подсвечиваем Favorites.
fn active_screen(screen: Screen) -> Screen {
    match screen {
        Screen::Help => Screen::Favorites,
        other => other,
    }
}
