# OrbitFM TUI — карта версий и дорожная карта

**Организация:** ModernByte  
**Дата:** 2026-11-21  
**Статус:** спроектировано, код не начат; версии TUI независимы от версий ядра  
**Связано:** [хаб TUI](README.md) · [язык дизайна](../ui/tui-design-system.md) ·
[план трека](../../.agents/plans/tui-modern-design-and-delivery.md) ·
[ADR-0047](../adr/0047-tui-ratatui.md) · [интерфейс 16](../interfaces/16-tui.md) ·
[модуль 19](../modules/19-tui.md)

Карта отвечает на вопросы: **какая версия TUI что даёт, в каком порядке это
делать, что важнее и сколько это стоит**. Версия ядра и версия TUI
развиваются независимо; совместимость определяется конвертом `ev: 1` и
`status.schema: 1`.

---

## 1. Версии

| Версия | Название | Статус | Содержание | Версия ядра |
|--------|----------|--------|------------|-------------|
| **0.1.0** | Spark | Выпущен | MVP: подключение к ядру, Now Playing, транспорт, Favorites/History, Search, Help, `q`/`Q`, базовые `desk`/`minimal` | `>= 0.18.0-rc.1` |
| **0.2.0** | Orbit | Выпущен (без `m` и `events --spectrum`) | Визуализаторы `bars`/`ring`/`scope`/`pulse`, пресеты `desk`/`focus`/`library`/`minimal`/`dashboard`, `tui.toml`, motion; компоновка `desk` по эскизу (библиотека/таблица/Now Playing/плеер); локальные фильтры и коллекции; `events --spectrum` (если принято), приёмка | `>= 0.18.0-rc.1` |
| **0.3.0** | Deep Field | Later | `stars`/`heat`, прямой сокет, мышь, image protocol | later |
| **1.0.0** | Polaris | Later | Заморозка контракта, нагрузка/память, локализация (опционально), решение о поставке принято и реализовано | later |
| — | Headless | Сделан | `orbitfm --headless`: сервис без окна; TUI поднимает его сам (ADR-0047 рев. 4) | `>= 0.24.0-rc.2` |

**Решения владельца (2026-11-21):** Android — на паузе, приоритет у TUI;
`events --spectrum` — обязателен для 0.2.0 (`CRX-1` = P0); поставка — и
source-only (`cargo install`), и отдельный релизный артефакт (`PKG-1`
закрыт). Android возобновляется отдельным решением.

---

## 2. Milestones и критерии готовности

### 2.1. TUI 0.1.0 «Spark» — рабочий MVP

**Цель:** терминальный клиент, которым реально можно слушать и управлять.

Критерии (совпадают с `docs/ROADMAP.md` «Трек TUI»):

- [ ] При живом `orbitfm` видно now playing; громкость меняется из TUI.
- [ ] Играют станции из Favorites, History и Search; `library.json` не читается.
- [ ] `q` не останавливает эфир; `Q` + подтверждение останавливает ядро.
- [ ] Понятная ошибка без ядра; GUI не поднимается.
- [ ] Нет паники при resize и пустых списках; терминал восстановлен после
      выхода, ошибки и паники.
- [ ] `schema`/`ev` несовпадение — понятная ошибка совместимости без частичного
      управления.
- [ ] Компонентный кит и токены соответствуют
      [`docs/ui/tui-design-system.md`](../ui/tui-design-system.md).

### 2.2. TUI 0.2.0 «Orbit» — собственное лицо

**Цель:** визуализаторы и btop-подобные компоновки, отличающие TUI от CLI.

- [ ] `v` циклит `bars`/`ring`/`scope`/`pulse`; `V` скрывает; выбор сохраняется
      в `tui.toml`.
- [ ] Пресеты `desk`/`focus`/`library`/`minimal` переключаются на лету;
      `dashboard` доступен на `≥ 120` колонок и не ломает меньший экран.
- [ ] `m` включает/выключает модули без пустых зон; скрытый модуль не тикает.
- [ ] `motion=off` и `NO_COLOR` дают статичный читаемый экран; фактический FPS
      виден в статусе.
- [ ] `events --spectrum` реализован в ядре и питает reactive-режим
      (P0 по решению владельца); `viz procedural` — только честный fallback
      для ядра без флага, не целевой режим; скрытый визуализатор не тикает.
- [ ] Help, быстрый таймер сна, строка статуса, тесты и live-приёмка.

### 2.3. TUI 0.3.0 «Deep Field»

- [ ] `stars`/`heat`.
- [ ] Прямой сокет-клиент за тем же `CoreClient` (UI не меняется).
- [ ] Мышь; image protocol для favicon (только fun, не must).

### 2.4. TUI 1.0.0 «Polaris»

- [ ] Контракт `tui.toml` и UI-модулей заморожен.
- [ ] Проверены нагрузка, память длинной сессии, отсутствие утечек процессов.
- [ ] Решение владельца о поставке принято и реализовано (source-only или
      артефакт).
- [ ] Локализация — только если владелец решит (`LOC-1`).

---

## 3. Задачи: приоритет и сложность

Обозначения приоритета: **P0** — блокер/критично для milestone; **P1** — важно
для следующего milestone; **P2** — later. Сложность: **XS** ≤ полдня,
**S** ≈ 1 день, **M** ≈ 2–3 дня, **L** ≈ 4–6 дней, **XL** > недели.

### 3.1. Волна 0 — дизайн и контракты

| ID | Задача | P | Сл. | Агент | Статус |
|----|--------|---|-----|-------|--------|
| DSN-0 | Язык дизайна TUI | P0 | L | tui-design | сделан |
| DOC-HUB | Хаб приложения `docs/tui/README.md` | P0 | S | tui-docs | сделан |
| DOC-ROAD | Эта карта версий | P0 | S | tui-docs | сделан |
| PLAN-0 | Мастер-план | P0 | M | tui-lead | сделан |
| TEAM-0 | Команда тимейтов | P0 | M | tui-lead | сделан |
| ADR-R3 | ADR-0047 рев. 3 + interface 16 | P0 | M | tui-architect | сделан |

### 3.2. Волна 1 — фундамент (0.1.0)

**Прогресс (2026-11-21):** FND-1..4, FND-6 (event loop), VER-1
(динамическая версия), чтение `tui.toml` (часть FND-5) и волна 2
(CLC-1..5: `CoreClient`, `events`, worker, парсеры, гейты совместимости)
сделаны; экраны SCR-1..7 подключены к живому IPC. Волна 4: визуализаторы
`bars`/`ring`/`scope`/`pulse`, пресеты `desk`/`focus`/`minimal`, `motion`
`full`/`reduced`/`off`, запись `tui.toml` с debounce. 56 тестов, fmt/clippy
зелёные, живой смоук в pty отрисовал снапшот. Пресеты `library`/`dashboard` и README крейта добавлены. Остаются
менеджер модулей (`m`), `events --spectrum` в ядре и `stars`/`heat`.

| ID | Задача | P | Сл. | Агент | Зависит |
|----|--------|---|-----|-------|---------|
| FND-1 | Workspace + crate + CI | P0 | M | tui-foundation | ADR-R3 |
| FND-2 | Terminal lifecycle (guard, panic hook, min size) | P0 | M | tui-foundation | FND-1 |
| FND-3 | `theme.rs` и токены | P0 | M | tui-design | ADR-R3 |
| FND-4 | Компонентный кит | P0 | L | tui-foundation | FND-3 |
| FND-5 | `tui.toml` (чтение сделано) | P1 | M | tui-foundation | FND-1 |
| VER-1 | Динамическая версионность (`build.rs` + `--version`) | P0 | M | tui-foundation | FND-1 |
| FND-6 | App state + event loop | P0 | L | tui-foundation | FND-2 |
| FND-7 | Базовые компоновки `desk`/`minimal` | P1 | M | tui-layout | FND-4/6 |

### 3.3. Волна 2 — клиент ядра (0.1.0)

| ID | Задача | P | Сл. | Агент | Зависит |
|----|--------|---|-----|-------|---------|
| CLC-1 | `CoreClient` + модели | P0 | M | tui-coreclient | FND-1 |
| CLC-2 | Поток events + reconnect/stale | P0 | L | tui-coreclient | CLC-1 |
| CLC-3 | Worker one-shot команд | P0 | M | tui-coreclient | CLC-1 |
| CLC-4 | Гейты совместимости | P0 | S | tui-coreclient | CLC-2 |
| CLC-5 | Парсеры кадров и ответов | P0 | M | tui-coreclient | CLC-1 |

### 3.4. Волна 3 — экраны (0.1.0)

| ID | Задача | P | Сл. | Агент | Зависит |
|----|--------|---|-----|-------|---------|
| SCR-1 | Now Playing + статус | P0 | M | tui-screens | FND-4, CLC-2 |
| SCR-2 | Транспорт | P0 | S | tui-screens | SCR-1, CLC-3 |
| SCR-3 | Favorites/History | P0 | M | tui-screens | SCR-1, CLC-5 |
| SCR-4 | Search + корреляция `id` | P0 | L | tui-screens | SCR-1, CLC-5 |
| SCR-5 | Help | P1 | S | tui-screens | FND-4 |
| SCR-6 | Оверлеи (Quit/Sleep/Modules) | P0 | M | tui-screens | FND-4, CLC-3 |
| SCR-7 | `q`/`Q`-семантика | P0 | S | tui-screens | SCR-6 |

### 3.5. Волна 4 — визуализаторы, компоновки, движение (0.2.0)

| ID | Задача | P | Сл. | Агент | Зависит |
|----|--------|---|-----|-------|---------|
| VIZ-1 | Модель визуализатора | P1 | M | tui-visualizer | FND-6 |
| VIZ-2 | `bars` | P1 | M | tui-visualizer | VIZ-1 |
| VIZ-3 | `ring` | P1 | M | tui-visualizer | VIZ-1 |
| VIZ-4 | `scope` | P1 | M | tui-visualizer | VIZ-1 |
| VIZ-5 | `pulse` | P1 | S | tui-visualizer | VIZ-1 |
| LAY-1 | Пресеты компоновки и адаптивность | P1 | M | tui-layout | FND-7 |
| LAY-2 | Менеджер модулей | P1 | M | tui-layout | FND-5, LAY-1 |
| MOT-1 | `motion`-режимы и лимит FPS | P1 | S | tui-layout | FND-6 |
| CRX-1 | Ядро: `events --spectrum` | **P0** | L | tui-spectrum | ADR-R3 |

### 3.6. Волна 5 — качество и поставка (0.2.0)

| ID | Задача | P | Сл. | Агент | Зависит |
|----|--------|---|-----|-------|---------|
| QAT-1 | Unit-тесты | P0 | L | tui-qa | FND/CLC/SCR |
| QAT-2 | Интеграционные тесты (fakes) | P0 | M | tui-qa | CLC |
| QAT-3 | Live-приёмка | P0 | M | tui-qa | MVP |
| SEC-1 | Безопасность и ревью | P0 | M | tui-qa | SCR/CLC |
| DOC-1 | README/установка | P1 | S | tui-docs | MVP |
| DOC-2 | Sync CHANGELOG/ROADMAP/VERSIONMAP | P1 | S | tui-docs | MVP |
| PKG-1 | Поставка: source-only + артефакт (решение принято) | P1 | M | tui-lead | владелец |

### 3.7. Later

| ID | Задача | P | Сл. | Агент |
|----|--------|---|-----|-------|
| T6-1 | `stars`/`heat` | P2 | L | tui-visualizer |
| T6-2 | Прямой сокет | P2 | L | tui-coreclient |
| T6-3 | Мышь | P2 | M | tui-screens |
| T6-4 | Image protocol | P2 | M | tui-visualizer |
| HLR-1 | Headless-ядро `--headless` | Сделан | L | tui-architect |
| LOC-1 | Локализация TUI | P2 | L | tui-docs |
| STB-1 | Стабилизация 1.0.0 | P2 | L | tui-lead |

---

## 4. Критический путь

```
DSN-0 → ADR-R3 → FND-1 → FND-2 → FND-6 → CLC-1 → CLC-2 → SCR-1
      → SCR-2/3/4 → QAT-3 → MVP 0.1.0
      → VIZ-1 → VIZ-2..5 → LAY-1/2 → MOT-1 → 0.2.0
      → CRX-1 (спектр, можно параллельно, не блокирует procedural)
      → T6-1..4 → 0.3.0 → STB-1 → 1.0.0
```

Блокеры: **ADR-R3** (публичные поля `tui.toml`) и **решение владельца о старте
кода**. Трек `HLR-1` закрыт: `orbitfm --headless` и автозапуск из TUI
разблокировали чистый SSH.

---

## 5. Риски

| Риск | Влияние | Митигация |
|------|---------|-----------|
| Нет headless — чистый SSH не работает | Снят | `--headless` реализован; TUI поднимает сервис сам (`ORBITFM_TUI_AUTOSTART=0` — только подключение) |
| `library` отдаёт только 20+20 | Среднее | Документированный лимит; later аддитивная пагинация IPC |
| Задержки CLI-ребёнка | Среднее | Долгоживущий `events`; worker + таймаут 15 с; later сокет |
| Терминальная инъекция из каталога | Высокое | Санитизация C0/C1/DEL/ESC/bidi + `unicode-width` |
| Visualizer жжёт CPU/батарею | Среднее | Opt-in `spectrum`, ≤ 15 FPS, `motion=off`, скрытый модуль не тикает |
| `q` путают с остановкой эфира | Высокое | Подвал `q quit TUI · daemon still running`, `Q` + confirm |
| Procedural-анимация выдаётся за спектр | Среднее | Статус `viz procedural`; запрет в ADR |
| Расползание scope (мышь, темы, локализация) | Среднее | Мышь/image/l10n — 0.3.0+/Later, не раньше 0.2.0 |
| Сдвоенный процесс / второе аудио | Критично | Жёсткий инвариант: TUI без libmpv; ревью `SEC-1` |
| Расхождение версий TUI/ядра | Среднее | Гейты `schema`/`ev`; Help показывает обе версии |

---

## 6. Явно отложено

- Мышь, image protocol (Kitty/sixel), favicon.
- Полный список избранного > 20 записей.
- `play-url`, `library-export`/`library-import` в TUI.
- Локализация UI TUI.
- Динамический заголовок окна, OSC 8.
- Пятый релизный артефакт без решения владельца.
- Headless-ядро реализовано флагом `orbitfm --headless` (ADR-0047 рев. 4), не отдельный трек.

---

## 7. Связь с картами версий ядра и решения по приоритету

**Решения владельца от 2026-11-21:** Android Companion поставлен на паузу и не
конкурирует за время; трек TUI поднят в приоритете, но по-прежнему не меняет
контракты ядра, кроме аддитивного `events --spectrum`. Поставка TUI — сразу два
канала: source-only и отдельный релизный артефакт (формат выбирает `tui-lead`).
Android возобновляется отдельным решением и не блокируется TUI.


TUI появляется как отдельная строка в `docs/VERSIONMAP.md` только когда есть
релизуемое содержимое; до этого трек отслеживается в `docs/ROADMAP.md` и этой
карте. Версия TUI не входит в основной релизный ряд ядра и не влияет на его
схемы: `status.schema` и `ev` остаются `1`, `spectrum` — аддитивный кадр.
