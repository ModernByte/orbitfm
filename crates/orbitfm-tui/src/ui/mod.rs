//! Отрисовка кадра: каркас, шапка, панели и оверлеи.
//!
//! Компоновка терминальной «радиостанции»: шапка с часами, левая библиотека
//! (`sidebar`), таблица станций (`stations`), панель Now Playing с
//! визуализатором (`now_playing`), нижний плеер (`player`) и строка бренда.
//! Отрисовщики используют только токены `Theme` и не ходят в ядро.

mod now_playing;
mod player;
mod sidebar;
mod stations;

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::symbols::border;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, CoreLink, Overlay, Screen, play_state};
use crate::clock::Clock;
use crate::model::{LayoutPreset, PlayState};
use crate::text;
use crate::theme::{GlyphSet, Theme};
use crate::version;
use crate::visualizer;

/// Минимальный поддерживаемый размер (`docs/ui/tui-design-system.md` §3).
pub const MIN_WIDTH: u16 = 60;
pub const MIN_HEIGHT: u16 = 18;

/// Нарисовать полный кадр.
pub fn draw(frame: &mut Frame, app: &App, theme: &Theme) {
    let area = frame.area();
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        draw_too_small(frame, theme);
        return;
    }

    let [header, body, player_area, brand, status] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(6),
        Constraint::Length(4),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);

    draw_header(frame, header, app, theme);
    draw_body(frame, body, app, theme);
    player::draw(frame, player_area, app, theme);
    draw_branding(frame, brand, app, theme);
    draw_status(frame, status, app, theme);

    if app.overlay != Overlay::None {
        draw_overlay(frame, area, app, theme);
    }
}

/// Экран ожидания автозапуска ядра (рисуется до первого кадра `App`).
pub fn draw_starting(frame: &mut Frame, theme: &Theme) {
    let area = frame.area();
    let lines = vec![
        Line::from(Span::styled(
            format!("{} OrbitFM", theme.glyphs.cover()),
            theme.accent,
        )),
        Line::from(""),
        Line::from(Span::styled("starting the core service...", theme.muted)),
        Line::from(Span::styled(
            "orbitfm --headless · IPC + audio",
            theme.label,
        )),
    ];
    let [_, middle, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(4),
        Constraint::Fill(1),
    ])
    .areas(area);
    frame.render_widget(Paragraph::new(lines).alignment(Alignment::Center), middle);
}

fn draw_header(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let [brand_area, keys_area] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(area);

    let clock = Clock::now();
    let (state_glyph, state_word, state_style) = match &app.core {
        CoreLink::Live { .. } => (theme.glyphs.live(), "Online", theme.playing),
        CoreLink::Connecting => (theme.glyphs.spinner(app.tick), "Syncing", theme.buffering),
        CoreLink::Disconnected { .. } => {
            (theme.glyphs.state(PlayState::Error), "Offline", theme.error)
        }
    };

    let wordmark = Line::from(vec![
        Span::raw(" "),
        Span::styled(theme.glyphs.cover(), theme.accent),
        Span::raw(" "),
        Span::styled("Orbit", theme.text),
        Span::styled("FM", theme.accent),
        Span::raw("  "),
        Span::styled("Global Radio. Terminal Edition.", theme.muted),
    ]);

    let right_width = if area.width >= 100 { 52 } else { 38 }.min(area.width);
    let [left_area, right_area] = Layout::horizontal([
        Constraint::Min(1),
        Constraint::Length(right_width.min(area.width)),
    ])
    .areas(brand_area);

    let mut right_spans = vec![
        Span::styled(state_glyph, state_style),
        Span::raw(" "),
        Span::styled(state_word, state_style),
        Span::raw("  │  "),
    ];
    let stamp = if right_area.width >= 46 {
        clock.stamp()
    } else {
        clock.time()
    };
    right_spans.push(Span::styled(stamp, theme.muted));
    frame.render_widget(Paragraph::new(wordmark), left_area);
    frame.render_widget(
        Paragraph::new(Line::from(right_spans)).alignment(Alignment::Right),
        right_area,
    );

    let hints = if app.search_editing {
        format!(
            " type query  [Enter] search  [Esc] cancel      /{}_",
            text::sanitize(&app.search_input)
        )
    } else {
        key_hints(area.width, theme.glyphs)
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            text::truncate(&hints, area.width.saturating_sub(1) as usize),
            theme.label,
        ))),
        keys_area,
    );
}

fn key_hints(width: u16, glyphs: GlyphSet) -> String {
    let move_hint = match glyphs {
        GlyphSet::Unicode => "[↑↓] Select",
        GlyphSet::Ascii => "[j/k] Select",
    };
    if width >= 118 {
        format!(
            " {move_hint}   [Enter] Play   [Space] Pause   [f] Favorite   [/] Search   [q] Quit"
        )
    } else if width >= 92 {
        format!(" {move_hint}   [Enter] Play   [Space] Pause   [/] Search   [q] Quit")
    } else {
        format!(" {move_hint}   [Enter] Play   [/] Search   [?] Help   [q] Quit")
    }
}

fn draw_body(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    if let Some(error) = &app.compat_error {
        draw_compat(frame, area, error, theme);
        return;
    }
    if app.screen == Screen::Help {
        draw_help(frame, area, app, theme);
        return;
    }

    match app.layout {
        LayoutPreset::Desk => draw_desk(frame, area, app, theme),
        LayoutPreset::Focus => draw_focus(frame, area, app, theme),
        LayoutPreset::Library => draw_library(frame, area, app, theme),
        LayoutPreset::Minimal => stations::draw(frame, area, app, theme, stations::Mode::Active),
        LayoutPreset::Dashboard => draw_dashboard(frame, area, app, theme),
    }
}

fn draw_desk(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let show_sidebar = area.width >= 100;
    let show_now = area.width >= 84;
    match (show_sidebar, show_now) {
        (true, true) => {
            let [side, list, now] = Layout::horizontal([
                Constraint::Length(27),
                Constraint::Min(30),
                Constraint::Length(42),
            ])
            .areas(area);
            sidebar::draw(frame, side, app, theme);
            stations::draw(frame, list, app, theme, stations::Mode::Active);
            now_playing::draw(frame, now, app, theme);
        }
        (false, true) => {
            let [list, now] =
                Layout::horizontal([Constraint::Min(30), Constraint::Length(37)]).areas(area);
            stations::draw(frame, list, app, theme, stations::Mode::Active);
            now_playing::draw(frame, now, app, theme);
        }
        _ => stations::draw(frame, area, app, theme, stations::Mode::Active),
    }
}

fn draw_focus(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let [scene, card] = Layout::vertical([Constraint::Min(5), Constraint::Length(4)]).areas(area);
    let inner = panel(frame, scene, theme, Some(" VISUALIZER "));
    if app.visualizer_enabled {
        visualizer::render(frame, inner, app.visualizer, &app.viz, theme);
    }
    now_playing::draw_compact(frame, card, app, theme);
}

fn draw_library(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let [favorites, history] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(area);
    let favorites_active = app.screen == Screen::Favorites;
    let history_active = app.screen == Screen::History;
    stations::draw_list(
        frame,
        favorites,
        app,
        theme,
        &app.library.favorites,
        " FAVORITES ",
        favorites_active.then_some(app.selection),
        favorites_active,
    );
    stations::draw_list(
        frame,
        history,
        app,
        theme,
        &app.library.history,
        " RECENTLY PLAYED ",
        history_active.then_some(app.selection),
        history_active,
    );
}

fn draw_dashboard(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let [top, bottom] =
        Layout::vertical([Constraint::Percentage(62), Constraint::Percentage(38)]).areas(area);
    let [list, now] =
        Layout::horizontal([Constraint::Percentage(58), Constraint::Percentage(42)]).areas(top);
    stations::draw(frame, list, app, theme, stations::Mode::Active);
    now_playing::draw(frame, now, app, theme);
    let [favorites, history] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(bottom);
    stations::draw_list(
        frame,
        favorites,
        app,
        theme,
        &app.library.favorites,
        " FAVORITES ",
        (app.screen == Screen::Favorites).then_some(app.selection),
        app.screen == Screen::Favorites,
    );
    stations::draw_list(
        frame,
        history,
        app,
        theme,
        &app.library.history,
        " RECENTLY PLAYED ",
        (app.screen == Screen::History).then_some(app.selection),
        app.screen == Screen::History,
    );
}
fn draw_compat(frame: &mut Frame, area: Rect, error: &str, theme: &Theme) {
    let message = Paragraph::new(vec![
        Line::from(Span::styled("! core compatibility", theme.error)),
        Line::from(Span::styled(error.to_owned(), theme.muted)),
        Line::from(Span::styled(
            "update orbitfm-tui or the core before managing playback",
            theme.muted,
        )),
    ])
    .alignment(Alignment::Center)
    .block(panel_block(theme, None));
    frame.render_widget(message, area);
}

fn draw_help(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let core = match &app.core {
        CoreLink::Live { version } => version.clone(),
        CoreLink::Connecting => "connecting".to_owned(),
        CoreLink::Disconnected { message } => format!("offline ({})", text::sanitize(message)),
    };
    let inner = panel(frame, area, theme, Some(" HELP "));
    let lines = vec![
        help_line("j / k", "move selection", theme),
        help_line("Enter", "play selected", theme),
        help_line("p / Space", "play / pause", theme),
        help_line("s", "stop", theme),
        help_line("[ / ]", "previous / next", theme),
        help_line("+ / -", "volume", theme),
        help_line("/", "search", theme),
        help_line("d / f / h", "discover / favorites / recently played", theme),
        help_line("a", "toggle favorite", theme),
        help_line(
            "1 / 2 / 3",
            "filters: quality / favorites / worldwide",
            theme,
        ),
        help_line("c", "cycle genre collection", theme),
        help_line("t / T", "sleep timer / clear", theme),
        help_line("v / V", "next visualizer / on-off", theme),
        help_line("l", "next layout preset", theme),
        help_line("M", "motion: full → reduced → off", theme),
        help_line("R", "reconnect (core keeps running)", theme),
        help_line("q", "quit TUI (radio keeps playing)", theme),
        help_line("Q", "quit the core (confirm)", theme),
        Line::from(""),
        Line::from(Span::styled(
            format!(" tui {} · core {}", version::short(), core),
            theme.muted,
        )),
        Line::from(Span::styled(
            " v1: 20 library entries, no mouse, no images, English labels",
            theme.label,
        )),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

fn draw_branding(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let [left_area, right_area] =
        Layout::horizontal([Constraint::Min(1), Constraint::Length(34)]).areas(area);
    let left = Line::from(vec![
        Span::raw(" "),
        Span::styled(theme.glyphs.cover(), theme.accent),
        Span::raw(" "),
        Span::styled("Modern Byte", theme.accent),
        Span::raw("  ·  "),
        Span::styled("The Art Of Code In Every Byte", theme.muted),
    ]);
    let core = match &app.core {
        CoreLink::Live { version } => version.clone(),
        CoreLink::Connecting => "connecting".to_owned(),
        CoreLink::Disconnected { .. } => "offline".to_owned(),
    };
    let right = Line::from(Span::styled(
        format!("tui {} · core {core} ", version::short()),
        theme.label,
    ))
    .alignment(Alignment::Right);
    frame.render_widget(Paragraph::new(left), left_area);
    frame.render_widget(Paragraph::new(right), right_area);
}

fn draw_status(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let state = play_state(app.status.as_ref());
    let style = theme.status_style(state);
    let glyph = if state == PlayState::Buffering {
        theme.glyphs.spinner(app.tick)
    } else {
        theme.glyphs.state(state)
    };
    let message = app
        .status_note
        .clone()
        .unwrap_or_else(|| "ready".to_owned());
    let [left_area, right_area] =
        Layout::horizontal([Constraint::Min(1), Constraint::Length(42)]).areas(area);
    let left = Line::from(vec![
        Span::raw(" "),
        Span::styled(glyph, style),
        Span::raw(" "),
        Span::styled(state.word(), style),
        Span::raw("  "),
        Span::styled(
            text::truncate(&message, left_area.width.saturating_sub(16) as usize),
            theme.muted,
        ),
    ]);

    let theme_name = app
        .config_note
        .clone()
        .unwrap_or_else(|| theme.name.to_owned());
    let mut right_text = format!(
        "viz {} · {} · {theme_name} ",
        app.visualizer.as_str(),
        app.motion.as_str()
    );
    if !theme.color {
        right_text.push_str("(no color) ");
    }
    let right = Line::from(Span::styled(
        text::truncate(&right_text, right_area.width as usize),
        theme.label,
    ))
    .alignment(Alignment::Right);

    frame.render_widget(Paragraph::new(left), left_area);
    frame.render_widget(Paragraph::new(right), right_area);
}

fn draw_overlay(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let text_lines = match app.overlay {
        Overlay::QuitConfirm => vec![
            Line::from("Stop playback and quit the core?"),
            Line::from(""),
            Line::from(vec![
                Span::styled("[y] yes, stop and quit", theme.danger),
                Span::raw("    "),
                Span::styled("[n] cancel", theme.muted),
            ]),
        ],
        Overlay::SleepPrompt => vec![
            Line::from("Sleep timer (minutes, 1..720)"),
            Line::from(""),
            Line::from(Span::styled(
                format!("> {}_", text::sanitize(&app.sleep_input)),
                theme.text,
            )),
            Line::from(Span::styled("Enter apply · Esc cancel", theme.muted)),
        ],
        _ => return,
    };

    let width = 46.min(area.width);
    let height = (text_lines.len() as u16 + 2).min(area.height);
    let [_, middle, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(height),
        Constraint::Fill(1),
    ])
    .areas(area);
    let [_, center, _] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(width),
        Constraint::Fill(1),
    ])
    .areas(middle);

    let style = if app.overlay == Overlay::QuitConfirm {
        theme.danger
    } else {
        theme.border_focus
    };
    let block = panel_block(
        theme,
        Some(if app.overlay == Overlay::QuitConfirm {
            " Quit OrbitFM? "
        } else {
            " Sleep "
        }),
    )
    .border_style(style)
    .title_style(style);
    frame.render_widget(Paragraph::new(text_lines).block(block), center);
}

fn draw_too_small(frame: &mut Frame, theme: &Theme) {
    let area = frame.area();
    let text = Paragraph::new(vec![
        Line::from("Terminal too small"),
        Line::from(format!("{MIN_WIDTH}x{MIN_HEIGHT} minimum")),
    ])
    .alignment(Alignment::Center)
    .style(theme.muted);
    let [_, middle, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(2),
        Constraint::Fill(1),
    ])
    .areas(area);
    frame.render_widget(text, middle);
}

/// Рамка панели с глифами из набора темы.
pub(crate) fn panel_block(theme: &Theme, title: Option<&str>) -> Block<'static> {
    let mut block = Block::default()
        .borders(Borders::ALL)
        .border_set(border_set(theme))
        .border_style(theme.border);
    if let Some(title) = title {
        block = block
            .title(Span::styled(title.to_owned(), theme.accent))
            .title_style(theme.accent);
    }
    block
}

/// Нарисовать панель и вернуть внутреннюю область.
pub(crate) fn panel(frame: &mut Frame, area: Rect, theme: &Theme, title: Option<&str>) -> Rect {
    let block = panel_block(theme, title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    inner
}

/// Набор рамок: скруглённый Unicode или ASCII-fallback.
pub(crate) fn border_set(theme: &Theme) -> border::Set<'static> {
    match theme.glyphs {
        GlyphSet::Unicode => border::ROUNDED,
        GlyphSet::Ascii => ASCII_BORDER,
    }
}

const ASCII_BORDER: border::Set<'static> = border::Set {
    top_left: "+",
    top_right: "+",
    bottom_left: "+",
    bottom_right: "+",
    vertical_left: "|",
    vertical_right: "|",
    horizontal_top: "-",
    horizontal_bottom: "-",
};

/// Дополнить строку пробелами до ширины панели, чтобы фон выделения
/// покрывал строку целиком.
pub(crate) fn pad_line(line: Line<'static>, width: usize) -> Line<'static> {
    let used: usize = line
        .spans
        .iter()
        .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
        .sum();
    if used >= width {
        return line;
    }
    let mut spans = line.spans;
    spans.push(Span::raw(" ".repeat(width - used)));
    Line::from(spans).style(line.style)
}

fn help_line(keys: &str, description: &str, theme: &Theme) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("  {keys:<12}"), theme.accent),
        Span::styled(description.to_owned(), theme.text),
    ])
}

#[cfg(test)]
mod render_tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::model::{Can, Station, StatusSnapshot, VisualizerKind};
    use crate::theme::{GlyphSet, ThemeKind};

    fn demo_app() -> App {
        let mut app = App::new();
        app.core = CoreLink::Live {
            version: "0.24.0-rc.2".to_owned(),
        };
        app.status = Some(StatusSnapshot {
            schema: 1,
            app: "orbitfm".to_owned(),
            version: "0.24.0-rc.2".to_owned(),
            state: "playing".to_owned(),
            station: Some(Station {
                uuid: "u1".to_owned(),
                name: "Metrica Radio".to_owned(),
                country: "Berlin, Germany".to_owned(),
                countrycode: "DE".to_owned(),
                tags: "Electronic, Chillout".to_owned(),
                bitrate: 320,
                codec: "AAC".to_owned(),
                source: "radio".to_owned(),
                favorite: true,
            }),
            volume: 0.72,
            can: Can {
                previous: true,
                next: true,
            },
            sleep: None,
            update: None,
        });
        app.library.favorites = vec![
            Station {
                uuid: "f1".to_owned(),
                name: "Radio Paradise".to_owned(),
                country: "Santa Cruz, USA".to_owned(),
                countrycode: "US".to_owned(),
                tags: "Eclectic".to_owned(),
                bitrate: 320,
                favorite: true,
                ..Station::default()
            },
            Station {
                uuid: "f2".to_owned(),
                name: "KEXP 90.3 FM".to_owned(),
                country: "Seattle, USA".to_owned(),
                countrycode: "US".to_owned(),
                tags: "Alternative".to_owned(),
                bitrate: 192,
                favorite: true,
                ..Station::default()
            },
            Station {
                uuid: "f3".to_owned(),
                name: "FIP".to_owned(),
                country: "Paris, France".to_owned(),
                countrycode: "FR".to_owned(),
                tags: "Jazz".to_owned(),
                bitrate: 128,
                ..Station::default()
            },
        ];
        app.visualizer = VisualizerKind::Bars;
        for _ in 0..40 {
            app.viz.tick(0.066, None, true);
        }
        app
    }

    fn render(app: &App, width: u16, height: u16) -> Vec<String> {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("terminal");
        let theme = Theme::new(ThemeKind::OrbitDark, true, GlyphSet::Unicode);
        terminal
            .draw(|frame| draw(frame, app, &theme))
            .expect("draw");
        let buffer = terminal.backend().buffer();
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect()
    }

    #[test]
    fn render_demo_frame() {
        let width = std::env::var("COLS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(140u16);
        let height = std::env::var("ROWS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(38u16);
        for line in render(&demo_app(), width, height) {
            println!("{line}");
        }
    }

    #[test]
    fn mockup_regions_are_present() {
        let frame = render(&demo_app(), 140, 38).join("\n");
        assert!(frame.contains("OrbitFM"), "wordmark missing:\n{frame}");
        assert!(frame.contains("LIBRARY"), "sidebar missing:\n{frame}");
        assert!(frame.contains("NOW PLAYING"), "panel missing:\n{frame}");
        assert!(frame.contains("Modern Byte"), "branding missing:\n{frame}");
        assert!(frame.contains("Metrica Radio"));
        assert!(frame.contains("High Quality"));
        assert!(frame.contains("Radio Paradise"));
    }

    #[test]
    fn bars_use_subcell_eighth_blocks() {
        let frame = render(&demo_app(), 140, 38).join("\n");
        assert!(
            ["▁", "▂", "▃", "▄", "▅", "▆", "▇"]
                .iter()
                .any(|glyph| frame.contains(glyph)),
            "no sub-cell blocks in frame:\n{frame}"
        );
    }

    #[test]
    fn narrow_and_ascii_layouts_do_not_panic() {
        let backend = TestBackend::new(60, 18);
        let mut terminal = Terminal::new(backend).expect("terminal");
        let theme = Theme::new(ThemeKind::OrbitDark, false, GlyphSet::Ascii);
        terminal
            .draw(|frame| draw(frame, &demo_app(), &theme))
            .expect("draw");
        let _ = render(&demo_app(), 84, 24);
        let _ = render(&demo_app(), 100, 30);
    }

    #[test]
    fn compact_and_focus_presets_do_not_panic() {
        let mut app = demo_app();
        for preset in [
            LayoutPreset::Focus,
            LayoutPreset::Library,
            LayoutPreset::Minimal,
            LayoutPreset::Dashboard,
        ] {
            app.layout = preset;
            let _ = render(&app, 100, 30);
        }
    }
}
