# Mattermost upstream parity tracker

**Current roadmap (2026-12-11):** [ROADMAP.md](ROADMAP.md). Baseline 0.75.0; next P0 is tray lifecycle repair 0.76.0 (#72). Historical notes below are retained; live acceptance is pending. See #73–#77 for milestones.

Official reference: https://github.com/mattermost/mattermost — relevant UI source at `webapp/channels/src`, Apache-2.0 licensed. Mattermost Lite remains native Rust/egui, without Electron/Chromium. The UI is rebuilt natively, not embedded.

| Official client area | Lite coverage | Remaining differences |
|---|---|---|
| `sass/base/_css_variables.scss`, `packages/mattermost-redux/src/constants/preferences.ts` | v0.55 server theme colors, 5 official presets | Contextual hover, exact margins, focus rings, theme change propagation |
| `components/sidebar` | Categories, sort, drag/drop within category, DMs, filters | Cross-category mouse drag, exact icon spacing, keyboard accessibility |
| `components/channel_header` | Channel details, actions, bookmarks, members | Header tabs, icon/interaction placement, adaptive responsive layouts |
| `components/post_view/post_list_row` | Posts, date separators, grouped authors, reactions, hover tools, threads | New-messages separator, virtualization, interactive attachments |
| `components/advanced_text_editor` | Markdown keyboard shortcuts and previews | WYSIWYG, inline link popover, exact toolbar layout and active formatting |
| `components/post_view/interactive_messages` | Slash commands and ephemeral replies | Button/selection actions, signed callbacks, plugin dialogs |
| `components/forward_post_modal` | Text forward to different channels/DMs | Rich destination UX, attachments, inline forwarded presentation |
| `components/user_settings` | Local appearance and notification settings, profile | Full remote advanced, sidebar, push and security preferences |
| `components/post_view/file_attachment` | File cards, image preview, upload and downloads; file metadata and download actions in search results (v0.73) | Dedicated filename/content search, audio/video, galleries and richer previews |
| `components/post_view/new_message_separator` | v0.56 server-last-view unread divider and initial scroll | Additional actions and exact animation |
| `components/post_view/post_list_virtualized` | Bounded incremental pagination | Native virtualized row layout with stable scroll anchors |
| `components/emoji_picker` | Standard/custom emoji and reactions | Complete variants, GIF timing, exact baseline and grid parity |
| Apps, Calls, Boards and Playbooks | Slash commands, external links | Native integrations subject to user permissions and APIs |

## Constraints
No SSO requirement, no server administrator access, no Electron, preserve session/drafts/thread isolation, bounded caches and low memory. Each feature needs Windows unit and release checks, and live Mattermost integration/visual QA before full-parity claims. No organization-specific server URLs or paths in release notes.

### v0.57
Native cross-category drag/drop in editable categories supports row-relative positioning and category-header drop (append); status is refreshed from the server after successful PUT. Favorites, managed categories and cross-team drops are not writable drag targets. Sidebar compact-menu layout aligned with upstream category/action affordances. This remains a Rust implementation and not a React/CSS copy.

### v0.72
- Быстрый переход `Ctrl+K` понимает префиксы: `#` показывает только доступные каналы текущей команды, `@` — только доступные личные и групповые диалоги. Без префикса поиск по-прежнему общий.
- Фильтрация выполняется в памяти по уже загруженным каналам, без дополнительного API, хранения текста поисков и раскрытия других команд. Добавлены регрессионные тесты Unicode, обоих типов каналов, ЛС/групповых чатов и ограничения по командам.
- Полноценный поиск пользователей вне существующих диалогов и глобальный поиск каналов не входят в этот этап. CI Windows должен подтвердить компиляцию до слияния PR.

### v0.59
Native post action toolbar is pinned while an emoji or More menu is open, even after pointer leaves message hitbox; pins clear on outside-click/menu-close, channel/thread navigation and logout. Hovering the toolbar itself is supported. Added bounded **Quote in thread** action with thread draft preservation using the existing private draft store, no new REST APIs.

### v0.73 — вложения в результатах поиска
- Для результатов обычного поиска, сохранённых и закреплённых сообщений отображаются до восьми уникальных вложений на сообщение: имя, размер, скачивание по действующему авторизованному API. Остальные доступны в исходном сообщении.
- Метаданные запрашиваются асинхронно только для видимых карточек, с существующим общим лимитом 24 запросов, кешем на 100 файлов и паузой повторов при ошибке. Нет новых зависимостей или автоматического скачивания файла.
- Поиск не оставляет прежние результаты при запуске нового запроса и не сбрасывает молча выбранный фильтр, если канал/профиль ещё не загружен.
- Добавлен тест дедупликации и ограничения вложений. Это поиск сообщений с файлами, не отдельный серверный поиск по имени/содержимому файла. Windows CI для этой ревизии ещё не запущен.

### v0.74 — отдельный поиск файлов
- Нативные режимы «Сообщения / Файлы», серверный `POST /teams/{team_id}/files/search` (5.34+) или `POST /files/search` (10.2+). Сверено с upstream `server/channels/api4/file.go`, `server/public/model/file_info_list.go`, `api/v4/source/files.yaml`. Серверный обработчик принимает JSON, несмотря на multipart в OpenAPI.
- Запрос по имени и индексируемому содержимому, расширению, автору, каналу, дате. До 60 уникальных файлов в порядке сервера, ответ не более 8 МиБ; скачивание только по явной команде. Переход к исходному посту проверяет связь с файлом и открывает тред при необходимости.
- Идентификаторы поисковых запросов защищают от запоздавших ответов после переключения/закрытия панели. Файловые результаты не сохраняются на диск.
- Ограничения: первая страница, доступность зависит от версии и настроек сервера; без утверждений о live/Windows QA до выполнения проверок.

### v0.75 — пересылка вложений
- Сверено с upstream `webapp/channels/src/components/forward_post_modal/index.tsx`, `forward_post_channel_select.tsx`, `api/v4/source/files.yaml`. В отличие от upstream, копирование закрытых сообщений между доступными переписками — явное требование Lite, с дополнительным подтверждением.
- До пяти файлов, суммарно до 200 МиБ, временные файлы и стандартный multipart `POST /files`, затем одна публикация `POST /posts` с новыми ID. Членство проверяется сервером, изменение исходника требует повторного выбора; оригинальные ID не переиспользуются.
- Ограничения: только файлы, прикреплённые к посту, не plugin metadata; нет нового механизма отмены/прогресса, временные файлы удаляются при закрытии, при сбое после upload возможны неиспользованные серверные копии. Windows и live QA не пройдены.

### v0.76.0 — системный трей Windows (#72)
- Сверено с Mattermost Desktop `src/main/AutoLauncher.ts` (Apache-2.0), eframe 0.31.1 `native/run.rs`, `glow_integration.rs`, upstream [#5229](https://github.com/emilk/egui/issues/5229) и tray-icon 0.21.3 Win32 implementation. Реализация независимая, без Electron; совпадение известного дефекта не является воспроизведением на устройстве пользователя.
- HWND управляется Win32, события и таймер обрабатываются отдельным потоком; очередь ограничена 32, Quit приоритетен. Скрытый UI не строит ленту. Single instance и сигнал активации ограничены сеансом Windows, при ошибке регистрации трея окно не скрывается. Ярлык автозапуска per-user по явному выбору.
- Приемка: автоматизированный Win32 smoke test 100 скрытий/восстановлений тестового HWND из другого потока; отдельно остаются реальные 100 циклов в Lite, правый клик, все команды, Explorer/sleep, фокус, сессия и RAM/CPU. Windows CI не эквивалентен интерактивному тесту. Toast click-through отдельно 0.76.1.

### v0.76.1 — уведомления Windows
- Сверено с Mattermost Desktop `src/main/notifications/Mention.ts`, `dnd-windows.ts` и Apache-2.0 LICENSE.txt; WinRT `ToastNotification`, `ToastNotificationManager`, `NotificationSetting` по windows-rs 0.61. Реализация независимая. Без Electron, PowerShell и внешних звуков, Windows применяет свои политики.
- Точные targets живут только в RAM текущей сессии; не поддерживается активация завершенного процесса, 12 последних нативных уведомлений/15 минут; после logout/смены приватности старые targets недействительны, очистка Центра уведомлений best effort. Badge трея (не overlay панели задач), звук on/off. Приёмка на пользовательской Windows еще нужна.
