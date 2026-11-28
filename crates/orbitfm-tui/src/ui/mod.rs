//! Отрисовка кадра: каркас, экраны, оверлеи.
//!
//! Современная компоновка: шапка, hero Now Playing, визуализатор как главная
//! сцена, контекстная боковая панель, подвал клавиш и строка статуса.
//! Отрисовщики используют только токены `Theme`.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::app::{App, CoreLink, Overlay, Screen, format_remaining, play_state};
use crate::model::{LayoutPreset, PlayState, Station};
use crate::text;
use crate::theme::Theme;
use crate::version;
use crate::visualizer;

/// Минимальный поддерживаемый размер (`docs/ui/tui-design-system.md` §3).
pub const MIN_WIDTH: u16 = 60;
pub const MIN_HEIGHT: u16 = 18;

/// Ширина контекстной боковой панели на широком экране.
const SIDE_WIDTH: u16 = 38;

/// Нарисовать полный кадр.
pub fn draw(frame: &mut Frame, app: &App, theme: &Theme) {
    let area = frame.area();
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        draw_too_small(frame, theme);
        return;
    }

    let [header, now, main, footer, status] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(2),
        Constraint::Min(8),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);

    draw_header(frame, header, app, theme);
    draw_now_playing(frame, now, app, theme);
    draw_main(frame, main, app, theme);
    draw_footer(frame, footer, app, theme);
    draw_status(frame, status, app, theme);

    if app.overlay != Overlay::None {
        draw_overlay(frame, area, app, theme);
    }
}

fn draw_header(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let state = play_state(app.status.as_ref());
    let (glyph, word, style) = if state == PlayState::Playing {
        (theme.glyphs.live(), " live", theme.playing)
    } else {
        (theme.glyphs.idle(), " idle", theme.muted)
    };
    let core = match &app.core {
        CoreLink::Live { version } => version.clone(),
        CoreLink::Connecting => "connecting".to_owned(),
        CoreLink::Disconnected { .. } => "offline".to_owned(),
    };

    let [left_area, right_area] =
        Layout::horizontal([Constraint::Min(1), Constraint::Length(30)]).areas(area);

    let left = Line::from(vec![
        Span::styled(" ORBITFM", theme.accent),
        Span::raw(" "),
        Span::styled(glyph, style),
        Span::styled(word, style),
    ]);

    let mut right_spans = Vec::new();
    if let Some(update) = app
        .status
        .as_ref()
        .and_then(|snapshot| snapshot.update.as_ref())
        && update.available
        && let Some(latest) = &update.latest
    {
        right_spans.push(Span::styled(format!("↑{latest} "), theme.warning));
    }
    right_spans.push(Span::styled(
        format!("tui {} · core {} ", version::short(), core),
        theme.muted,
    ));
    let right = Line::from(right_spans).alignment(Alignment::Right);

    frame.render_widget(Paragraph::new(left), left_area);
    frame.render_widget(Paragraph::new(right), right_area);
}

/// Hero-блок Now Playing: две строки без рамки, метаданные справа.
fn draw_now_playing(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let station = app
        .status
        .as_ref()
        .and_then(|snapshot| snapshot.current_station());
    let state = play_state(app.status.as_ref());
    let right_width = SIDE_WIDTH.min(area.width / 2).max(12);
    let [left_area, right_area] =
        Layout::horizontal([Constraint::Min(1), Constraint::Length(right_width)]).areas(area);

    let mut left = Vec::new();
    match station {
        Some(station) => {
            let name = text::clean(&station.name, left_area.width.saturating_sub(4) as usize);
            left.push(Line::from(vec![
                Span::styled(theme.glyphs.state(state), theme.status_style(state)),
                Span::raw(" "),
                Span::styled(name, theme.accent),
                Span::raw(" "),
                Span::styled(theme.glyphs.favorite(station.favorite), theme.favorite),
            ]));
            let tags = if station.tags.is_empty() {
                text::sanitize(&station.country)
            } else {
                text::clean(&station.tags, left_area.width.saturating_sub(2) as usize)
            };
            left.push(Line::from(Span::styled(tags, theme.muted)));
        }
        None => {
            left.push(Line::from(Span::styled("Nothing playing", theme.muted)));
            left.push(Line::from(Span::styled(
                "press / to search · f favorites · h history",
                theme.muted,
            )));
        }
    }

    let mut right = Vec::new();
    if let Some(station) = station {
        right.push(
            Line::from(Span::styled(meta_line(station), theme.muted)).alignment(Alignment::Right),
        );
    } else {
        right.push(Line::from("").alignment(Alignment::Right));
    }
    let mut volume = vec![
        Span::styled("vol ", theme.muted),
        Span::styled(volume_bar(app, theme), theme.text),
    ];
    if let Some(snapshot) = &app.status
        && let Some(sleep) = &snapshot.sleep
    {
        volume.push(Span::raw("  "));
        volume.push(Span::styled(
            format!("◷ {}", format_remaining(sleep.remaining_secs)),
            theme.warning,
        ));
    }
    right.push(Line::from(volume).alignment(Alignment::Right));

    frame.render_widget(Paragraph::new(left), left_area);
    frame.render_widget(Paragraph::new(right), right_area);
}

fn draw_main(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    if let Some(error) = &app.compat_error {
        let message = Paragraph::new(vec![
            Line::from(Span::styled("! core compatibility", theme.error)),
            Line::from(Span::styled(error.clone(), theme.muted)),
            Line::from(Span::styled(
                "update orbitfm-tui or the core before managing playback",
                theme.muted,
            )),
        ])
        .alignment(Alignment::Center)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(theme.border),
        );
        frame.render_widget(message, area);
        return;
    }

    if app.screen == Screen::Help {
        draw_help(frame, area, app, theme);
        return;
    }

    match app.layout {
        LayoutPreset::Desk => draw_desk(frame, area, app, theme),
        LayoutPreset::Focus => draw_visualizer(frame, area, app, theme),
        LayoutPreset::Library => draw_library(frame, area, app, theme),
        LayoutPreset::Minimal => draw_side(frame, area, app, theme),
        LayoutPreset::Dashboard => draw_dashboard(frame, area, app, theme),
    }
}

fn draw_desk(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    // Визуализатор — герой на всю ширину, список и карточка — снизу.
    let [viz, _spacer, bottom] = if area.height >= 16 {
        Layout::vertical([
            Constraint::Percentage(60),
            Constraint::Length(1),
            Constraint::Min(5),
        ])
        .areas(area)
    } else {
        Layout::vertical([
            Constraint::Min(4),
            Constraint::Length(0),
            Constraint::Min(3),
        ])
        .areas(area)
    };
    draw_visualizer(frame, viz, app, theme);
    let [list, details] =
        Layout::horizontal([Constraint::Percentage(62), Constraint::Percentage(38)]).areas(bottom);
    draw_active_list(frame, list, app, theme);
    draw_details(frame, details, app, theme);
}

/// Активный список экрана (на Now Playing — недавние станции).
fn active_list(app: &App) -> (&[Station], &'static str, Screen) {
    match app.screen {
        Screen::Search => (
            app.search
                .as_ref()
                .map_or(&[], |frame| frame.results.as_slice()),
            "Search",
            Screen::Search,
        ),
        Screen::Favorites => (&app.library.favorites, "Favorites", Screen::Favorites),
        Screen::History => (&app.library.history, "History", Screen::History),
        Screen::NowPlaying | Screen::Help => {
            (&app.library.favorites, "Favorites", Screen::Favorites)
        }
    }
}

fn draw_active_list(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let (stations, title, screen) = active_list(app);
    draw_list(frame, area, app, theme, title, stations, screen);
}

fn draw_library(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let [viz, lists] = Layout::vertical([Constraint::Length(6), Constraint::Min(5)]).areas(area);
    draw_visualizer(frame, viz, app, theme);
    let [favorites, history] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(lists);
    draw_list(
        frame,
        favorites,
        app,
        theme,
        "Favorites",
        &app.library.favorites,
        Screen::Favorites,
    );
    draw_list(
        frame,
        history,
        app,
        theme,
        "History",
        &app.library.history,
        Screen::History,
    );
}

fn draw_dashboard(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let [top, bottom] =
        Layout::vertical([Constraint::Percentage(58), Constraint::Percentage(42)]).areas(area);
    let [viz, details] =
        Layout::horizontal([Constraint::Percentage(62), Constraint::Percentage(38)]).areas(top);
    draw_visualizer(frame, viz, app, theme);
    draw_side(frame, details, app, theme);
    let [favorites, history] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(bottom);
    draw_list(
        frame,
        favorites,
        app,
        theme,
        "Favorites",
        &app.library.favorites,
        Screen::Favorites,
    );
    draw_list(
        frame,
        history,
        app,
        theme,
        "History",
        &app.library.history,
        Screen::History,
    );
}

fn draw_visualizer(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    if !app.visualizer_enabled {
        return;
    }
    visualizer::render(frame, area, app.visualizer, &app.viz, theme);
}

/// Контекстная боковая панель: список или карточка станции.
fn draw_side(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    match app.screen {
        Screen::Search => draw_list(
            frame,
            area,
            app,
            theme,
            "Search",
            app.active_list(),
            Screen::Search,
        ),
        Screen::Favorites => draw_list(
            frame,
            area,
            app,
            theme,
            "Favorites",
            &app.library.favorites,
            Screen::Favorites,
        ),
        Screen::History => draw_list(
            frame,
            area,
            app,
            theme,
            "History",
            &app.library.history,
            Screen::History,
        ),
        Screen::NowPlaying | Screen::Help => draw_details(frame, area, app, theme),
    }
}

fn draw_list(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    theme: &Theme,
    title: &str,
    stations: &[Station],
    screen: Screen,
) {
    if area.height < 2 || area.width < 8 {
        return;
    }
    let focused = app.screen == screen;
    let [title_area, list_area] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(area);

    let marker = if focused { "▸" } else { " " };
    let title_style = if focused { theme.accent } else { theme.label };
    let position = if stations.is_empty() {
        "0/0".to_owned()
    } else {
        format!("{}/{}", app.selection + 1, stations.len())
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!(" {marker} {title} "), title_style),
            Span::styled(position, theme.muted),
        ])),
        title_area,
    );

    let playing_uuid = app
        .status
        .as_ref()
        .and_then(|snapshot| snapshot.current_station())
        .map(|station| station.uuid.as_str());
    let mut lines: Vec<Line> = stations
        .iter()
        .enumerate()
        .map(|(index, station)| {
            station_row(
                station,
                focused && index == app.selection,
                playing_uuid,
                theme,
                list_area.width as usize,
            )
        })
        .collect();
    if lines.is_empty() {
        lines.push(Line::from(Span::styled("  nothing here yet", theme.muted)));
    }
    if let Some(search) = &app.search
        && let Some(error) = &search.error
        && screen == Screen::Search
    {
        lines.push(Line::from(Span::styled(
            format!("  ! {}", text::sanitize(error)),
            theme.error,
        )));
    }
    frame.render_widget(Paragraph::new(lines), list_area);
}

/// Карточка текущей станции для экрана Now Playing.
fn draw_details(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let [title_area, body_area] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(area);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(" ▸ Station", theme.accent))),
        title_area,
    );

    let Some(station) = app.status.as_ref().and_then(|s| s.current_station()) else {
        frame.render_widget(
            Paragraph::new(Span::styled("  nothing playing", theme.muted)),
            body_area,
        );
        return;
    };
    let width = area.width.saturating_sub(12) as usize;
    let mut lines = vec![
        Line::from(Span::styled(
            format!("  {}", text::clean(&station.name, width)),
            theme.text,
        )),
        detail_line("country", &text::sanitize(&station.country), theme),
        detail_line("codec", &text::sanitize(&station.codec), theme),
        detail_line("bitrate", &format!("{}k", station.bitrate), theme),
        detail_line("source", &text::sanitize(&station.source), theme),
        Line::from(vec![
            Span::styled("  favorite   ", theme.muted),
            Span::styled(if station.favorite { "yes" } else { "no" }, theme.favorite),
        ]),
    ];
    if !station.tags.is_empty() {
        lines.push(detail_line("tags", &text::sanitize(&station.tags), theme));
    }
    if let Some(sleep) = app.status.as_ref().and_then(|s| s.sleep.as_ref()) {
        lines.push(Line::from(vec![
            Span::styled("  sleep      ", theme.muted),
            Span::styled(format_remaining(sleep.remaining_secs), theme.warning),
        ]));
    }
    frame.render_widget(Paragraph::new(lines), body_area);
}

fn detail_line(label: &str, value: &str, theme: &Theme) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("  {label:<11}"), theme.muted),
        Span::styled(value.to_owned(), theme.text),
    ])
}

fn draw_help(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let core = match &app.core {
        CoreLink::Live { version } => version.clone(),
        CoreLink::Connecting => "connecting".to_owned(),
        CoreLink::Disconnected { message } => format!("offline ({})", text::sanitize(message)),
    };
    let lines = vec![
        Line::from(Span::styled(" ▸ Help", theme.accent)),
        help_line("j / k", "move selection", theme),
        help_line("enter", "play selected", theme),
        help_line("p / space", "play / pause", theme),
        help_line("s", "stop", theme),
        help_line("[ / ]", "previous / next", theme),
        help_line("+ / -", "volume", theme),
        help_line("/", "search", theme),
        help_line("f / h", "favorites / history", theme),
        help_line("a", "toggle favorite", theme),
        help_line("t / T", "sleep timer / clear", theme),
        help_line("v / V", "next visualizer / on-off", theme),
        help_line("l", "next layout preset", theme),
        help_line("M", "motion: full → reduced → off", theme),
        help_line("R", "reconnect", theme),
        help_line("q", "quit TUI (radio keeps playing)", theme),
        help_line("Q", "quit the core (confirm)", theme),
        Line::from(""),
        Line::from(Span::styled(
            format!(" tui {} · core {}", version::short(), core),
            theme.muted,
        )),
        Line::from(Span::styled(
            " v1: 20 library entries, no mouse, English labels",
            theme.label,
        )),
    ];
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_footer(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let hints = if app.search_editing {
        "type query · enter search · esc cancel"
    } else if app.screen == Screen::Help {
        "? / esc close · q quit"
    } else if app.screen == Screen::Search {
        "j/k move · enter play · a favorite · / search · esc back · q quit"
    } else if matches!(app.screen, Screen::Favorites | Screen::History) {
        "j/k move · enter play · a favorite · f/h switch · q quit"
    } else if area.width < 84 {
        "j/k move · enter play · / search · ? help · q quit"
    } else {
        "j/k move · enter play · p pause · s stop · v viz · l layout · M motion · ? help · q quit"
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(format!(" {hints}"), theme.label))),
        area,
    );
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
        Layout::horizontal([Constraint::Min(1), Constraint::Length(40)]).areas(area);
    let left = Line::from(vec![
        Span::styled(glyph, style),
        Span::raw(" "),
        Span::styled(state.word(), style),
        Span::raw("  "),
        Span::styled(
            text::truncate(&message, left_area.width.saturating_sub(14) as usize),
            theme.muted,
        ),
    ]);

    let theme_name = app
        .config_note
        .clone()
        .unwrap_or_else(|| theme.name.to_owned());
    let mut right_text = format!(
        "viz {} · {} · {theme_name}",
        app.visualizer.as_str(),
        app.motion.as_str()
    );
    if !theme.color {
        right_text.push_str(" (no color)");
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
            Line::from(Span::styled("enter apply · esc cancel", theme.muted)),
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
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(style)
        .title(Span::styled(
            if app.overlay == Overlay::QuitConfirm {
                " Quit OrbitFM? "
            } else {
                " Sleep "
            },
            style,
        ));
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

fn station_row(
    station: &Station,
    selected: bool,
    playing_uuid: Option<&str>,
    theme: &Theme,
    width: usize,
) -> Line<'static> {
    let marker = if playing_uuid == Some(station.uuid.as_str()) {
        theme.glyphs.state(PlayState::Playing)
    } else if selected {
        theme.glyphs.selection()
    } else {
        " "
    };
    let name = text::clean(&station.name, width.saturating_sub(18));
    Line::from(vec![
        Span::styled(marker.to_owned(), theme.accent),
        Span::raw(" "),
        Span::styled(name, if selected { theme.accent } else { theme.text }),
        Span::raw("  "),
        Span::styled(
            format!(
                "{} {:>4}k",
                text::sanitize(&station.countrycode),
                station.bitrate
            ),
            theme.muted,
        ),
        Span::raw(" "),
        Span::styled(
            theme.glyphs.favorite(station.favorite).to_owned(),
            theme.favorite,
        ),
    ])
}

fn meta_line(station: &Station) -> String {
    let parts = [
        text::sanitize(&station.countrycode),
        text::sanitize(&station.codec),
        format!("{}k", station.bitrate),
        text::sanitize(&station.source),
    ];
    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn volume_bar(app: &App, theme: &Theme) -> String {
    let percent = app
        .status
        .as_ref()
        .map_or(0, |snapshot| snapshot.volume_percent());
    let filled = (percent as usize * 12) / 100;
    format!(
        "{}{} {percent:>3}%",
        theme.glyphs.gauge_filled().repeat(filled),
        theme.glyphs.gauge_empty().repeat(12 - filled),
    )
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
        app.status = Some(StatusSnapshot {
            schema: 1,
            app: "orbitfm".to_owned(),
            version: "0.24.0-rc.1".to_owned(),
            state: "playing".to_owned(),
            station: Some(Station {
                uuid: "u1".to_owned(),
                name: "Radio Paradise".to_owned(),
                country: "United States".to_owned(),
                countrycode: "US".to_owned(),
                tags: "eclectic, chillout".to_owned(),
                bitrate: 320,
                codec: "AAC".to_owned(),
                source: "radio".to_owned(),
                favorite: true,
            }),
            volume: 0.7,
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
                name: "KEXP 90.3 FM".to_owned(),
                countrycode: "US".to_owned(),
                bitrate: 192,
                ..Station::default()
            },
            Station {
                uuid: "f2".to_owned(),
                name: "FIP".to_owned(),
                countrycode: "FR".to_owned(),
                bitrate: 128,
                ..Station::default()
            },
        ];
        app.visualizer = VisualizerKind::Bars;
        for _ in 0..60 {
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
            .unwrap_or(100u16);
        let height = std::env::var("ROWS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(30u16);
        for line in render(&demo_app(), width, height) {
            println!("{line}");
        }
    }

    #[test]
    fn bars_use_subcell_eighth_blocks() {
        let frame = render(&demo_app(), 100, 30).join("\n");
        // cava-стиль: хотя бы один восьмой блок, а не только полные █.
        assert!(
            ["▁", "▂", "▃", "▄", "▅", "▆", "▇"]
                .iter()
                .any(|glyph| frame.contains(glyph)),
            "no sub-cell blocks in frame:\n{frame}"
        );
    }

    #[test]
    fn footer_and_status_are_present() {
        let frame = render(&demo_app(), 100, 30).join("\n");
        assert!(frame.contains("q quit") || frame.contains("q quit TUI"));
        assert!(frame.contains("viz bars"));
        assert!(frame.contains("Radio Paradise"));
    }

    #[test]
    fn narrow_layout_does_not_panic() {
        let _ = render(&demo_app(), 60, 18);
        let _ = render(&demo_app(), 79, 20);
    }
}
