# ACP-провайдер: как приблизить opencode и других ACP-агентов к Codex и Claude

Статус: исследование закончено (2026-12-07). Сделано по нему: задачи 1–3, 5, 6 (ветка
`task/20261207-acp-permissions`), 4 — диалект opencode 2.x (ветка `task/20261207-opencode-2x`, см.
«Сделано: opencode 2.x» в конце), 9 и 10 — название, фактическая модель и живые команды (ветка
`task/20261207-acp-session-info`, см. «Сделано: название, модель, команды»).
Внутренняя заметка: лежит в `researches/`, на сайт не попадает.

Цель — чтобы opencode, а потом и другие ACP-агенты, умели в qcc то же, что `provider-codex` и
`provider-claude-code`: подагенты, steer, fork с любой точки, честные режимы разрешений, название
треда, live-списки. Effort, `/compact`, exit code команд, `usage_update` и `opencode models
--verbose` делают другие ветки, здесь они не исследовались.

## Исходные условия и метод

- Установлен opencode **1.19.4** (`/run/current-system`). В nixpkgs, из которого собирается система,
  уже **2.0.32**: обновление системы его принесёт. 2.0.32 проверялся из `nix build nixpkgs#opencode`
  с отдельными `XDG_*_HOME`, чтобы не трогать базу и настройки 1.19.4.
- Эксперименты — Python-скрипт, который запускает `opencode acp` и гоняет JSON-RPC по stdin/stdout
  (`initialize` → `session/new` → `session/set_config_option` → `session/prompt`), пишет каждую
  строку с отметкой времени и сам отвечает на `session/request_permission`. Рабочий каталог —
  временный git-репозиторий. Модель — `opencode/big-pickle`; для claude-agent-acp — `haiku`.
- Поведение, которое по выводу не видно, читалось из исходников opencode: бинарник — бандл Bun, его
  JS достаётся через `strings` (обработчики `ACP.prompt`, `ACP.forkSession`, `permission.asked`,
  список отправляемых `sessionUpdate`).
- Сравнивалось с `ProviderCapabilities` (`crates/qcc-domain/src/provider.rs`), мостом
  `plugins/provider-acp/src/bridge.rs` и `lib.rs` у `provider-codex` и `provider-claude-code`.

## Главное

1. **В opencode 2.x read-only в qcc перестаёт защищать.** 2.0.32 не читает `OPENCODE_PERMISSION`:
   с правилами qcc агент создал файл и выполнил `touch`. Те же правила в
   `OPENCODE_CONFIG_CONTENT={"permission": …}` работают и на 1.19.4, и на 2.0.32. Это надо
   исправить до того, как система обновит opencode.
2. **Ask и AcceptEdits у opencode сейчас фактически Full.** opencode по умолчанию разрешает всё,
   кроме внешних каталогов и чтения `.env`, поэтому мосту нечего переспрашивать. Честные режимы
   задаются теми же правилами через `OPENCODE_CONFIG_CONTENT`.
3. **В 1.19 запрос разрешения от подагента не доходит до клиента, и ход зависает.** Обработчик
   `permission.asked` пропускает сессии, которых ACP-соединение не знает, а дочерняя сессия `task`
   ему неизвестна. Ход висит до `session/cancel`, после отмены запрос остаётся в `GET /permission`.
   В 2.0 это исправлено: запрос приходит в родительской сессии с
   `_meta["opencode/child-session"]`.
4. **В 2.0 подагенты видны в ACP.** Агент объявляет `_meta["opencode/child-session-updates"]`,
   шаги дочерней сессии приходят в родительской с `_meta["opencode/child-session"]`. Но
   инструмент переименован (`title: "subagent"`, в `rawInput` поле `agent`, а не
   `subagent_type`), и нынешний мост перестанет узнавать подагента. Шаги подагента сейчас
   рисуются плоско, без родителя.
5. **steer не построить.** 1.19 вливает второй `session/prompt` в текущий ход (оба ответа приходят
   в конце с одинаковым `usage`), а 2.0 сразу отвечает ошибкой `Session already has an active ACP
   prompt`. Оставляем `steer: false` — ядро уже честно ставит такие сообщения в очередь.
6. **Fork с любой точки возможен только через HTTP API самого `opencode acp`:**
   `POST /session/{id}/fork {messageID}`, затем `session/resume` форка по ACP. Проверено на 1.19.
7. **Другие агенты различаются сильнее, чем рассчитывает `Agent`.** Режимы задаются через `modes`
   или `configOptions` (а не через env), бывают только `loadSession` без resume и fork, свои
   способы входа. Чтобы агент добавлялся одной записью, в `Agent` нужно сопоставление режимов qcc
   с режимами агента, тайм-аут рукопожатия и подсказка о входе.

## 1. Подагенты

**Проверено.**
- 1.19.4: `task` приходит как `tool_call` с `kind: "think"` и `rawInput.subagent_type`. Пока
  подагент работает, его шаги в ACP не приходят. id дочерней сессии появляется **только при
  завершении**, в `rawOutput.metadata.sessionId` (там же `parentSessionId` и модель). В
  `in_progress` его нет: `gt()` в исходниках не кладёт `metadata`.
- `session/load <child>` в новом процессе проигрывает ход подагента на обычном ACP-диалекте
  (`user_message_chunk`, `tool_call`/`tool_call_update` с `rawInput` и `rawOutput`, текст), так что
  мост разобрал бы его своим же кодом.
- `opencode export <child>` отдаёт JSON сессии (`parentID`, `agent`, токены, части сообщений) за
  0,5 с. Это отдельный процесс и отдельный формат.
- `session/list` дочерние сессии не возвращает: opencode просит `roots: true`.
- `opencode acp` поднимает HTTP-сервер opencode: на 4096, если порт свободен, иначе на случайном;
  `--port N` задаёт порт явно. `GET /session/{parent}/children` показывает ребёнка через ~0,5 с
  после начала `task`. **Если после этого сделать `session/load` ребёнка по ACP, его шаги идут
  живьём** в том же соединении с `sessionId` ребёнка. Проверено: ребёнок загружен на 4,3 с, его
  `tool_call` пришли на 9–10 с, а `task` закрылся на 13,7 с. Причина в том, что обработчик событий
  ACP фильтрует их по сессиям, которые соединение знает.
- 2.0.32: шаги ребёнка приходят в родительской сессии сами, `toolCallId` вида
  `<childSession>:<callId>`, `title` вида `<описание>: <инструмент>`, в
  `_meta["opencode/child-session"]` лежат `{id, parentID, depth, title}`. Текст подагента не
  пересылается, только вызовы инструментов. У вызова-подагента в `rawInput` поля
  `agent`/`description`/`prompt`, `title: "subagent"`, id ребёнка — в
  `rawOutput.metadata.sessionID` при завершении.
- Для сравнения: claude-agent-acp 0.88 шлёт шаги подагента в той же сессии с
  `_meta.claudeCode.parentToolUseId`. В ACP SDK 1.7 есть экспериментальный `subagent_update`:
  дочерняя сессия объявляется в родительской, её события идут по тому же соединению. opencode его
  пока не использует.

**Вывод.** На 2.x можно, и дёшево. На 1.19 живой ход возможен только через HTTP, после хода —
через `session/load`.

**Оценка и рекомендация.**
- (M) Поддержать 2.x: узнавать подагента и по `rawInput.agent`/`title == "subagent"`, вкладывать
  шаги с `_meta["opencode/child-session"]` в вызов-подагента (`parent` у дельт). Родителя
  определять по открытому вызову-подагенту, у которого `description` совпадает с `title` ребёнка;
  если открыт только один, брать его. Подтверждать по `rawOutput.metadata.sessionID` при
  завершении. Заодно разбирать `_meta.claudeCode.parentToolUseId` и, когда кто-то начнёт его слать,
  `subagent_update`. Это общие ACP-пути, без ветвления по id агента.
- (M) Для 1.19, если он ещё нужен: после завершения `task` делать `session/load` ребёнка тем же
  процессом и вкладывать проигранные шаги в вызов. Живой ход через HTTP не стоит своей цены (порт,
  пароль, опрос). Если система перейдёт на 2.x, задачу можно не делать.

## 2. steer

**Проверено.**
- 1.19.4: второй `session/prompt`, отправленный, пока выполняется bash или пока модель дописывает
  финальный текст, **вливается в текущий ход**: цикл opencode видит новое сообщение пользователя и
  продолжает. Оба ответа приходят одновременно в конце, с одинаковым `usage` (это `usage`
  последнего шага). `session/cancel` отменяет оба (`stopReason: cancelled`), после этого сессия
  работает.
- 2.0.32: второй `session/prompt` **сразу** получает ошибку `-32603 Internal error: Session already
  has an active ACP prompt`.
- В спецификации ACP (SDK 1.7) метода steer нет. У claude-agent-acp и codex-acp есть
  вендорский `_meta.steering.supported`, у claude-agent-acp ещё
  `_meta.claudeCode.promptQueueing`. На claude-agent-acp второй промпт стал отдельным ходом сразу
  после первого.

**Вывод.** Нельзя: в 1.19 это недокументированное поведение, которое 2.0 убрал.

**Рекомендация.** Оставить `steer: false`. Ядро уже ставит сообщения в очередь
(`InputQueued`) и отправляет их после хода — это и есть честная очередь, работ нет. Вернуться,
если в ACP появится steer или если opencode объявит `_meta.steering`.

## 3. Fork с любой точки

**Проверено.**
- ACP `session/fork` у opencode вызывает `session.fork({sessionID})` без `messageID`, то есть
  копирует всю сессию.
- `opencode run --session X --fork` тоже форкает целиком.
- HTTP `POST /session/{id}/fork {"messageID": M}` того же процесса `opencode acp` (`--port`)
  копирует сообщения **до** `M`, не включая его (поиск через `findIndex` по точному id; неизвестный
  id — копия целиком). Затем `session/resume` форка по ACP. Проверено: две реплики «запомни APPLE /
  BANANA», форк по id второго сообщения пользователя, в форке агент помнит только APPLE. Форк
  делается за 10 мс, название получает « (fork #1)».
- Точку можно взять из ACP: у `agent_message_chunk` есть `messageId` — id сообщения ассистента. Но
  форку нужен id **следующего** сообщения, то есть первого сообщения пользователя следующего хода,
  а его ACP не показывает. Его отдаёт `GET /session/{id}/message`.

**Вывод.** Частично: только через HTTP API (`http` у плагина разрешает
`http://127.0.0.1` любого порта). На 2.x HTTP-путь не проверялся.

**Оценка и рекомендация.** (L) Сначала нужен «боковой канал» к HTTP API, ради одного fork дорого.
Схема такая: процесс запускается с `--port <свободный>` и `OPENCODE_SERVER_PASSWORD=<случайный>`
(без пароля сервер отвечает 401, а сам ACP с паролем работает). Если порт занят, процесс падает с
`ServeError`, и запуск надо повторить на другом. Точка хода — последний `messageId` ассистента.
При fork-at читаются сообщения, находится первое после точки, делается `POST …/fork`, затем
`session/resume`. Делать после перехода на 2.x и после того, как боковой канал понадобится ещё
чему-то. До тех пор оставить `ForkSupport::Latest`.

## 4. Режим plan

**Проверено.**
- В `configOptions` у opencode есть `mode` (`build`/`plan`), он ставится через
  `session/set_config_option`.
- Правила агента `plan` из исходников: `"*": allow`, `edit: deny` (кроме `.opencode/plans/*.md` и
  каталога планов), `plan_exit: allow`. **bash в plan разрешён.** В опыте модель сама отказалась
  выполнять `touch` и правку из-за системной подсказки, а `git status` выполнила. Это послушание
  модели, а не запрет.
- Как qcc показывает план и режимы у других провайдеров: plan mode как режим нет ни у одного. У
  Codex пункты `plan` идут в текст канала `TextChannel::Plan`, а `turn/plan/updated` — в
  `ItemShape::Todos`. Claude в режиме ReadOnly запускается с `--permission-mode dontAsk
  --restricted --tools Read,Grep,Glob,Bash`, plan mode Claude не используется. ACP `plan` мост
  превращает в Todos, но opencode `plan` не шлёт.

**Вывод.** Для ReadOnly plan не годится: bash не закрыт. Вместе с правилами — можно: правила
запрещают, plan подсказывает модели, что она только смотрит и предлагает.

**Рекомендация.** (S) Для ReadOnly оставить правила (см. п. 5) и дополнительно ставить `mode=plan`,
если агент его предлагает. Модель тогда не тратит ход на попытки писать. Отдельный переключатель
plan, как plan mode у Claude, не делать: это должен быть общий режим ядра для всех провайдеров, а
не особенность ACP. Его место — в задаче про общие config options (п. 8).

## 5. Разрешения

**Проверено.**
- opencode по умолчанию (агент `build`): `"*": allow`, `external_directory: ask` (кроме
  временных каталогов), чтение `*.env`: ask. С настройками пользователя (в них правил нет) промпт
  «создай файл и выполни bash» прошёл **без единого `request_permission`**. Значит, в qcc режимы
  Ask и AcceptEdits у opencode ничем не отличаются от Full.
- Варианты в запросе всегда одни и те же: `once`/`allow_once`, `always`/`allow_always`,
  `reject`/`reject_once`. У правок `kind` — `edit`, у bash — `execute`, так что нынешняя логика
  AcceptEdits в мосте подходит.
- 1.19: подагент с правилом `edit: ask` висит (п. 3 в «Главном»): ход шёл 60 с, ACP-запросов не
  было, `GET /permission` показывал ожидающий запрос `edit` дочерней сессии. 2.0: тот же сценарий
  (правила через `OPENCODE_CONFIG_CONTENT`) — запрос пришёл в родительской сессии с
  `_meta["opencode/child-session"]`, после ответа файл создан.
- `OPENCODE_PERMISSION`: 1.19 соблюдает, 2.0.32 нет (такой переменной в бандле больше нет).
  `OPENCODE_CONFIG_CONTENT='{"permission": …}'` соблюдают обе версии. В 2.0 правило `bash` по-прежнему
  работает (`git status` разрешён), хотя инструмент теперь зовётся `shell`.
- Сравнение с другими провайдерами: Claude — `manual`/`acceptEdits`/`auto`/`bypassPermissions` и
  флаги ReadOnly; Codex — sandbox, approval policy и авто-ревьюер для Auto. Режимы других
  ACP-агентов:

  | Агент | Механизм | Режимы агента → режим qcc |
  | --- | --- | --- |
  | opencode | правила конфигурации | нет своих режимов; правила задаёт qcc |
  | gemini-cli 0.47 | `modes` | `plan`→ReadOnly, `default`→Ask, `autoEdit`→AcceptEdits, `yolo`→Full |
  | goose 1.55 | `modes` и `configOptions.mode` | `chat`→(без инструментов), `approve`→Ask, `smart_approve`→Auto, `auto`→Full |
  | codex-acp 2.1 | `modes` и `configOptions.mode` | `read-only`→ReadOnly, `workspace-write`→AcceptEdits, `agent` («Auto review»)→Auto, `agent-full-access`→Full |
  | claude-agent-acp 0.88 | `modes` и `configOptions.mode` | `plan`→ReadOnly, `default`→Ask, `acceptEdits`→AcceptEdits, `auto`→Auto, `bypassPermissions`→Full |

**Вывод.** Ask, AcceptEdits и Full у opencode сделать можно. Auto — нет: своего ревьюера у
opencode нет, а Auto по смыслу (`PermissionMode::Auto`) — решение самого провайдера. У goose,
codex-acp и claude-agent-acp Auto есть как режим агента.

**Оценка и рекомендация.**
- (S, срочно) ReadOnly через `OPENCODE_CONFIG_CONTENT`. Если у пользователя эта переменная уже
  задана, сливать с ней (взять её JSON и подменить `permission`), иначе его настройки пропадут.
- (S–M) Правила на каждый режим через тот же механизм. Ask: `edit`, `bash` (кроме
  `READ_ONLY_COMMANDS`), `webfetch`, `external_directory` — `ask`, чтение и поиск — `allow`.
  AcceptEdits: `edit` — `allow`, остальное как в Ask. Full: `"*": allow`, включая
  `external_directory`. На 1.19 это вешает подагентов. Либо запрещать `task` в Ask/AcceptEdits на
  агентах без `_meta["opencode/child-session-updates"]` (без подагентов, зато без зависания), либо
  требовать 2.x. Рекомендую первое и предупреждение `ProviderWarning`.
- (S) Пересылать `request_permission` с `_meta["opencode/child-session"]` как запрос с `item` на
  вложенный вызов (п. 1).
- Auto для opencode не делать.

## 6. События ACP, которые мост игнорирует

**Проверено** (что opencode шлёт на самом деле: в бандле 1.19.4 есть только `agent_message_chunk`,
`agent_thought_chunk`, `tool_call`, `tool_call_update`, `usage_update`, `config_option_update`,
`available_commands_update`, при `session/load` ещё `user_message_chunk`):

| Событие | opencode 1.19 | opencode 2.0 | Польза для qcc |
| --- | --- | --- | --- |
| `session_info_update` (`title`) | не шлёт | есть в бандле; в опыте пришло только с `_meta["opencode/compaction"]` (`started`/`completed`, `reason: manual`) | название треда; компакция → `ContextCompacted` |
| название сессии | `session/list` → `title` (генерируется после первого хода, например «Finding function defined in calc.py») | то же | название треда |
| `current_mode_update` | не шлёт | — | у opencode режим и так виден в `config_option_update` |
| `config_option_update` | после смены модели и режима | то же | какая модель реально выбрана, если пользователь её не задал (`currentValue` в `session/new`); сейчас qcc этого не знает |
| `available_commands_update` | один раз после `session/new`: встроенные команды, команды из файлов и **skills** | то же | живой список команд вместо чтения каталогов (`Catalog`) |
| `plan` | не шлёт; список задач — инструмент `todowrite` (`kind: "other"`, `rawInput.todos` с `content`/`status`/`priority`) | — | Todos, как у Claude `TodoWrite` |
| `usage_update` | `used`, `size`, `cost` | то же | делается в другой ветке |

Ещё в ACP SDK 1.7 есть `compaction_update`, `compaction_summary_chunk`, `subagent_update`,
`notice`, `session_message`, `plan_update`/`plan_removed`, а также `elicitation/create` (вопросы
пользователю). Сейчас всё это ушло бы в `Unhandled`.

Попутно найдено: в `session/prompt` `usage` — это токены **последнего шага**
(`Ce(lastAssistantMessage)`), а не всего хода. По `opencode export`: ход из двух шагов дал
12 737 + 277 входных токенов, а в ответе только 277. `total` в мосте занижен. Об этом надо сказать
ветке, которая делает `usage_update`: сессионную сумму брать из `cost` в `usage_update` и не
складывать `usage` ответов.

**Вывод и рекомендация.**
- (S) `todowrite` → `ItemShape::Todos`: по `rawInput.todos` у инструмента с названием `todowrite`.
  Форма совпадает с записями ACP `plan`. Лучше всего — распознавать «у вызова в `rawInput` массив
  `todos` с `content`/`status`», без опоры на имя агента.
- (M) Название треда от агента. В ядре нет дельты для названия, есть только `TitleChanged` от
  пользователя или CLI. Нужна дельта вроде `session.title`, которую ядро применяет, только пока
  пользователь не переименовал тред сам. Источники: ACP `session_info_update.title` и, для
  opencode 1.x, `session/list` после первого хода. Полезно и для Claude и Codex, если они отдают
  названия.
- (S) Фактическая модель: если пользователь модель не выбрал, сообщать `currentValue` из
  `session/new` и `config_option_update`. Нужен способ передать её в проекцию `Thread`; сейчас
  модель там только из `AgentChanged`.
- (S–M) Живой список команд: запоминать последний `available_commands_update` по `cwd` в `kv`
  плагина и отдавать его в `commands()` вместе с `Catalog`. Это единственный общий для ACP способ
  узнать команды; `Catalog` у других агентов придётся писать заново.

## 7. Другие ACP-агенты

**Проверено.** Каждый агент собран через `nix build nixpkgs#…` (unfree — с
`NIXPKGS_ALLOW_UNFREE=1 --impure`), систему не трогал. `initialize` и `session/new` делались в
пустом `HOME`, где вход не нужен. Промпты отправлялись только opencode и claude-agent-acp (haiku).

| Агент (nixpkgs) | Запуск | resume / load / fork / list | Модели и режимы | Вход и прочее |
| --- | --- | --- | --- | --- |
| opencode 1.19.4 / 2.0.32 | `opencode acp` | resume, load, fork, list, close (2.0: + delete, `additionalDirectories`) | `configOptions`: `model`, `mode`, `effort` после выбора модели | `opencode models` без сессии |
| gemini-cli 0.47 | `gemini --acp` (`--experimental-acp` устарел) | только `loadSession` | старые `modes` (`default`/`autoEdit`/`yolo`/`plan`) и `models` (`auto`, `gemini-3.1-pro-preview`, …); `configOptions` нет | при просроченном OAuth **печатает в stdout ссылку и читает код из stdin**, съедая JSON-RPC, — рукопожатие висит; с ключом в env отвечает нормально; 4 `authMethods` |
| qwen-code 0.25 | `qwen --acp` | load, resume, list; fork нет | — (без входа сессию не создать) | `session/new` → `-32000 Authentication required` с `authMethods` |
| goose 1.55 | `goose acp` | load, list, delete, close; resume и fork нет | `modes` и `configOptions`: `provider`, `mode`, `model`, `thinking_effort` (`thought_level`) | шлёт `usage_update` уже при `session/new`, есть команда `compact` |
| codex-acp 2.1 | `codex-acp` | resume, load, fork, list, close, delete, `additionalDirectories`, `subagents` | `models` (`gpt-…[effort]`) и `configOptions`: `mode`, `collaboration_mode` (`plan`), `model`, `reasoning_effort`, `fast-mode` | `_meta.steering`; для qcc дублирует `provider-codex` |
| claude-agent-acp 0.88 | `claude-agent-acp` | resume, load, fork, list, close, delete, `additionalDirectories`, `subagents` | `modes` и `configOptions`: `mode`, `model`, `effort`, `fast`, `agent` | `_meta.steering`, вложенность через `_meta.claudeCode.parentToolUseId`; дублирует `provider-claude-code` |
| github-copilot-cli 1.0.98 | `copilot --acp` | load, list, close | — (без подписки `session/new` → 403) | `authMethods` с `_meta["terminal-auth"]` (команда входа) |
| cursor-cli (2026-10-01) | — | — | — | обёртка nixpkgs падает с segfault на `node --version`; ACP не проверен |
| kimi-cli, auggie | — | — | — | в nixpkgs нет |

**Чем диалекты отличаются от того, на что рассчитан мост.**
- Продолжение сессии: у gemini и copilot только `session/load` (проигрыш истории). Мост это умеет
  (`replaying`). У goose нет resume, но load есть. Fork есть только у opencode, codex-acp и
  claude-agent-acp — мост корректно смотрит на `sessionCapabilities.fork`, а
  `Agent::fork` дублирует это знание.
- Модель: мост ставит её только через `session/set_config_option` с `configId: "model"`. gemini
  `configOptions` не знает, ему нужен старый `session/set_model` (`models.availableModels`). У
  codex-acp модель с effort в квадратных скобках в `models`, а в `configOptions` — отдельно.
- Режимы разрешений: у всех, кроме opencode, режим — это значение `mode`
  (`session/set_mode` или `set_config_option`), а не переменная окружения. `read_only_env`
  подходит только opencode.
- Модели без сессии: `models_args` есть только у opencode. Общий способ для любого ACP-агента —
  короткий процесс `initialize` → `session/new` → прочитать `configOptions`/`models` →
  `session/close` (и `session/delete`, если есть), затем убить процесс. Без токенов, 1–3 с, но
  opencode при этом сохраняет пустую сессию «New session …» в своей истории — у него лучше
  оставить `opencode models`.
- Вход: никто из агентов не умеет войти сам. Без входа одни отвечают ошибкой (qwen, copilot),
  другие висят (gemini). Мост ждёт рукопожатие без тайм-аута.
- Дополнительные каталоги: opencode 2.0, codex-acp и claude-agent-acp объявляют
  `additionalDirectories`, а мост рассказывает о них текстом в первом промпте.

**Чего не хватает, чтобы агент добавлялся одной записью в `AGENTS`.**
1. `modes: &[(PermissionMode, &str)]` — значение режима агента для каждого режима qcc. Мост ставит
   его после `session/new` через `set_config_option` (`configId: "mode"`) или старый
   `session/set_mode`, смотря что агент объявил. `permission_modes` берётся из этой таблицы, а не
   из фиксированного списка; ReadOnly — из таблицы или из `read_only_env`.
2. Выбор модели через `set_config_option` или `session/set_model` по тому, что пришло в
   `session/new`.
3. Тайм-аут рукопожатия (например, 30 с) с понятной ошибкой: «агент не ответил; возможно, нужен
   вход: `<authMethods[].description>`». Ошибку `-32000` и `authMethods` тоже превращать в такое
   сообщение.
4. `models_args: None` → общий ACP-пробник моделей (см. выше).
5. `Agent::fork` удалить: решает `sessionCapabilities.fork`. Так же сделать с
   `additionalDirectories`: передавать каталоги в `session/new`, если агент их объявил.
6. Права `process` в `plugin.toml` — отдельная строка на агента; это нормально.

После этого gemini, qwen, goose и copilot — по записи на каждого плюс иконка и проверка вживую.
codex-acp и claude-agent-acp добавлять не нужно: у qcc есть родные провайдеры, которые умеют
больше. Но они хорошо подходят, чтобы проверять общие ACP-пути (подагенты, `_meta.steering`,
`additionalDirectories`).

## 8. Прочее: UX-пробелы ACP-тредов

- **Открытый HTTP-сервер.** Каждый ACP-тред opencode поднимает HTTP API opencode на
  `127.0.0.1:4096` (или на случайном порту) **без пароля**. Любой локальный процесс может через
  него отправить сообщение агенту, а тот выполнит bash. Безопасность из браузера (CORS, «простые»
  POST) не проверялась. `OPENCODE_SERVER_PASSWORD=<случайный>` закрывает сервер (401), ACP при
  этом работает. Это дёшево и нужно независимо от бокового канала (S).
- **Название треда** — первая строка сообщения, хотя opencode генерирует хорошие названия (п. 6).
- **Модель «по умолчанию» не видна** в треде, если пользователь её не выбрал (п. 6).
- **Компакция в 2.0** приходит как `session_info_update._meta["opencode/compaction"]`. Ветке
  `/compact` её надо учесть, если она рассчитана только на 1.19.
- **Зависание без входа** (gemini) и ошибка входа как «agent refused to start a session» без
  подсказки (п. 7).
- **Фикстуры** записаны только на 1.19.4. Для 2.x нужен свой набор (подагент, разрешение
  подагента, компакция), иначе conformance-тесты не заметят расхождений диалекта.
- **Отключение MCP-серверов на ходу** (`mcp_live`) и **лимиты аккаунта** (`rate_limits`): в ACP
  их нет, opencode их не даёт — оставить как есть.

## План задач

Каждую задачу можно отдать отдельной сессии. Внутри приоритета порядок — по выгоде на единицу
работы. Оценка: S — до полудня, M — 1–2 дня, L — больше.

**P0 — безопасность и честность режимов**
1. **(S) Read-only через `OPENCODE_CONFIG_CONTENT`.** Заменить `OPENCODE_PERMISSION` на
   `OPENCODE_CONFIG_CONTENT={"permission": …}` и слить с переменной пользователя, если она задана.
   Проверить вживую на 1.19.4 и 2.0.32 (`nix build nixpkgs#opencode`, отдельные `XDG_*_HOME`).
   Обновить тест `opencode_read_only_rules…`.
2. **(S) Пароль на HTTP-сервер opencode.** Передавать в env процесса случайный
   `OPENCODE_SERVER_PASSWORD` (WASI `random`) и проверить, что ход, разрешения и resume работают.
3. **(M) Честные Ask и AcceptEdits у opencode.** Правила на каждый режим (п. 5) через тот же
   механизм. На агенте без `_meta["opencode/child-session-updates"]` в этих режимах запрещать
   `task` и предупреждать. Full — `"*": allow`. Описать в `docs/`, что значат режимы у opencode.

**P1 — opencode 2.x и подагенты**
4. **(M) Диалект opencode 2.x.** Узнавать подагента по `rawInput.agent`/`title: "subagent"`;
   вкладывать шаги и запросы разрешений с `_meta["opencode/child-session"]` в вызов-подагента;
   компакцию из `session_info_update._meta["opencode/compaction"]` — в `ContextCompacted`
   (согласовать с веткой `/compact`); передавать дополнительные каталоги через
   `additionalDirectories`, если агент их объявил. Записать фикстуры 2.x
   (`scripts/fixtures/record-*.py` + `redact.py`). Заодно поддержать
   `_meta.claudeCode.parentToolUseId`.
5. **(S) `todowrite` → Todos.** Вызов с `rawInput.todos` превращать в `ItemShape::Todos`.
6. **(S) Сообщить ветке usage**, что `usage` ответа `session/prompt` — это последний шаг, а не ход
   (п. 6), и что при steer на 1.19 он приходит дважды.

**P2 — общий ACP и UX**
7. **(M) Агент как запись.** В `Agent`: таблица режимов, выбор модели через `set_model` или
   `set_config_option`, тайм-аут рукопожатия с подсказкой о входе из `authMethods`, общий
   ACP-пробник моделей; убрать `Agent::fork`. Покрыть тестами моста на синтетических
   `initialize`/`session/new` gemini и goose из этого документа.
8. **(S каждый) Агенты gemini-cli, qwen-code, goose, copilot** — по записи, иконке и правам
   `process`. Проверка вживую — у пользователя, когда он войдёт в нужный аккаунт: в этой сессии
   рабочего входа не было ни у одного из них.
9. **(M) Название треда от агента.** Дельта `session.title` в домене, протоколе и ядре (ядро
   применяет её, пока пользователь не переименовал тред сам); ACP-мост: `session_info_update.title`
   и `session/list` после первого хода для opencode 1.x. Поднять `PROTOCOL_VERSION` и API плагинов
   по правилам репо.
10. **(S–M) Фактическая модель и живой список команд.** `currentValue` модели в проекции треда;
    последний `available_commands_update` в `kv` по `cwd` для `commands()`.

**P3 — дорого или по требованию**
11. **(M) Подагенты на 1.19 после хода** — `session/load` ребёнка по
    `rawOutput.metadata.sessionId` и вложение проигранных шагов. Делать, только если система
    останется на 1.x.
12. **(L) Fork с любой точки** через боковой HTTP-канал (`--port`, пароль из задачи 2, повтор
    запуска при `ServeError`, `GET …/message`, `POST …/fork`, `session/resume`). Сначала
    проверить на 2.x. Делать, когда боковой канал понадобится ещё для чего-то.
13. **(L) Общие config options** — показывать в composer самоописанные `configOptions` агента
    (`mode`/`agent`/`fast` …), обобщив работу ветки effort. Тогда же решать, нужен ли plan как
    общий режим ядра для всех провайдеров.

Не делать: steer для ACP (п. 2), Auto для opencode (п. 5), plan как замену ReadOnly (п. 4).

## Сделано: opencode 2.x (2026-12-07)

Проверено вживую на 2.0.32 (`nix build nixpkgs#opencode`, отдельные `XDG_*_HOME`, модель
`zai-coding-plan/glm-5.3-flash`: бесплатные модели opencode на 2.x отвечали «Free usage limit
reached») — прямым JSON-RPC и через отдельный демон qcc. На 1.19.4 после изменений проверены
модели, Ask с подагентом и usage.

Что работает на 2.x без изменений: рукопожатие, resume/load/fork, effort через `thought_level`,
картинки, exit code (`rawOutput.metadata.exit`), cancel, MCP-серверы qcc, Ask/Full через
`OPENCODE_CONFIG_CONTENT`, `/compact`, usage (в ответе на `session/prompt` — весь ход).

Что пришлось менять или оказалось не так, как в исследовании:
- **Модели.** У 2.x нет `opencode models --verbose`; детали моделей отдаёт
  `opencode api --standalone GET /api/model` (JSON: `providerID`, `id`, `variants[].id`,
  `limit.context`, `capabilities.input` — массив). Без `--standalone` команды 2.x (`models`, `api`,
  `auth list`, `debug …`) запускают фоновый `opencode serve --service` и оставляют его жить.
  `opencode acp` сам его не трогает: у него свой `serve --stdio --port 0` со случайным паролем,
  который умирает вместе с ним (проверено `kill -9`).
- **Версия до запуска.** Правила задаются в env до рукопожатия, поэтому провайдер помнит major
  версии: `opencode --version` (`1.19.4` / `opencode v2.0.32`, 0,1–0,3 с) перед каждым списком
  моделей (по нему же выбирается команда списка) и `agentInfo.version` каждой сессии. Пока версия
  неизвестна, правила — безопасные для 1.x. Для цепочки «версия → список» в SDK появился
  `Probes::start_answering` (отвечает на чужой токен).
- **Подагенты в Ask на 2.x** работают под теми же правилами, что и главный агент: запрос
  разрешения приходит в родительской сессии и вкладывается под вызов. На 1.x — по-прежнему только
  чтение. Ключи `task` и `bash` в правилах 2.x действуют на `subagent` и `shell` (при
  `task: {"*": "deny"}` инструмент `subagent` пропадает); на 2.x qcc пишет и новые имена.
- **Шаги подагента на 2.x приходят целиком**, а не только вызовы инструментов, как записано в п. 1:
  `agent_thought_chunk` и `agent_message_chunk` тоже с `_meta["opencode/child-session"]`. Мост
  ведёт для подагента свои текстовые потоки под его вызовом, снимает префикс `<описание>: ` с
  заголовков, считает его вызовы (`tool_uses`) и разворачивает отчёт из `<subagent …>` (и
  `<task …><task_result>` 1.x). Родитель ищется по `parentID` и `description`, вложенные подагенты
  тоже.
- **`todowrite` в 2.x нет** (инструменты 2.0.32: `edit`, `glob`, `grep`, `question`, `read`,
  `shell`, `skill`, `subagent`, `webfetch`, `websearch`, `write`, `execute`). `execute` — «code
  mode»: через него идут и MCP-вызовы (`tools.qtest.secret_word()`), в `rawOutput.metadata.toolCalls`
  видно, какие инструменты он вызвал.
- **Правки.** У `write` в 2.x `rawInput` — `path`/`content`, у `edit` — `oldString`/`newString`;
  диф приходит как ACP-элемент `content` типа `diff` (`oldText`/`newText`). Мост строит диф из него,
  а без него — из входа (это заодно добавило диф правкам 1.x без запроса разрешения).
- **Отказ в разрешении** на 2.x завершает ход с `stopReason: "cancelled"` (1.x давал модели
  продолжить); в qcc такой ход — interrupted.
- **Компакция** приходит как `session_info_update._meta["opencode/compaction"]`; своя `/compact`
  по-прежнему отмечается по ответу на промпт, а компакция без запроса qcc — как
  `ContextCompacted { automatic: reason != "manual" }`. После компакции `usage_update` не приходит.
- **Команды и skills.** `available_commands_update` 2.x: `init`, `review`, `compact` и команды из
  файлов (те же каталоги); skills в нём больше нет. Skills 2.x ищет там же, где 1.x, плюс оба
  читают `.opencode/skill` и `~/.config/opencode/skill` — каталог qcc их добавил. Встроенные skills
  (`customize-opencode` в 1.x, `opencode` и `report` в 2.0) qcc не показывает.
- `OPENCODE_SERVER_PASSWORD` 2.x для `acp` не нужен (stdio-сервер его удаляет и берёт свой), qcc
  передаёт его ради 1.x.

Осталось:
- `additionalDirectories` в `session/new` (2.x объявляет) — каталоги по-прежнему текстом.
- ~~Название треда от агента (`session_info_update.title`) — п. 9 плана.~~ Сделано, см. ниже.
- Fork с любой точки через HTTP — на 2.x сервер `acp` теперь stdio-шный со своим паролем, бокового
  канала через него не сделать; нужен другой путь.
- Список моделей не получает env, заданный агенту в настройках qcc (`provider … env`): модели
  провайдеров, ключ которых передан только так, в списке не видны (было и на 1.x).
- Встроенные skills opencode в каталоге qcc.

## Сделано: название, модель, команды (2026-12-07)

Проверено вживую на 1.19.4 и 2.0.32 прямым JSON-RPC (`zai-coding-plan/glm-5.3-flash`; ключ 2.x
берёт из env `ZHIPU_API_KEY`: `auth.json` 1.x он не читает, у него свои учётные данные в базе) и
через отдельный демон qcc.

- **Название.** Ни 1.19.4, ни 2.0.32 не шлют `session_info_update` с `title`: в бандле 2.0.32 он
  встречается только с `_meta` компакции и повторов запроса (`retry`). Название есть в
  `session/list` уже к концу первого хода (обе версии, «What calc.py defines»); до этого —
  `New session - <ISO-дата>`. Мост после каждого хода агента с `sessionCapabilities.list` спрашивает
  `session/list` по `cwd` и берёт `title` своей сессии; заглушку отсекает `Agent::untitled_prefix`.
  `session_info_update.title` (по спецификации ACP) тоже принимается — для других агентов.
- **Ядро.** Дельты `session-title`, `session-model`, `session-commands` (API плагинов 0.12), события
  `session/title` и `session/model`, в проекции `Thread` — `named` (название дано в qcc:
  `thread/title`, оно же `--title` и имя форка), `session_model`, `session_effort` (протокол 27).
  Название от агента применяется, только пока `named` не стоит. Команды сессии держит движок треда
  в памяти, пока сессия жива; `provider.commands` с `thread` отвечает ими.
- **Модель.** `configOptions` с `category: "model"` и `"thought_level"` из ответов
  `session/new|resume|load|fork`, `set_config_option` и `config_option_update`; сообщается, когда qcc
  закончил выбирать модель и effort, и при каждом изменении. У 2.x без выбранного effort
  `currentValue` — `"default"`: это не уровень, qcc его не показывает. 1.19 после выбора модели
  сообщает конкретный уровень (`low`). Codex: `model`/`reasoningEffort` из ответа `thread/start` и
  `model/rerouted`; Claude Code: `model` из `init`.
- **Команды.** 2.x шлёт `available_commands_update` сразу после `session/new`, 1.19 — с первым
  промптом (и в нём skills, включая встроенный `customize-opencode`). `input.hint` → `argument_hint`.
- **Фикстуры.** `redact.py` теперь оставляет `configOptions` (из моделей — только текущую) и
  команды; записывать с временным `HOME`. Реплей testkit подставляет в ответы id, с которыми мост
  отправил запросы: лишний запрос (`session/list`) больше не сбивает старые записи.

Не вошло: источник (`source`) у команд из живого списка (ACP его не сообщает); название от Claude
Code (его заголовки в stream-json не приходят).

