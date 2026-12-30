# AGENTS.md

Инструкции для кодовых агентов (Claude Code, Codex, opencode, Antigravity, Cursor, DeepSeek Harness), работающих с этим репозиторием.
Что такое qcc — в [README.md](README.md); как им пользоваться и как он устроен — в
[docs/](docs/README.md); устройство desktop-приложения для разработчика — в
[apps/desktop/README.md](apps/desktop/README.md).

## Коротко о проекте

qcc — центр управления кодовыми агентами на Rust. Своего агентского цикла нет: работают реальные
CLI (Claude Code, Codex, opencode, Antigravity, Cursor, DeepSeek Harness), а qcc ведёт сессии (треды), хранит их ленту и расширяется
WASM-плагинами.

- `qccd` — демон: ядро, журнал SQLite, хост плагинов, JSON-RPC по unix-сокету.
- `qcc` — CLI, клиент демона.
- `apps/desktop` — Electron + React + shadcn/ui, «пульт управления» агентами.
- Провайдеры агентов, git worktree, оркестрация — это **плагины** (`wasm32-wasip2`-компоненты по
  контракту `wit/plugin.wit`).

## Принципы, которые нельзя нарушать

- **Мост знает диалект, ядро знает ленту.** Всё, что специфично для агента (формат его протокола,
  флаги, способ доставки skill'ов), живёт в плагине-провайдере. Ядро работает только с доменными
  типами ленты.
- **Ядро никогда не ветвится по id провайдера или плагина.** Если хочется написать
  `if provider == "codex"` в `crates/` — нужна возможность в контракте, которую провайдер объявляет.
- **У встроенных плагинов нет привилегий.** Они собираются из тех же исходников, тем же SDK и в тот
  же артефакт, что и сторонние (`crates/qcc-plugins-bundle/build.rs`). Не давайте им обходных путей
  в демон.
- **Права явные.** Каждая возможность хоста (kv, процессы, `threads`, `skills`, …) — отдельное право
  в `plugin.toml`; новая возможность — новое право, проверяемое хостом.
- **UI модульный.** Новая функция desktop-приложения — это модуль в `apps/desktop/src/modules/`,
  регистрирующий свои вклады через `src/ui/registry.ts` и перечисленный в `modules/index.ts`, а не
  особый случай в `shell/`. То, что про агента полезно видеть сразу, кладите в проекцию `Thread`,
  чтобы обзор показывал это без чтения лент.

## Карта репозитория

| Путь | Что там |
| --- | --- |
| `crates/qcc-domain` | доменные типы: треды, лента, элементы, провайдеры, команды |
| `crates/qcc-runtime` | сборщик дельт в ленту, движок |
| `crates/qcc-store` | SQLite-журнал событий, проекции и почасовые итоги расхода и инструментов для Metrics (`totals.rs`) |
| `crates/qcc-plugin-host` | wasmtime-хост: загрузка, права, импорты (`actor.rs`, `convert.rs`) |
| `crates/qcc-plugin-sdk` | SDK для плагинов (трейты `Plugin`, `Commands`, `skills_prompt`, …) |
| `crates/qcc-plugin-testkit` | прогон плагина без демона, golden-ленты |
| `crates/qcc-plugins-bundle` | собирает `plugins/*` в wasm и встраивает в демон |
| `crates/qcc-protocol` | методы JSON-RPC, пути и переменные окружения (`paths.rs`) |
| `crates/qcc-client` | клиент протокола |
| `crates/qcc-daemon` | `qccd`: `core/` (состояние и реакции ядра: треды, сессии, окружения, ожидания), `terminals/` (терминалы мимо общего цикла ядра, права агента на них), `plugins.rs`, `server.rs`, `remote/` (шлюз удалённого доступа: HTTP для браузерного приложения, WebSocket к API, токены устройств), `push/` (Web Push на привязанные устройства: подписки, шифрование, доставка) |
| `crates/qcc-terminal` | терминалы тредов: шелл на PTY, экран Ghostty (официальный WASM в `vendor/`) под wasmtime, снимок и поток для нескольких зрителей с подтверждениями, метки команд в шелле; не знает ни тредов, ни RPC. Устройство — `researches/terminal.md` |
| `crates/qcc-forge` | общее для плагинов код-хостингов (`github`, `gitlab`): разбор remote, инстансы и токены, панель по ветке треда (`Tracker` + `Source` на фичу) |
| `crates/qcc-acp` | общее для ACP-провайдеров (`opencode`, `agy`, `cursor`, `dsh`): мост, зонды моделей и версий, диалект агента, каталог skill'ов и команд |
| `crates/qcc-scope` | systemd-scope для демона, приложения и каждой сессии агента, чтобы нехватка памяти убивала одну сессию, а не весь qcc; без systemd ничего не делает |
| `crates/qcc-speech` | движок локального голосового ввода: отдельный процесс (`qcc-speech`) вокруг transcribe.cpp, который запускает плагин `local-voice`: живой текст по фразам, скачивание и удаление моделей. Флаги сборки ggml — в `.cargo/config.toml` (x86-64: нужен AVX2). Устройство и замеры — `researches/voice-input.md` |
| `crates/qcc-cli` | `qcc`; e2e-тесты в `tests/e2e.rs` |
| `plugins/provider-*` | мосты к агентам: `claude-code`, `codex`, `acp` (opencode), `agy` (Antigravity), `cursor` (Cursor), `dsh` (DeepSeek Harness), `echo` (тестовый) |
| `plugins/env-git-worktree` | окружение треда в отдельном git worktree |
| `plugins/orchestration` | skill `qcc-orchestration` и команды `handoff`/`review` |
| `plugins/notify` | уведомления на рабочем столе и на привязанных устройствах: агент закончил ход, упал или ждёт ответа |
| `plugins/memory` | общая память агентов (`qcc memory`): журнал и записи в `kv`, поиск, индекс в начале сессии через `session-context`, выключение собственной памяти агентов (`native-memory`) |
| `plugins/secrets` | skill `qcc-secrets`: как агентам пользоваться секретами (`qcc secret`), не видя значений |
| `plugins/desktop` | skill `qcc-desktop`: как агентам смотреть и менять раскладку и настройки desktop-приложения (`qcc desktop`); skill `qcc-browser`: как смотреть и трогать страницу треда во встроенном браузере (`qcc browser`); skill `qcc-terminal`: когда брать общий терминал треда, а когда свой Bash (`qcc terminal`); skill `qcc-charts`: блоки ```` ```chart ````, ```` ```mermaid ```` и ```` ```html ````, которые рисует лента; короткий список возможностей ленты (`CONTEXT.md`) в начале каждой сессии через `session-context` |
| `plugins/plugin-dev` | skill `qcc-plugins`: как агентам написать, собрать, установить и перезагрузить сторонний плагин qcc; тело `SKILL.md`, версия релиза и API плагинов подставляются при сборке |
| `plugins/github` | pull request'ы ветки треда в правой панели (GitHub и GitHub Enterprise); один GraphQL-запрос, токен из секретов |
| `plugins/gitlab` | merge request'ы ветки треда в правой панели и список MR на ревью для экрана Reviews (`reviews`); токен из секретов (`secrets`), API через `http` |
| `plugins/codex-transcribe` | голосовой ввод через вход Codex: запись целиком уходит в OpenAI |
| `plugins/local-voice` | голосовой ввод на этом компьютере: запускает `qcc-speech`, передаёт звук и живой текст, ведёт список моделей (`src/models.rs`) |
| `wit/plugin.wit` | контракт плагинов |
| `apps/desktop` | фронтенд (`src/`), оболочка Electron (`electron/`), сборка пакетов и дымовая проверка (`electron/build/`) |
| `dist-workspace.toml`, `.github/` | релизы: конфиг `dist` и сгенерированный им `workflows/release.yml` (руками не править — `dist generate`), сборка десктопа `workflows/desktop.yml`; см. `docs/releasing.md` |
| `flake.nix`, `nix/` | dev shells и пакеты Nix (`qcc`, `desktop`, `default`); см. «Nix packages» в `docs/development.md` |
| `scripts/` | проверки; `fixtures/` — запись и редактирование фикстур реальных агентов |
| `scripts/screenshots/` | съёмка скриншотов и `demo.gif` в `docs/images/` на подменном агенте в песочнице; как запускать и устроено — `README.md` там же |
| `scripts/gitlab-lab/` | GitLab CE в Docker с тестовыми репозиториями и MR, чтобы проверять ревью на живом API: `lab seed`, `reset`, действия за авторов; см. «A GitLab to try reviews on» в `docs/development.md`. `planted-defects.md` не показывайте агенту, который ревьюит |
| `docs/` | пользовательская документация (английский); `docs/images/` — скриншоты для README |
| `site/` | сайт qcc.quantick.dev (Astro Starlight): лендинг + страницы из `docs/` (симлинк, не копия); `./dev site`, деплой `.github/workflows/site.yml`; см. «The website» в `docs/development.md` |
| `researches/` | внутренние исследования и заметки к будущим решениям (русский): варианты, разбор чужих подходов, выводы; на сайт не попадают. Новое исследование — отдельный файл `researches/<тема>.md` со статусом и датой в начале |

## Окружение и команды

Всё запускается через nix flake. `./dev` сам заходит в нужный shell, поэтому работает из любого
терминала.

```sh
./dev check                 # fmt + clippy -D warnings + все тесты (= scripts/check.sh)
./dev test [ARGS]           # cargo test --workspace [ARGS]
./dev                       # собрать и запустить qccd на переднем плане (данные в ./.dev)
./dev qcc thread list       # CLI против dev-демона
./dev demo                  # несколько echo-тредов через временный демон
./dev desktop               # приложение против dev-демона
./dev app                   # release-сборка для ежедневной работы в ~/.local/lib/qcc (данные в ~/.local/share/qcc)
nix develop .#desktop -c ./scripts/check-desktop.sh   # tsc, vitest, vite build
```

Если вы уже в `nix develop`, можно вызывать `cargo` напрямую. Для `apps/desktop` нужен
`.#desktop`: в нём Node, pnpm и Electron.

**Перед коммитом** должны проходить `./scripts/check.sh` и, если трогали `apps/desktop` или
протокол, `scripts/check-desktop.sh`.

## Как вносить типичные изменения

- **Команды и флаги CLI.** `docs/cli.md` генерируется из определений clap; после изменения
  перегенерируйте: `QCC_UPDATE_DOCS=1 cargo test -p qcc-cli reference` (тест падает, если файл
  устарел). Руками его не правьте.
- **Метод протокола / тип ответа.** Правьте `crates/qcc-protocol`, затем перегенерируйте
  TypeScript: `QCC_UPDATE_TS=1 cargo test -p qcc-protocol --test typescript`. Файл
  `apps/desktop/src/api/protocol.gen.ts` коммитится; тест падает, если он устарел. Руками его
  не правьте.
- **Контракт плагинов.** Меняйте `wit/plugin.wit`, затем по цепочке: типы в `qcc-domain` →
  `qcc-plugin-host` (`api`, `convert.rs`, `actor.rs`) → `qcc-plugin-sdk` → testkit → плагины.
  Новая возможность хоста — с новым правом в `Permissions` и в `plugin.toml` тех плагинов, кому
  оно нужно.
- **Новый плагин.** Каталог `plugins/<имя>` с `Cargo.toml`, `plugin.toml` (id, версия, `api`,
  права) и `src/lib.rs` на SDK; он автоматически попадёт в bundle. Пример с UI и командами —
  `plugins/provider-echo`, с тредами и skill'ом — `plugins/orchestration`.
- **Поведение провайдера.** Тесты моста — conformance по записанным фикстурам
  (`plugins/provider-*/fixtures/*.ndjson` → `*.timeline.jsonl`). Если лента изменилась намеренно,
  перезапишите golden: `QCC_UPDATE_GOLDEN=1 cargo test -p <плагин>`. Новые записи реальных агентов
  делаются скриптами `scripts/fixtures/record-*.py` (`dsh` — `record-dsh.py` против заглушки API
  `dsh-stub.py`, без ключа) и обязательно проходят через
  `scripts/fixtures/redact.py` перед коммитом (пути, домашний каталог, идентификаторы).
- **Зависимости фронтенда.** Изменился `apps/desktop/pnpm-lock.yaml` — обновите
  `pnpmDeps.hash` в `nix/desktop.nix`: `nix build .#desktop.pnpmDeps` упадёт и напечатает
  `got: sha256-…`; иначе пакет Nix не соберётся (это ловит `.github/workflows/nix.yml`).
- **Desktop.** Новый модуль в `src/modules/<имя>/`, регистрация в `modules/index.ts`. Логику
  состояния держите в `src/state/` с vitest-тестами рядом (`*.test.ts`).
- **UI-компоненты — shadcn/ui** (стиль `base-nova` на Base UI, Tailwind v4, иконки `lucide-react`).
  Не пишите свои кнопки, поля, диалоги, меню и select'ы и не тащите другую UI-библиотеку: берите
  компонент из `src/components/ui/` или добавьте новый (`pnpm dlx shadcn@latest add <имя>` в
  `apps/desktop`). Добавленный компонент — наш код, его можно править. Если CLI висит (бывает),
  возьмите `https://ui.shadcn.com/r/styles/base-nova/<имя>.json`, перепишите импорты
  `@/registry/base-nova/ui/` на `@/components/ui/`, а `<IconPlaceholder lucide="X" …/>` замените на
  `<X …/>`, сохранив остальные пропсы.
- **Паттерны AI Elements** (Tool, Terminal, Reasoning, Confirmation, Chat, Prompt Input, Context) —
  это композиции компонентов shadcn, а не пакет. Они собраны в `src/ui/kit` (`AgentTrace.tsx`,
  `InteractionPrompt.tsx`) и питаются элементами нашей ленты; Vercel AI SDK (`ai`, `useChat`)
  не подключаем. Новый вид элемента ленты рисуйте через `ItemTrace` из kit.
- **Цвета и стили.** Токены shadcn (`--primary`, `--muted`, …) в `src/theme.css` указывают на
  палитру приложения (`--brand`, `--text-muted`, `--panel`, … в `src/styles.css`); не заводите
  цвета мимо них. Старый CSS лежит в `@layer base`, чтобы утилиты Tailwind его перебивали; новые
  стили пишите классами Tailwind, а не правилами в `styles.css`. Подробнее — раздел «Styling» в
  `apps/desktop/README.md`.
- Dev-сервер Vite иногда отдаёт устаревший CSS после пересоздания файла компонента: перед тем как
  верить скриншоту, перезапустите `./dev desktop`.

## Версии и релизы

Подробно — раздел «Versioning» в `docs/releasing.md`. Коротко:

- Три версии: продукта (`[workspace.package] version` в `Cargo.toml`, одна на все крейты и
  десктоп), протокола (`PROTOCOL_VERSION` в `crates/qcc-protocol/src/lib.rs`) и API плагинов
  (`package qcc:plugin@X.Y.Z` в `wit/plugin.wit` + `API_VERSION` в
  `crates/qcc-plugin-host/src/manifest.rs` + `api` в `plugins/*/plugin.toml` — меняются вместе).
- **Версию продукта в ветках задач не трогайте** — её поднимает только релизный коммит в `main`.
- `PROTOCOL_VERSION` поднимайте в той же ветке, где меняете RPC несовместимо для клиента или демона
  другой сборки (метод добавлен, убран, переименован, параметры или результат изменились).
- API плагинов поднимайте в той же ветке, где меняется интерфейс плагинов; до 1.0 ломающее
  изменение — minor (`0.1.0` → `0.2.0`).
- `CHANGELOG.md` (Keep a Changelog) пишется только при релизе; раздел `Unreleased` в ветках задач не
  ведите.
- Релиз: changelog → версия в `Cargo.toml` + `cargo check` → коммит `Release X.Y.Z` → финальный
  тег `vX.Y.Z` только с `main` → push. Выпускайте сразу финальную версию, без RC. Теги и пуш —
  только по просьбе пользователя.

## Тестирование

- Unit-тесты рядом с кодом; интеграционные — в `crates/*/tests` и `plugins/*/tests`; сквозные
  сценарии CLI + демон + плагины — `crates/qcc-cli/tests/e2e.rs` (на провайдере `echo`).
- Провайдер `echo` — тестовый агент: `/slow`, `/tool`, `/ask`, `/approve`, `/exec`, `/fail`,
  `/skills`, `/mcp`, `/agent`, `/crash` и др. (см. doc-комментарий `plugins/provider-echo/src/lib.rs`).
  Новые сценарии ядра проверяйте на нём, а не на реальных агентах.
- Плагин `gitlab` и экран Reviews проверяйте на локальном GitLab (`scripts/gitlab-lab/lab`), а не на чужих MR.
- **Живые проверки на реальных агентах** стоят денег и меняют файлы. Если они нужны:
  - запускайте отдельный демон с `QCC_DATA_DIR`/`QCC_SOCKET` во временном каталоге, а рабочий
    каталог треда — тоже во временном (не `~` и не этот репозиторий);
  - для Claude используйте `--model haiku`;
  - Codex на этой машине может не спрашивать разрешений (авто-ревьюер в его конфиге), а opencode
    по умолчанию разрешает всё — это не обязательно баг моста;
  - внутри сессий Codex `PATH` пересобирается login-шеллом, поэтому агентам передаётся `QCC_BIN`.
- **GUI** проверяйте на виртуальном дисплее, а не на экране пользователя: `Xvfb :99`,
  `DISPLAY=:99 XDG_SESSION_TYPE=x11`, `WAYLAND_DISPLAY` снят, свои `QCC_DATA_DIR` и
  `QCC_PROFILE_DIR`. Страницей удобно управлять через `--remote-debugging-port`; собранное приложение
  проверяет `apps/desktop/electron/build/smoke.mjs`. Скриншоты и ввод — `imagemagick`/`xdotool` через
  `nix shell` с ревизией nixpkgs из `flake.lock`.

## Осторожно

- **Не убивайте чужие процессы.** У пользователя может работать свой `./dev desktop` / `qccd` с
  данными в `./.dev`. Не останавливайте его и не трогайте `./.dev` (`./dev clean` удаляет его).
  Его рабочее приложение из `./dev app` живёт в `~/.local/lib/qcc` с данными в
  `~/.local/share/qcc`: не запускайте `./dev app` без `QCC_APP_DIR`/`XDG_DATA_HOME`/
  `XDG_RUNTIME_DIR` во временном каталоге — команда переоткрывает его окно и перезапускает демон.
- **Никогда `pkill -f`**: шаблон совпадает с командой самого шелла и убивает его. Используйте
  `pkill -x qccd`, `pkill -x qcc-desktop` или PID.
- **Вы сами можете быть внутри треда qcc.** Тогда в окружении есть `QCC_THREAD_ID`, `QCC_SOCKET`,
  `QCC_BIN`, и `qcc thread spawn` создаст потомка вашего треда. Для тестов снимайте
  `QCC_THREAD_ID` и задавайте свой `QCC_SOCKET` (так делает `./dev`).
- Глубина делегирования ограничена (`MAX_SPAWN_DEPTH` в `crates/qcc-daemon/src/core/mod.rs`).

## Стиль

- Rust edition 2024, `unsafe_code = "forbid"`, clippy с `-D warnings`, формат — `rustfmt.toml`.
  Не оставляйте `dbg!` и `todo!`.
- Комментарии и doc-комментарии в коде — на английском, полными предложениями, объясняют «почему».
  Документация — на английском: `README.md`, `docs/`, `apps/desktop/README.md`. Файлы `docs/` —
  это и страницы сайта (`site/`): без frontmatter, первая строка — `# Заголовок`, ссылки между
  ними — относительные `other.md#anchor`; новую страницу добавьте в сайдбар `site/astro.config.mjs`. `README.ru.md` —
  русская версия витрины `README.md`; меняя одну, меняйте и другую.
- Сообщения коммитов — на английском, в повелительном наклонении или как короткое описание
  результата (`Stage 7: orchestration through the CLI, threads import and commands`). Один логический
  шаг — один коммит.
- **Работаем прямо в `main`.** Веток, worktree и PR не заводите, если об этом явно не попросили;
  коммиты — в `main`.
- **Коммитьте по ходу работы, не спрашивая.** Закончили осмысленный кусок и следующий шаг уже про
  другое — прогоните проверки, закоммитьте и идите дальше. Не копите всё в один коммит в конце.
- Меняя поведение, видимое пользователю (команды CLI, права, возможности провайдеров), обновляйте
  нужную страницу в `docs/` (для разработчиков приложения — `apps/desktop/README.md`);
  `README.md` и `README.ru.md` — если меняется то, что показано на витрине. Одна тема описана на
  одной странице, с других — короткая ссылка.

  | Что меняется | Страница в `docs/` |
  | --- | --- |
  | окно, список тредов, новый тред, меню треда, проекты в приложении, уведомления | `desktop.md` |
  | лента, вопросы и разрешения в приложении, композер, reply, голос, то, что лента рисует | `timeline.md` |
  | боковая панель, Changes, Files, комментарии к строкам, Open in editor | `side-panel.md` |
  | встроенный браузер, терминалы | `browser.md`, `terminal.md` |
  | горячие клавиши, Vim mode | `keyboard.md` |
  | экран настроек, раскладка блоков, `qcc settings` и `qcc desktop` | `settings.md` |
  | агенты: поддерживаемые, поиск программы, настройки, особенности, память | `agents.md` |
  | модели и effort; режимы разрешений | `models.md`; `permissions.md` |
  | ход треда: queue и steer, вложения, task list, фоновые задачи, сабагенты, сжатие | `running-threads.md` |
  | форк и откат; контекст, лимиты подписок и Metrics | `fork-and-rewind.md`; `context-and-limits.md` |
  | MCP-серверы; skills | `mcp.md`; `skills.md` |
  | проекты и worktree; оркестрация; automations | `projects-and-worktrees.md`; `orchestration.md`; `automations.md` |
  | экран Reviews: список, старт и чтение ревью | `reviews.md` |
  | память; секреты; удалённый доступ | `memory.md`; `secrets.md`; `remote-access.md` |
  | GitHub; GitLab | `github.md`; `gitlab.md` |
  | установка и включение плагинов; как писать плагин; возможности провайдеров | `using-plugins.md`; `plugins.md`; `provider-plugins.md` |
  | команды и флаги CLI (генерируется) | `cli.md` |
  | разработка qcc; релизы | `development.md`; `releasing.md` |
