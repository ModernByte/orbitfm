//! Application Core: подсистемы и состояние, которые переживают закрытие окна.
//!
//! `Session` владеет аудио, гео, Radio Browser, MPRIS, треем, библиотекой и
//! настройками, а также всем долгоживущим состоянием. Он не знает про egui:
//! наружу session отдаёт [`Notice`] и [`UiIntent`], а решение открыть или закрыть
//! окно принимает presentation-слой (`src/app.rs`). Именно так скрытие остаётся
//! честным закрытием root-вьюпорта (ADR-0018), а воспроизведение, IPC, MPRIS и
//! трей продолжают работать.

pub(crate) mod commands;
pub(crate) mod companion;
pub(crate) mod economy;
pub(crate) mod heat;
pub(crate) mod markers;
pub(crate) mod notice;
pub(crate) mod park;
pub(crate) mod playback;
pub(crate) mod publish_gate;
pub(crate) mod search;
pub(crate) mod sleep;
pub(crate) mod stats;
pub(crate) mod stream_import;
pub(crate) mod tray;
pub(crate) mod window;
pub(crate) mod world;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use tokio::sync::{broadcast, mpsc};

use crate::audio::{AudioEngine, AudioEvent, PlaybackState};
use crate::geo::GeoService;
use crate::integration::wm::{self, Desktop};
use crate::ipc::{IpcRequest, SearchFeed, StatusFeed, WakeFn};
use crate::library::StationLibrary;
use crate::media::MediaControls;
use crate::render::GlobeCamera;
use crate::services::{RadioBrowserClient, Station};
use crate::settings::{
    AccentColor, Language, MotionReactivity, NetworkProfile, SettingsStore, SleepAction, ThemeMode,
};
use crate::station_filter::CountryFilterState;
use crate::stats::StatsStore;
use crate::text::single_line;
use crate::tray::{TrayHandle, TraySnapshot};
use crate::update::scheduler::UpdateScheduler;
use crate::update::{StatusUpdate, UpdateError, UpdateState, check_once};

use companion::CompanionSearchState;
use economy::EconomyState;
use markers::GlobeMarker;
pub(crate) use notice::{Notice, NoticeKey};
pub(crate) use park::ParkOutcome;
use playback::PendingPlay;
pub(crate) use playback::StationStartError;
use publish_gate::PublishGate;
use search::{MapLayerState, SearchState};
use stream_import::PendingStream;
pub(crate) use window::{
    RootSurface, SettingsCategory, SettingsSize, UiIntent, WINDOW_TITLE, WindowMode, WindowState,
};
use world::WorldBaseline;

/// Вкладка панели библиотеки: какой список сейчас видимый.
///
/// Определяет очередь для `previous`/`next` (MPRIS, клавиатура, трей).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum LibraryTab {
    /// Результат текущего поиска или выбранной страны.
    #[default]
    Results,
    Favorites,
    History,
}

/// Разделяемое с фоновыми задачами пробуждение GUI-цикла.
///
/// Presentation-слой кладёт в слот замыкание, зовущее `Context::request_repaint`,
/// и убирает его при закрытии окна. Ядро работает с ним как с `WakeFn`, поэтому
/// про egui ничего не знает.
#[derive(Clone, Default)]
pub(crate) struct WakeHandle {
    notifier: Arc<Mutex<Option<Notifier>>>,
}

/// Замыкание пробуждения: тот же контракт, что у `WakeFn`, но без фоновых задач.
type Notifier = Arc<dyn Fn() + Send + Sync>;

impl WakeHandle {
    pub(crate) fn install(&self, notifier: impl Fn() + Send + Sync + 'static) {
        if let Ok(mut slot) = self.notifier.lock() {
            *slot = Some(Arc::new(notifier));
        }
    }

    /// Слот пуст без окна: пробуждать нечего, события читаются из очередей напрямую.
    pub(crate) fn clear(&self) {
        if let Ok(mut slot) = self.notifier.lock() {
            *slot = None;
        }
    }

    pub(crate) fn waker(&self) -> WakeFn {
        let notifier = Arc::clone(&self.notifier);
        Arc::new(move || {
            if let Ok(slot) = notifier.lock()
                && let Some(notifier) = slot.as_ref()
            {
                notifier();
            }
        })
    }
}

/// Подсистемы, создаваемые в `main` и передаваемые в Core.
pub(crate) struct AppServices {
    pub(crate) audio: AudioEngine,
    pub(crate) geo: GeoService,
    pub(crate) radio: RadioBrowserClient,
    pub(crate) media: Option<MediaControls>,
    pub(crate) tray: Option<TrayHandle>,
    pub(crate) library: StationLibrary,
    /// Счётчики прослушанного (ADR-0049): отдельный приватный файл, не часть
    /// переносимой библиотеки.
    pub(crate) stats: StatsStore,
    pub(crate) settings: SettingsStore,
    /// Публикация полного кадра подписчикам `events` (ADR-0039).
    pub(crate) status: StatusFeed,
    /// Публикация кадров `search` для попапа (ADR-0039, ревизия 0.16).
    pub(crate) search: SearchFeed,
    pub(crate) runtime: tokio::runtime::Handle,
}

/// Ядро приложения: подсистемы + состояние, живущее между показами окна.
pub(crate) struct Session {
    pub(crate) audio: AudioEngine,
    pub(crate) audio_events: broadcast::Receiver<AudioEvent>,
    pub(crate) commands: mpsc::Receiver<IpcRequest>,
    pub(crate) geo: GeoService,
    pub(crate) radio: RadioBrowserClient,
    pub(crate) media: Option<MediaControls>,
    pub(crate) tray: Option<TrayHandle>,
    pub(crate) library: StationLibrary,
    pub(crate) stats: StatsStore,
    /// Отрезок эфира, которому принадлежат засчитанные секунды (ADR-0049 § 1):
    /// считается только `Playing`, поэтому отрезок живёт, пока играет та же
    /// станция, а `stats::Segment` хранит и станцию, и часы с остатком.
    pub(crate) stats_segment: stats::Segment,
    pub(crate) settings: SettingsStore,
    pub(crate) runtime: tokio::runtime::Handle,
    pub(crate) wake: WakeHandle,

    pub(crate) globe_camera: GlobeCamera,
    /// Пользовательский переключатель cava-визуализатора и кольца.
    pub(crate) visualizer_enabled: bool,
    /// Идёт ли аудио-анализ сейчас: визуализатор или движение глобуса.
    pub(crate) spectrum_enabled: bool,
    /// Разрешённый язык интерфейса: `System` из настроек уже развёрнут (ADR-0030).
    pub(crate) language: Language,
    pub(crate) current_url: Option<String>,
    pub(crate) current_station: Option<Station>,
    /// UUID станции, выбранной в интерфейсе: строка списка и маркер глобуса
    /// показывают одно и то же выделение (ADR-0036).
    pub(crate) selected_station: Option<String>,
    /// Разовая просьба панели прокрутить строку в центр: клик по маркеру
    /// выбирает станцию, которой может не быть на экране.
    pub(crate) reveal_station: Option<String>,
    pub(crate) search: SearchState,
    /// Адаптация к плохой сети: буфер и fallback по битрейту (ADR-0043).
    pub(crate) economy: EconomyState,
    /// Поиск попапа: своё поколение и выдача, не связанные с панелью окна.
    pub(crate) companion: CompanionSearchState,
    /// Незавершённый `play-url`: ответ клиенту ждёт сетевой резолвер.
    pub(crate) pending_stream: Option<PendingStream>,
    /// Незнакомый `play <uuid>` резолвится в фоне (ADR-0063).
    pub(crate) pending_play: Option<PendingPlay>,
    pub(crate) markers: Vec<GlobeMarker>,
    /// Слой карты глобуса: гео-станции выбранной страны/жанра (ADR-0065).
    pub(crate) map_layer: MapLayerState,
    /// Глобальный снимок Radio Browser: счётчики стран и мировой топ для
    /// тепловой карты (ADR-0035).
    pub(crate) world: WorldBaseline,
    pub(crate) library_tab: LibraryTab,
    pub(crate) country_filter: CountryFilterState,
    pub(crate) panel_open: bool,
    /// Открыто ли модальное окно настроек (ADR-0031).
    pub(crate) settings_open: bool,
    /// Открыт ли мастер первого запуска (ADR-0041).
    pub(crate) onboarding_open: bool,
    /// Окружение, определённое на старте для шага «Окружение и окно».
    pub(crate) onboarding_desktop: Desktop,
    /// Громкость, изменённая перетаскиванием, но ещё не записанная на диск.
    pub(crate) pending_volume: Option<f64>,
    /// Таймер сна: дедлайн и выбранная длительность (ADR-0046).
    pub(crate) sleep: sleep::SleepTimer,
    /// Идёт плавное затухание звука перед стопом (ADR-0056).
    pub(crate) sleep_fading: bool,
    /// Лок сна на время таймера; `Drop` снимает его (ADR-0054).
    pub(crate) sleep_inhibition: Option<crate::power::InhibitionGuard>,
    /// Почему лок не взят: показывается в настройках вместо `Unavailable`
    /// (ADR-0054 §3).
    pub(crate) sleep_inhibition_detail: Option<String>,
    /// Попытка взять лок уже провалилась в текущем состоянии: не повторяем её
    /// на каждом тике, пока не сменится таймер, настройка или состояние эфира.
    pub(crate) sleep_inhibition_failed: bool,
    /// Открыто окно предупреждения таймера сна (ADR-0058).
    pub(crate) sleep_warning_open: bool,
    /// Единичное действие после предупреждения: Cancel выставляет `Nothing` и
    /// действует до следующего включения таймера (ADR-0058).
    pub(crate) sleep_action_once: Option<SleepAction>,
    pub(crate) show_help: bool,
    pub(crate) window: WindowState,
    pub(crate) notices: VecDeque<Notice>,
    /// Последний опубликованный треем снимок: повторная публикация
    /// блокировала бы поток трея dbus-ответом без всякой надобности
    /// (ADR-0020, п. 4).
    pub(crate) tray_snapshot: Option<TraySnapshot>,
    /// Публикатор кадров `events` (ADR-0039).
    pub(crate) status: StatusFeed,
    /// Публикатор кадров `search` для подписок `events`.
    pub(crate) search_feed: SearchFeed,
    /// Вердикты яруса 2 для ссылок, уходящих в MPRIS/SMTC/Now Playing
    /// (ADR-0025, п. 12).
    pub(crate) publish_gate: PublishGate,
    /// Планировщик фоновых проверок обновлений (ADR-0067 §5).
    update_scheduler: UpdateScheduler,
    /// Последний результат проверки для `status` (ADR-0067).
    update_state: UpdateState,
    /// Идущая проверка: канал её результата.
    update_rx: Option<mpsc::UnboundedReceiver<Result<UpdateState, UpdateError>>>,
    /// Проверка сейчас в полёте.
    update_inflight: bool,
    /// Версия, для которой автоустановка уже запускалась (без повторов).
    update_installed_for: Option<String>,
}

impl Session {
    pub(crate) fn new(
        commands: mpsc::Receiver<IpcRequest>,
        wake: WakeHandle,
        services: AppServices,
    ) -> Self {
        let AppServices {
            mut audio,
            geo,
            radio,
            media,
            tray,
            library,
            stats,
            settings,
            status,
            search,
            runtime,
        } = services;
        let stored = settings.settings();
        if let Err(err) = runtime.block_on(audio.set_volume(stored.volume)) {
            tracing::warn!(error = %err, "не удалось восстановить громкость из настроек");
        }
        let audio_events = audio.subscribe();
        let visualizer_enabled = stored.visualizer_enabled;
        let spectrum_enabled = audio.spectrum_enabled();
        let language = stored.language.resolve();
        let show_help = stored.help_visible;
        let onboarding_open = !settings.existed_at_load() && !stored.onboarding_done;
        let onboarding_desktop = Desktop::detect();
        let publish_gate = PublishGate::new(runtime.clone(), wake.clone());
        let update_state = UpdateState::new(
            stored.update_channel,
            env!("CARGO_PKG_VERSION")
                .parse()
                .expect("CARGO_PKG_VERSION — semver"),
        );
        let update_scheduler = UpdateScheduler::new(stored.update_check, Instant::now());
        let mut session = Self {
            audio,
            audio_events,
            commands,
            geo,
            radio,
            media,
            tray,
            library,
            stats,
            stats_segment: stats::Segment::default(),
            settings,
            runtime,
            wake,
            globe_camera: GlobeCamera::default(),
            visualizer_enabled,
            spectrum_enabled,
            language,
            current_url: None,
            current_station: None,
            selected_station: None,
            reveal_station: None,
            search: SearchState::default(),
            economy: EconomyState::default(),
            companion: CompanionSearchState::default(),
            pending_stream: None,
            pending_play: None,
            markers: Vec::new(),
            map_layer: MapLayerState::default(),
            world: WorldBaseline::default(),
            library_tab: LibraryTab::default(),
            country_filter: CountryFilterState::default(),
            panel_open: true,
            settings_open: false,
            onboarding_open,
            onboarding_desktop,
            pending_volume: None,
            sleep: sleep::SleepTimer::default(),
            sleep_fading: false,
            sleep_warning_open: false,
            sleep_action_once: None,
            sleep_inhibition: None,
            sleep_inhibition_detail: None,
            sleep_inhibition_failed: false,
            show_help,
            window: WindowState::shown(),
            notices: VecDeque::new(),
            tray_snapshot: None,
            status,
            search_feed: search,
            publish_gate,
            update_scheduler,
            update_state,
            update_rx: None,
            update_inflight: false,
            update_installed_for: None,
        };
        // Последний снимок подставляется до первого сетевого запроса: карта
        // не остаётся пустой, пока каталог отвечает (ADR-0043).
        session.load_snapshot();
        // Снимок мира уходит в фон сразу: карта стран должна закраситься до
        // первого выбора в панели.
        session.start_world();
        // Первый кадр публикуется до появления окна: подписка `events`,
        // пришедшая на старте, получает snapshot, а не ждёт кадра UI (ADR-0039).
        session.publish_status();
        // Неразбираемый `stats.json` — тост один раз при старте: счётчики
        // начались с нуля, воспроизведению это не мешает (ADR-0049 § 2).
        if session.stats_damaged() {
            session.notify_error(NoticeKey::StatsDamaged);
        }
        // Повреждённые `library.json` и `settings.json` уже отодвинуты в
        // карантин (ADR-0062): пользователь должен увидеть, почему данные
        // начались с нуля, а не искать причину в тишине.
        if session.library.damaged_at_load() {
            let detail = session
                .library
                .quarantined_path()
                .map(|path| path.display().to_string());
            match detail {
                Some(detail) => session.notify_error_detail(NoticeKey::LibraryDamaged, detail),
                None => session.notify_error(NoticeKey::LibraryDamaged),
            }
        }
        if session.settings.damaged_at_load() {
            let detail = session
                .settings
                .quarantined_path()
                .map(|path| path.display().to_string());
            match detail {
                Some(detail) => session.notify_error_detail(NoticeKey::SettingsDamaged, detail),
                None => session.notify_error(NoticeKey::SettingsDamaged),
            }
        }
        session
    }

    /// Один кадр фонового обслуживания: вызывается UI-циклом при открытом окне.
    pub(crate) fn tick(&mut self) {
        self.poll_sleep_events();
        self.sync_inhibition();
        self.poll_stats();
        self.process_audio_events();
        self.poll_economy();
        self.process_commands();
        self.poll_play_lookup();
        self.process_media_commands();
        self.process_tray_commands();
        self.poll_search();
        self.poll_map_layer();
        self.poll_companion_search();
        self.poll_stream_import();
        self.poll_roulette();
        self.poll_world();
        self.start_world();
        self.sync_media();
        self.sync_tray();
        self.spectrum_enabled = self.audio.spectrum_enabled();
        self.poll_update(Instant::now(), None);
        self.publish_status();
    }

    /// Фоновая проверка обновлений: забрать результат и запустить по расписанию.
    fn poll_update(&mut self, now: Instant, incoming: Option<Result<UpdateState, UpdateError>>) {
        let outcome =
            incoming.or_else(|| self.update_rx.as_mut().and_then(|rx| rx.try_recv().ok()));
        if self.update_inflight
            && let Some(outcome) = outcome
        {
            if let Ok(state) = outcome {
                self.update_state = state;
            }
            self.update_inflight = false;
            self.update_rx = None;
            self.update_scheduler.mark_checked(now);
            self.maybe_auto_install();
        }
        if !self.update_inflight && self.update_scheduler.due(now, self.network_profile()) {
            self.start_update_check();
        }
    }

    /// Автоустановка при разрешении: только AppImage и не в экономии трафика.
    /// Замена применится при следующем запуске; ошибки — только в лог.
    fn maybe_auto_install(&mut self) {
        if !self.settings.settings().update_auto_install {
            return;
        }
        if self.network_profile() != NetworkProfile::Unlimited {
            return;
        }
        if !self.update_state.available() || !crate::update::install::is_appimage() {
            return;
        }
        let Some(release) = self.update_state.latest.clone() else {
            return;
        };
        let version = release.version.to_string();
        if self.update_installed_for.as_deref() == Some(version.as_str()) {
            return;
        }
        let Some(target) = crate::update::install::installed_path() else {
            return;
        };
        self.update_installed_for = Some(version);
        self.runtime.spawn(async move {
            let Ok(client) = crate::update::install::download_client() else {
                return;
            };
            match crate::update::install::install(&release, &target, &client).await {
                Ok(()) => {
                    tracing::info!("обновление установлено; применится при следующем запуске");
                }
                Err(error) => tracing::warn!(%error, "не удалось установить обновление"),
            }
        });
    }

    /// Запустить одиночную проверку в фоне.
    fn start_update_check(&mut self) {
        let (sender, receiver) = mpsc::unbounded_channel();
        self.update_rx = Some(receiver);
        self.update_inflight = true;
        let channel = self.settings.settings().update_channel;
        let current = self.update_state.current.clone();
        self.runtime.spawn(async move {
            let _ = sender.send(check_once(channel, current).await);
        });
    }

    /// Ближайший момент проверки для парковки; `None` — ждать нечего.
    fn update_deadline(&self) -> Option<Instant> {
        if self.update_inflight {
            return None;
        }
        self.update_scheduler.next_at()
    }

    pub(crate) fn take_intent(&mut self) -> Option<UiIntent> {
        self.window.take_intent()
    }

    /// Забирает очередь сообщений: UI показывает их тостами.
    pub(crate) fn take_notices(&mut self) -> VecDeque<Notice> {
        std::mem::take(&mut self.notices)
    }

    pub(crate) fn notify_info(&mut self, key: NoticeKey) {
        self.notices.push_back(Notice::Info(key));
    }

    pub(crate) fn notify_error(&mut self, key: NoticeKey) {
        self.notices.push_back(Notice::Error { key, detail: None });
    }

    /// Ошибка с технической подробностью: `detail` не переводится (ADR-0030).
    pub(crate) fn notify_error_detail(&mut self, key: NoticeKey, detail: impl Into<String>) {
        self.notices.push_back(Notice::Error {
            key,
            detail: Some(detail.into()),
        });
    }

    /// Язык, на котором UI рисует строки. `language` уже разрешён при старте
    /// и при каждой смене настройки, поэтому `System` здесь не встречается.
    pub(crate) fn effective_language(&self) -> Language {
        self.language
    }

    /// Текущий профиль сети (ADR-0048): его читают мир, поиск и presentation.
    pub(crate) fn network_profile(&self) -> NetworkProfile {
        self.settings.settings().network_profile
    }
}

/// Откуда пришёл запрос на открытие настроек (ADR-0053).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsOrigin {
    /// Стол виден (UI-пасс есть): настройки станут immediate-потомком текущего окна.
    Desk,
    /// Процесс припаркован (стол скрыт): откроется отдельное окно настроек.
    Parked,
}

impl Session {
    /// Открывает окно настроек; в Listening его нет (ADR-0031).
    /// При `SettingsOrigin::Desk` не вызывает `show()` — immediate viewport
    /// нарисует настройки в текущем кадре UI-пасса. При `SettingsOrigin::Parked`
    /// устанавливает намерение `UiIntent::Settings`, чтобы `park()` открыл
    /// отдельное окно настроек.
    pub(crate) fn open_settings(&mut self, origin: SettingsOrigin) {
        if self.window.mode == WindowMode::Listening {
            self.set_window_mode(WindowMode::Overlay);
        }
        self.settings_open = true;
        match origin {
            SettingsOrigin::Desk => {
                // UI-пасс есть: immediate viewport нарисует настройки в этом кадре.
                // `show()` не вызываем — окно и так открыто.
            }
            SettingsOrigin::Parked => {
                // Нет UI-пасса: парковка откроет окно настроек.
                // Размер по умолчанию — Medium (категория Appearance).
                self.window.surface = RootSurface::Settings(SettingsSize::Medium);
                self.window.request_settings();
            }
        }
    }

    pub(crate) fn close_settings(&mut self) {
        self.settings_open = false;
        // Поверхность возвращается к столу: следующее окно — Desk.
        self.window.surface = RootSurface::Desk(self.window.mode);
        // Подписчики `events` видят `settings_open: false` сразу, не дожидаясь
        // следующего кадра или события парковки (ADR-0039, ADR-0053).
        self.publish_status();
    }

    /// Мастер первого запуска (ADR-0041): показывается только на чистом профиле.
    pub(crate) fn onboarding_open(&self) -> bool {
        self.onboarding_open
    }

    pub(crate) fn onboarding_desktop(&self) -> Desktop {
        self.onboarding_desktop
    }

    /// Завершение или пропуск мастера: отметка сохраняется атомарно.
    pub(crate) fn finish_onboarding(&mut self) -> Result<(), String> {
        self.onboarding_open = false;
        self.settings
            .set_onboarding_done()
            .map_err(|err| err.to_string())
    }

    /// Правила окна на время сеанса; конфиги пользователя не меняются.
    pub(crate) fn apply_window_rules(&self) -> Result<(), String> {
        match self.onboarding_desktop.runtime_rules() {
            wm::RuntimeRules::Hyprland => wm::apply_hyprland_rules(),
            wm::RuntimeRules::Snippet(_) | wm::RuntimeRules::Unsupported => {
                Err("runtime-правила для этого окружения недоступны".to_owned())
            }
        }
    }

    pub(crate) fn toggle_settings(&mut self) {
        if self.settings_open {
            self.close_settings();
        } else {
            // `toggle_settings` вызывается из UI (ToggleSettings), так что UI-пасс есть.
            self.open_settings(SettingsOrigin::Desk);
        }
    }

    /// Показ окна: `launch` вызывает перед каждым прогоном UI.
    pub(crate) fn begin_window(&mut self, surface: RootSurface, size: [f32; 2]) {
        self.window.begin(surface, size);
        self.publish_status();
    }

    /// Закрытие root-вьюпорта: окно скрыто, процесс и воспроизведение живы.
    pub(crate) fn end_window(&mut self) {
        self.window.end();
        self.wake.clear();
        self.flush_pending_volume();
        self.sync_media();
        self.sync_tray();
        self.publish_status();
    }

    pub(crate) fn set_window_size(&mut self, size: [f32; 2]) {
        self.window.remember_size(size);
    }

    /// Размер для `ViewportBuilder` нового окна (ADR-0021 п. 4).
    pub(crate) fn restore_size(&self) -> [f32; 2] {
        self.window.restore_size()
    }

    /// Минимум для `ViewportBuilder` нового окна (ADR-0021 п. 4).
    pub(crate) fn window_min_size(&self) -> [f32; 2] {
        self.window.surface.min_size()
    }

    /// Какая поверхность открыта в текущем прогоне: стол или настройки.
    pub(crate) fn root_surface(&self) -> RootSurface {
        self.window.surface
    }

    pub(crate) fn window_mode(&self) -> WindowMode {
        self.window.mode
    }

    /// Эффективная реактивность движения: Reduce motion и режим окна (ADR-0028).
    pub(crate) fn motion_reactivity(&self) -> MotionReactivity {
        let settings = self.settings.settings();
        if settings.reduce_motion {
            return MotionReactivity::Off;
        }
        match self.window.mode {
            WindowMode::Focus => settings.motion,
            WindowMode::Overlay => settings.motion.capped(MotionReactivity::Low),
            WindowMode::Listening | WindowMode::Panel => MotionReactivity::Off,
        }
    }

    /// Нужен ли аудио-анализ: окно открыто и его потребляет визуализатор
    /// или движение глобуса. В простое без окна анализ не нужен никому.
    pub(crate) fn analysis_needed(&self) -> bool {
        let settings = self.settings.settings();
        analysis_required(
            self.window.visible,
            self.visualizer_enabled,
            settings.motion,
            settings.reduce_motion,
        )
    }

    /// Меняет режим и гарантирует, что окно будет видно: в `Focus`-раскладке
    /// капсула бессмысленна, поэтому `mode <режим>` показывает окно.
    pub(crate) fn set_window_mode(&mut self, mode: WindowMode) {
        self.window.set_mode(mode);
    }

    /// Переключатель-выпадающий (ADR-0033): открытая поверхность режима `mode`
    /// закрывается, любой другой режим переключается на него и показывается.
    /// Зовётся командой `panel` (бар-виджет) и командой `overlay` (CLI).
    pub(crate) fn toggle_dropdown(&mut self, mode: WindowMode) {
        self.window.toggle_dropdown(mode);
    }

    /// `true`, если смена режима требует нового прогона UI-цикла (ADR-0021 п. 3).
    pub(crate) fn take_reopen(&mut self) -> bool {
        self.window.take_reopen()
    }

    pub(crate) fn hide(&mut self) {
        self.window.hide();
    }

    /// Headless-сервис: окна нет и не будет. Статус и трей должны видеть
    /// скрытое окно, а не «видимое» по умолчанию (ADR-0047 рев. 4).
    pub(crate) fn mark_headless(&mut self) {
        self.window.mark_hidden();
    }

    pub(crate) fn show(&mut self) {
        self.window.show();
    }

    pub(crate) fn toggle(&mut self) {
        self.window.toggle();
    }

    pub(crate) fn quit(&mut self) {
        self.window.quit();
        // Выход снимает лок сна сразу, не дожидаясь `Drop` в конце процесса
        // (ADR-0054 §4). `sync_inhibition` видит `quitting` и не берёт новый.
        self.sync_inhibition();
    }

    pub(crate) fn is_quitting(&self) -> bool {
        self.window.is_quitting()
    }

    /// Идёт ли пересоздание окна из-за смены режима: на macOS такой
    /// `close_requested` отменять нельзя (ADR-0026).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn is_reopening(&self) -> bool {
        self.window.is_reopening()
    }

    /// Видимо ли окно пользователю: на macOS скрытое окно продолжает жить,
    /// поэтому одного признака закрытого вьюпорта недостаточно (ADR-0026).
    pub(crate) fn window_visible(&self) -> bool {
        self.window.visible
    }

    /// Окно спрятано без закрытия root-вьюпорта (macOS): настройки закрываются,
    /// незаписанная громкость фиксируется, анализ и витрины обновляются сразу,
    /// не дожидаясь кадра (ADR-0026).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn mark_hidden(&mut self) {
        self.window.mark_hidden();
        self.close_settings();
        self.flush_pending_volume();
        self.settle_analysis();
        self.sync_media();
        self.sync_tray();
        self.publish_status();
    }

    /// Окно снова видимо: анализ возвращается, витрины отражают показ.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn mark_shown(&mut self) {
        self.window.mark_shown();
        self.settle_analysis();
        self.sync_media();
        self.sync_tray();
        self.publish_status();
    }

    /// Создаёт macOS-иконку в строке меню, когда run loop уже запущен
    /// (требование `tray-icon`, ADR-0026). На других платформах и без фичи
    /// `tray` — no-op.
    pub(crate) fn attach_tray(&mut self) {
        #[cfg(all(target_os = "macos", feature = "tray"))]
        {
            let Some(tray) = self.tray.as_mut() else {
                return;
            };
            if tray.attach() {
                return;
            }
            tracing::warn!("не удалось создать элемент строки меню, продолжаем без трея");
            self.tray = None;
            self.tray_snapshot = None;
        }
    }

    /// Станция, которая сейчас в эфире: `None` для остановки и ошибки.
    fn active_station(&self) -> Option<&Station> {
        match self.audio.state() {
            PlaybackState::Stopped | PlaybackState::Error(_) => None,
            _ => self.current_station.as_ref(),
        }
    }

    /// Строка ответа на IPC-команду `status`.
    pub(crate) fn status_text(&self) -> String {
        format_status(
            &self.audio.state(),
            self.audio.volume(),
            self.window.visible,
            self.window.mode,
            self.active_station(),
        )
    }

    /// Ответ на IPC-команду `status --json` (ADR-0037): одна строка JSON,
    /// схема 1. Поля только добавляются; удаление и переименование — schema 2.
    pub(crate) fn status_json(&self) -> String {
        let station = self.active_station();
        let favorite =
            station.is_some_and(|station| self.library.is_favorite(&station.stationuuid));
        let (can_previous, can_next) = self.skip_availability();
        let sleep =
            self.sleep_minutes()
                .zip(self.sleep_display_seconds())
                .map(|(minutes, remaining)| {
                    let settings = self.settings.settings();
                    let inhibited = self.sleep_inhibition.is_some();
                    StatusSleep {
                        minutes,
                        remaining_secs: remaining,
                        inhibited,
                        action: settings.sleep_action.as_str(),
                        warning: settings.sleep_warning,
                        fade_seconds: settings.sleep_fade_seconds,
                    }
                });
        let mut payload = build_status_payload(
            &self.audio.state(),
            self.audio.volume(),
            self.window.visible,
            self.window.mode,
            station,
            self.settings.settings().theme,
            self.settings.settings().accent,
            self.network_profile(),
            self.language,
            can_previous,
            can_next,
            favorite,
            sleep,
            self.settings_open,
        );
        payload.update = Some(self.update_state.status());
        serde_json::to_string(&payload).unwrap_or_else(|err| format!("error {err}"))
    }

    /// Публикует полный кадр подписчикам `events` (ADR-0039). Повтор кадра
    /// не будит клиентов, поэтому вызов безопасен на каждом тике UI.
    pub(crate) fn publish_status(&self) {
        self.status.publish(self.status_json());
    }
}

fn analysis_required(
    window_visible: bool,
    visualizer_enabled: bool,
    motion: MotionReactivity,
    reduce_motion: bool,
) -> bool {
    window_visible && (visualizer_enabled || (motion.is_enabled() && !reduce_motion))
}

fn format_status(
    state: &PlaybackState,
    volume: f64,
    window_visible: bool,
    mode: WindowMode,
    station: Option<&Station>,
) -> String {
    let window = if window_visible { "visible" } else { "hidden" };
    let mut status = format!("status {}", state.as_str());
    if let Some(station) = station {
        status.push_str("\nstationuuid ");
        status.push_str(&single_line(&station.stationuuid));
        status.push_str("\nname ");
        status.push_str(&single_line(&station.name));
    }
    status.push_str(&format!(
        "\nvolume {volume:.2}\nwindow {window}\nmode {}",
        mode.as_str()
    ));
    status
}

/// Версия схемы `status --json` (ADR-0037). Растёт только при удалении или
/// переименовании полей; добавление полей её не меняет.
pub(crate) const STATUS_SCHEMA: u32 = 1;

/// Машиночитаемый снимок состояния для плагинов оболочек и бар-виджетов.
#[derive(Debug, serde::Serialize)]
struct StatusPayload {
    schema: u32,
    app: &'static str,
    version: &'static str,
    state: &'static str,
    station: Option<StatusStation>,
    volume: f64,
    window: StatusWindow,
    theme: &'static str,
    accent: &'static str,
    /// Профиль сети (ADR-0048): аддитивное поле схемы 1.
    network: &'static str,
    language: &'static str,
    can: StatusCan,
    /// Активный таймер сна: `null`, когда таймер выключен (ADR-0046).
    sleep: Option<StatusSleep>,
    /// Окно настроек открыто (ADR-0053).
    settings_open: bool,
    /// Проверка обновлений (ADR-0067): аддитивное поле схемы 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    update: Option<StatusUpdate>,
    ui: StatusUi,
}

#[derive(Debug, serde::Serialize)]
struct StatusSleep {
    minutes: u16,
    remaining_secs: u64,
    /// ОС удерживается от сна (ADR-0054).
    inhibited: bool,
    /// Действие после остановки эфира (ADR-0055).
    action: &'static str,
    /// Окно предупреждения включено (ADR-0058).
    warning: bool,
    /// Длительность затухания, секунды (ADR-0056).
    fade_seconds: u16,
}

#[derive(Debug, serde::Serialize)]
struct StatusStation {
    uuid: String,
    name: String,
    country: String,
    countrycode: String,
    tags: String,
    favicon: Option<String>,
    homepage: Option<String>,
    bitrate: u32,
    codec: String,
    source: &'static str,
    favorite: bool,
}

impl StatusStation {
    fn new(station: &Station, favorite: bool) -> Self {
        // Метаданные недоверенные: управляющие символы не должны дойти ни до
        // терминала (bar-виджеты), ни до QML/JS панелей.
        Self {
            uuid: single_line(&station.stationuuid),
            name: single_line(&station.name),
            country: single_line(&station.country),
            countrycode: single_line(&station.countrycode),
            tags: single_line(&station.tags),
            favicon: station.favicon.as_deref().map(single_line),
            homepage: station.homepage.as_deref().map(single_line),
            bitrate: station.bitrate,
            codec: single_line(&station.codec),
            source: station.source.as_str(),
            favorite,
        }
    }
}

#[derive(Debug, serde::Serialize)]
struct StatusWindow {
    visible: bool,
    mode: &'static str,
}

#[derive(Debug, serde::Serialize)]
struct StatusCan {
    previous: bool,
    next: bool,
}

/// Локализованные подписи из `i18n::catalog`: QML/JS не дублируют каталог
/// на 16 языках (ADR-0037).
#[derive(Debug, serde::Serialize)]
struct StatusUi {
    play_pause: &'static str,
    stop: &'static str,
    previous: &'static str,
    next: &'static str,
    radio_roulette: &'static str,
    settings: &'static str,
    show_window: &'static str,
    hide_window: &'static str,
    nothing_playing: &'static str,
    volume_up: &'static str,
    volume_down: &'static str,
    search: &'static str,
    no_match: &'static str,
    retry: &'static str,
    close: &'static str,
    favorites: &'static str,
    history: &'static str,
    play_this_page: &'static str,
    no_audio: &'static str,
    importing: &'static str,
    stream_rejected: &'static str,
    add_favorite: &'static str,
    remove_favorite: &'static str,
    now_playing: &'static str,
    volume: &'static str,
    theme: &'static str,
    theme_system: &'static str,
    theme_dark: &'static str,
    theme_light: &'static str,
    sleep_timer: &'static str,
    sleep_off: &'static str,
    /// Шаблон варианта: `{minutes}` подставляет число минут.
    sleep_minutes: &'static str,
    about_station: &'static str,
    open_homepage: &'static str,
    state_playing: &'static str,
    state_paused: &'static str,
    state_buffering: &'static str,
    state_reconnecting: &'static str,
    state_stopped: &'static str,
    state_error: &'static str,
}

impl StatusUi {
    fn new(language: Language) -> Self {
        let catalog = crate::i18n::catalog(language);
        let tray = &catalog.tray;
        let common = &catalog.common;
        Self {
            play_pause: tray.play_pause,
            stop: tray.stop,
            previous: tray.previous,
            next: tray.next,
            radio_roulette: tray.radio_roulette,
            settings: tray.settings,
            show_window: tray.show_window,
            hide_window: tray.hide_window,
            nothing_playing: tray.nothing_playing,
            volume_up: tray.volume_up,
            volume_down: tray.volume_down,
            search: common.search,
            no_match: common.no_match,
            retry: common.retry,
            close: common.close,
            favorites: common.favorites,
            history: common.history,
            play_this_page: common.play_this_page,
            no_audio: common.no_audio,
            importing: common.importing,
            stream_rejected: common.stream_rejected,
            add_favorite: common.add_favorite,
            remove_favorite: common.remove_favorite,
            now_playing: catalog.transport.now_playing,
            volume: catalog.transport.volume,
            theme: catalog.settings.theme,
            theme_system: catalog.labels.theme_system,
            theme_dark: catalog.labels.theme_dark,
            theme_light: catalog.labels.theme_light,
            sleep_timer: catalog.settings.sleep_timer,
            sleep_off: catalog.settings.sleep_off,
            sleep_minutes: catalog.settings.sleep_minutes,
            about_station: tray.about_station,
            open_homepage: tray.open_homepage,
            state_playing: catalog.labels.playback_on_air,
            state_paused: catalog.labels.playback_paused,
            state_buffering: catalog.labels.playback_buffering,
            state_reconnecting: catalog.labels.playback_reconnecting,
            state_stopped: catalog.labels.playback_stopped,
            state_error: catalog.labels.playback_error,
        }
    }
}

/// Округление громкости до тысячных: серия `volume-up` иначе даёт
/// `0.30000000000000004` в JSON и в подписях бар-виджетов.
fn round_volume(volume: f64) -> f64 {
    (volume * 1000.0).round() / 1000.0
}

#[allow(clippy::too_many_arguments)]
fn build_status_payload(
    state: &PlaybackState,
    volume: f64,
    window_visible: bool,
    mode: WindowMode,
    station: Option<&Station>,
    theme: ThemeMode,
    accent: AccentColor,
    network: NetworkProfile,
    language: Language,
    can_previous: bool,
    can_next: bool,
    favorite: bool,
    sleep: Option<StatusSleep>,
    settings_open: bool,
) -> StatusPayload {
    StatusPayload {
        schema: STATUS_SCHEMA,
        app: "orbitfm",
        version: env!("CARGO_PKG_VERSION"),
        state: state.as_str(),
        station: station.map(|station| StatusStation::new(station, favorite)),
        volume: round_volume(volume),
        window: StatusWindow {
            visible: window_visible,
            mode: mode.as_str(),
        },
        theme: theme.as_str(),
        accent: accent.as_str(),
        network: network.as_str(),
        language: language.code(),
        can: StatusCan {
            previous: can_previous,
            next: can_next,
        },
        sleep,
        settings_open,
        update: None,
        ui: StatusUi::new(language),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn analysis_is_suspended_without_a_window() {
        assert!(!analysis_required(
            false,
            true,
            MotionReactivity::Normal,
            false
        ));
        assert!(!analysis_required(
            false,
            false,
            MotionReactivity::Normal,
            false
        ));
    }

    #[test]
    fn analysis_follows_visualizer_and_motion_settings() {
        assert!(analysis_required(true, true, MotionReactivity::Off, false));
        assert!(analysis_required(
            true,
            false,
            MotionReactivity::Normal,
            false
        ));
        assert!(!analysis_required(
            true,
            false,
            MotionReactivity::Off,
            false
        ));
        assert!(!analysis_required(
            true,
            false,
            MotionReactivity::Normal,
            true
        ));
        assert!(analysis_required(
            true,
            true,
            MotionReactivity::Normal,
            true
        ));
    }

    #[test]
    fn wake_handle_is_quiet_without_a_window() {
        let wake = WakeHandle::default();
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&hits);
        wake.waker()();
        assert_eq!(hits.load(Ordering::SeqCst), 0, "без слота молчит");

        wake.install(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        wake.waker()();
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        wake.clear();
        wake.waker()();
        assert_eq!(
            hits.load(Ordering::SeqCst),
            1,
            "после закрытия окна пробуждать нечего"
        );
    }

    #[test]
    fn status_reports_hidden_window() {
        assert_eq!(
            format_status(
                &PlaybackState::Reconnecting,
                0.8,
                false,
                WindowMode::Focus,
                None
            ),
            "status reconnecting\nvolume 0.80\nwindow hidden\nmode focus"
        );
    }

    #[test]
    fn status_reports_error_state_as_error() {
        assert_eq!(
            format_status(
                &PlaybackState::Error("нет сети".to_owned()),
                0.5,
                false,
                WindowMode::Overlay,
                None
            ),
            "status error\nvolume 0.50\nwindow hidden\nmode overlay"
        );
    }

    #[test]
    fn status_includes_station_metadata() {
        let station = markers::sample_station();
        assert_eq!(
            format_status(
                &PlaybackState::Playing,
                0.5,
                true,
                WindowMode::Focus,
                Some(&station)
            ),
            "status playing\nstationuuid c685c086-b716-4edd-b313-d4a7baf1084c\n\
             name Test Radio\nvolume 0.50\nwindow visible\nmode focus"
        );
    }

    #[test]
    fn status_sanitizes_multiline_station_name() {
        let mut station = markers::sample_station();
        station.name = "Radio\n  Nova\tLive".to_owned();
        let status = format_status(
            &PlaybackState::Playing,
            1.0,
            true,
            WindowMode::Listening,
            Some(&station),
        );
        assert!(status.contains("\nname Radio Nova Live\n"));
        assert!(status.ends_with("\nmode listening"));
    }

    fn status_value(payload: &StatusPayload) -> serde_json::Value {
        serde_json::to_value(payload).expect("снимок сериализуется")
    }

    #[test]
    fn status_json_is_compact_and_keeps_schema_one() {
        let payload = build_status_payload(
            &PlaybackState::Stopped,
            0.5,
            false,
            WindowMode::Panel,
            None,
            ThemeMode::Dark,
            AccentColor::Violet,
            NetworkProfile::Unlimited,
            Language::Russian,
            false,
            false,
            false,
            None,
            false,
        );
        let json = serde_json::to_string(&payload).expect("снимок сериализуется");
        assert!(!json.contains('\n'), "IPC отвечает одной строкой");
        let value = status_value(&payload);
        assert_eq!(value["schema"], 1);
        assert_eq!(value["app"], "orbitfm");
        assert_eq!(value["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(value["state"], "stopped");
        assert!(value["station"].is_null());
        assert_eq!(value["volume"], 0.5);
        assert_eq!(value["window"]["visible"], false);
        assert_eq!(value["window"]["mode"], "panel");
        assert_eq!(value["theme"], "dark");
        assert_eq!(value["network"], "unlimited");
        assert_eq!(value["language"], "ru");
        assert_eq!(value["can"]["previous"], false);
        assert_eq!(value["can"]["next"], false);
        assert!(value["sleep"].is_null());
    }

    #[test]
    fn status_json_reports_active_sleep_timer() {
        let payload = build_status_payload(
            &PlaybackState::Playing,
            0.5,
            true,
            WindowMode::Focus,
            None,
            ThemeMode::Dark,
            AccentColor::Violet,
            NetworkProfile::Unlimited,
            Language::Russian,
            true,
            false,
            false,
            Some(StatusSleep {
                minutes: 45,
                remaining_secs: 2700,
                inhibited: false,
                action: "nothing",
                warning: false,
                fade_seconds: 0,
            }),
            false,
        );
        let value = status_value(&payload);
        assert_eq!(value["sleep"]["minutes"], 45);
        assert_eq!(value["sleep"]["remaining_secs"], 2700);
        assert_eq!(value["sleep"]["inhibited"], false);
        assert_eq!(value["sleep"]["action"], "nothing");
        assert_eq!(value["sleep"]["warning"], false);
        assert_eq!(value["sleep"]["fade_seconds"], 0);
        assert_eq!(value["settings_open"], false);
    }

    #[test]
    fn status_json_exposes_station_metadata_and_skip_flags() {
        let station = markers::sample_station();
        let payload = build_status_payload(
            &PlaybackState::Playing,
            0.3,
            true,
            WindowMode::Focus,
            Some(&station),
            ThemeMode::System,
            AccentColor::Green,
            NetworkProfile::Unlimited,
            Language::English,
            true,
            true,
            true,
            None,
            false,
        );
        let value = status_value(&payload);
        assert_eq!(value["state"], "playing");
        assert_eq!(value["station"]["uuid"], station.stationuuid);
        assert_eq!(value["station"]["source"], "radio");
        assert_eq!(value["station"]["favorite"], true);
        assert_eq!(value["accent"], "green");
        assert_eq!(value["station"]["name"], station.name);
        assert_eq!(value["station"]["country"], station.country);
        assert_eq!(value["station"]["countrycode"], station.countrycode);
        assert_eq!(value["station"]["tags"], station.tags);
        assert_eq!(
            value["station"]["favicon"],
            serde_json::json!(station.favicon)
        );
        assert_eq!(
            value["station"]["homepage"],
            serde_json::json!(station.homepage)
        );
        assert_eq!(value["station"]["bitrate"], station.bitrate);
        assert_eq!(value["station"]["codec"], station.codec);
        assert_eq!(value["window"]["visible"], true);
        assert_eq!(value["window"]["mode"], "focus");
        assert_eq!(value["theme"], "system");
        assert_eq!(value["language"], "en");
        assert_eq!(value["can"]["previous"], true);
        assert_eq!(value["can"]["next"], true);
    }

    #[test]
    fn status_json_sanitizes_untrusted_metadata() {
        let mut station = markers::sample_station();
        station.name = "Evil\u{1B}[2JFM".to_owned();
        station.tags = "jazz\u{202E}rock".to_owned();
        station.country = "Germany\u{7F}".to_owned();
        let payload = build_status_payload(
            &PlaybackState::Playing,
            0.3,
            true,
            WindowMode::Focus,
            Some(&station),
            ThemeMode::System,
            AccentColor::Green,
            NetworkProfile::Unlimited,
            Language::English,
            true,
            true,
            true,
            None,
            false,
        );
        let value = status_value(&payload);
        assert_eq!(value["station"]["name"], "Evil [2JFM");
        assert_eq!(value["station"]["tags"], "jazz rock");
        assert_eq!(value["station"]["country"], "Germany");
    }

    #[test]
    fn status_json_ui_labels_come_from_the_catalog() {
        for language in [Language::English, Language::Russian, Language::Japanese] {
            let payload = build_status_payload(
                &PlaybackState::Stopped,
                1.0,
                true,
                WindowMode::Focus,
                None,
                ThemeMode::Light,
                AccentColor::Blue,
                NetworkProfile::Unlimited,
                language,
                false,
                false,
                false,
                None,
                false,
            );
            let value = status_value(&payload);
            let catalog = crate::i18n::catalog(language);
            let tray = &catalog.tray;
            assert_eq!(value["ui"]["play_pause"], tray.play_pause);
            assert_eq!(value["ui"]["stop"], tray.stop);
            assert_eq!(value["ui"]["previous"], tray.previous);
            assert_eq!(value["ui"]["next"], tray.next);
            assert_eq!(value["ui"]["radio_roulette"], tray.radio_roulette);
            assert_eq!(value["ui"]["settings"], tray.settings);
            assert_eq!(value["ui"]["show_window"], tray.show_window);
            assert_eq!(value["ui"]["hide_window"], tray.hide_window);
            assert_eq!(value["ui"]["nothing_playing"], tray.nothing_playing);
            assert_eq!(value["ui"]["volume_up"], tray.volume_up);
            assert_eq!(value["ui"]["volume_down"], tray.volume_down);
            assert_eq!(value["ui"]["about_station"], tray.about_station);
            assert_eq!(value["ui"]["open_homepage"], tray.open_homepage);
            assert_eq!(value["ui"]["theme_system"], catalog.labels.theme_system);
            assert_eq!(value["ui"]["theme_dark"], catalog.labels.theme_dark);
            assert_eq!(value["ui"]["theme_light"], catalog.labels.theme_light);
            assert_eq!(value["ui"]["sleep_timer"], catalog.settings.sleep_timer);
            assert_eq!(value["ui"]["sleep_off"], catalog.settings.sleep_off);
            assert_eq!(value["ui"]["sleep_minutes"], catalog.settings.sleep_minutes);
            assert_eq!(value["ui"]["close"], catalog.common.close);
            assert_eq!(value["ui"]["no_audio"], catalog.common.no_audio);
            assert_eq!(value["ui"]["importing"], catalog.common.importing);
            assert_eq!(
                value["ui"]["stream_rejected"],
                catalog.common.stream_rejected
            );
            assert_eq!(value["ui"]["state_playing"], catalog.labels.playback_on_air);
            assert_eq!(
                value["ui"]["state_stopped"],
                catalog.labels.playback_stopped
            );
            assert_eq!(value["theme"], "light");
        }
    }

    #[test]
    fn status_json_rounds_fractional_volume() {
        let payload = build_status_payload(
            &PlaybackState::Playing,
            0.30000000000000004,
            true,
            WindowMode::Focus,
            None,
            ThemeMode::Dark,
            AccentColor::Amber,
            NetworkProfile::Unlimited,
            Language::English,
            false,
            false,
            false,
            None,
            false,
        );
        let value = status_value(&payload);
        assert_eq!(value["volume"], 0.3);
    }
}
