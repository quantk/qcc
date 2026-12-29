<p align="center">
  <img src="docs/images/banner.svg" alt="qcc — центр управления кодовыми агентами" width="100%">
</p>

<p align="center">
  <img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-eaa953?style=flat-square">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2024-1d212a?style=flat-square&logo=rust&logoColor=white">
  <img alt="Electron" src="https://img.shields.io/badge/Electron-43-1d212a?style=flat-square&logo=electron&logoColor=9FEAF9">
  <img alt="Plugins: WebAssembly" src="https://img.shields.io/badge/plugins-WebAssembly-1d212a?style=flat-square&logo=webassembly&logoColor=white">
  <img alt="Platform: Linux" src="https://img.shields.io/badge/platform-Linux-1d212a?style=flat-square&logo=linux&logoColor=white">
</p>

<p align="center">
  <b>Claude Code, Codex, opencode, Antigravity, Cursor и DeepSeek Harness — параллельно.<br>
  Все агенты в одном месте: отвечайте тому, кому вы нужны, и пусть агенты поручают работу агентам.</b>
</p>

<p align="center">
  <a href="#возможности">Возможности</a> ·
  <a href="#поближе">Скриншоты</a> ·
  <a href="#начало-работы">Начало работы</a> ·
  <a href="https://qcc.quantick.dev">Сайт</a> ·
  <a href="docs/README.md">Документация</a> ·
  <a href="README.md">English</a>
</p>

<p align="center">
  <img src="docs/images/demo.gif" alt="Лид запускает трёх потомков в их собственных git worktree; они появляются под ним в сайдбаре, один просит разрешения запустить тесты и получает его из вкладки Agents в боковой панели, а лид подводит итог их работы, называя каждого потомка чипом, который открывает его тред" width="100%">
  <br>
  <sub><i>Лид раздаёт три задачи потомкам в их собственных worktree. Они работают бок о бок под ним в сайдбаре; один ждёт разрешения запустить тесты, ответ даётся из вкладки Agents в боковой панели, и лид отчитывается.</i></sub>
</p>

---

Своего агентского цикла у qcc нет. Работают настоящие CLI агентов, а qcc ведёт их сессии как
**треды**: хранит ленту каждого треда в журнале, изолирует треды в git worktree, позволяет агентам
запускать других агентов и расширяется плагинами на WebAssembly.

## Возможности

<table>
  <tr>
    <td width="33%" valign="top">
      <h3>🧵 Одна лента для всех агентов</h3>
      У Claude Code, Codex, opencode, Antigravity, Cursor и DeepSeek Harness разные протоколы. qcc переводит каждый в одну и ту же ленту:
      сообщения, команды с выводом, правки с диффами, вызовы инструментов и MCP, запросы разрешений
      и вопросы, а также список задач агента, который он отмечает по ходу работы.
    </td>
    <td width="33%" valign="top">
      <h3>🛰️ Много агентов сразу</h3>
      Список тредов показывает, кто ждёт вас, кто работает, кто закончил и какие из свободных
      агентов ещё ждут фоновую задачу или таймер. Поиск, фильтры по состоянию, закреплённые треды.
      Метрики токенов, ходов и инструментов во времени.
    </td>
    <td width="33%" valign="top">
      <h3>✋ Ответ откуда угодно</h3>
      Разрешить команду или ответить на вопрос агента можно в его треде, в списке потомков у
      родителя, из CLI или из браузера телефона в домашней сети.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3>🌿 Изолированные worktree</h3>
      Тред может получить собственный git worktree на своей ветке. Посмотрите изменения,
      прокомментируйте строки, как в код-ревью, и наложите или смёржите работу в свой checkout.
    </td>
    <td valign="top">
      <h3>🪆 Агенты запускают агентов</h3>
      Агенты делегируют через CLI <code>qcc</code>. Потомки наследуют проект, модель и режим
      разрешений родителя и никогда не работают свободнее него.
    </td>
    <td valign="top">
      <h3>🔀 Смена на ходу</h3>
      Между ходами можно сменить модель, effort, режим разрешений и даже агента; новый агент
      получает переписку. Сообщение можно поставить в очередь или подмешать в идущий ход. Тред
      можно форкнуть с любого ответа, чтобы попробовать другой путь.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3>🔍 Видимый контекст</h3>
      Насколько заполнено контекстное окно, чем оно занято (системный промпт, инструменты, MCP,
      memory, skills), как оно росло от запроса к запросу, сжатие по запросу. Сколько осталось от лимитов подписок Claude и Codex —
      всегда на виду в сайдбаре.
    </td>
    <td valign="top">
      <h3>🧰 Общая настройка</h3>
      MCP-серверы, skills и настройки агентов хранит демон и передаёт каждому агенту в дополнение к
      его собственной конфигурации.
    </td>
    <td valign="top">
      <h3>🧩 Всё — плагины</h3>
      Провайдеры, worktree и оркестрация — обычные плагины <code>wasm32-wasip2</code> с явными
      правами. Ваш может добавить команды, skills, настройки, экраны и вкладки.
    </td>
  </tr>
  <tr>
    <td colspan="3" valign="top">
      <h3>🖥️ Браузер и терминалы рядом с разговором</h3>
      Откройте dev-сервер или свой шелл в боковой панели треда. Агенты работают с теми же страницами и
      терминалами через <code>qcc browser</code> и <code>qcc terminal</code>: видно, что они делают, и можно забрать управление.
    </td>
  </tr>
</table>

## Поближе

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/timeline.png" alt="Тред в worktree: правки агента с подсвеченными диффами, запущенные тесты и коммит, ответ и итоговая строка хода; боковая панель показывает, насколько заполнено контекстное окно, чем оно занято и размер каждого запроса">
      <p align="center"><b>Лента</b><br><sub>Команды, правки с подсвеченными диффами и ответ. Рядом — контекстное окно: чем занято и как росло от запроса к запросу.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/changes.png" alt="Тред в worktree с открытой в боковой панели вкладкой Changes рядом с разговором: дифф новых файлов и комментарий к строке, готовый к отправке агенту">
      <p align="center"><b>Ревью</b><br><sub>Комментарии к строкам диффа worktree, отправка их агенту, наложение или merge.</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/orchestration.png" alt="Тред-лид, у которого закончили все три потомка: ответ называет каждого чипом, открывающим его тред, а сами потомки стоят под лидом в сайдбаре">
      <p align="center"><b>Оркестрация</b><br><sub>Лид раздал три задачи, дождался их и отчитывается. Каждый потомок — чип, который открывает его тред.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/agents.png" alt="Вкладка Agents в боковой панели треда-лида: один потомок закончил, другой работает, третий ждёт разрешения выполнить команду, кнопки Allow и Deny прямо на его карточке">
      <p align="center"><b>Агенты</b><br><sub>Что делает каждый потомок треда. Ответ на запрос разрешения прямо с карточки.</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/browser.png" alt="Dev-сервер проекта в боковой панели рядом с разговором: агент подсветил просроченные счета и нажал фильтр Overdue; плашка сообщает, что страницей пользуется Claude Code, рядом кнопка Take over">
      <p align="center"><b>Браузер</b><br><sub>Агент проверяет свою правку на странице, которую видно рядом с чатом. Управление можно забрать в любой момент.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/terminal.png" alt="Терминал в боковой панели, открытый агентом, рядом с разговором: наблюдатель тестов показал одно падение, а после исправления — все шесть тестов зелёные">
      <p align="center"><b>Терминал</b><br><sub>Тесты или dev-сервер, запущенные агентом, продолжают работать там, где их можно смотреть и куда можно печатать.</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/mcp.png" alt="Экран MCP-серверов: счётчики готовых, ждущих входа и выключенных серверов, серверы, которые qcc даёт каждому агенту, с переключателем у каждого, и сервер из собственного конфига агента">
      <p align="center"><b>MCP-серверы</b><br><sub>Серверы, которые qcc даёт каждому агенту, с переключателем у каждого, рядом с собственными серверами агентов и их состоянием по тредам.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/skills.png" alt="Экран Skills: установленные skills Claude Code списком и текст одного из них рядом">
      <p align="center"><b>Skills</b><br><sub>Skills qcc и каждого агента в одном списке. Открыв один, видно его текст, исходник и файлы.</sub></p>
    </td>
  </tr>
  <tr>
    <td colspan="2" valign="top">
      <img src="docs/images/remote.png" alt="qcc в браузере телефона, три экрана: список тредов с одним ждущим, запрос разрешения с кнопками Allow и Deny и сводка лида о работе потомков">
      <p align="center"><b>С телефона</b><br><sub>То же приложение в браузере через удалённый доступ: видно, кто вас ждёт, и можно ответить. Уведомления приходят и при закрытой странице.</sub></p>
    </td>
  </tr>
</table>

## Как это устроено

```mermaid
flowchart LR
  app["🖥️ Desktop-приложение"] --> qccd
  cli["⌨️ CLI qcc"] --> qccd
  agentcli["🤖 агенты через CLI"] --> qccd
  qccd[("qccd<br>демон · SQLite-журнал")]
  subgraph plugins ["WASM-плагины"]
    claude["provider-claude-code"]
    codex["provider-codex"]
    acp["provider-acp"]
    agy["provider-agy"]
    cursor["provider-cursor"]
    dsh["provider-dsh"]
    wt["env-git-worktree"]
    orch["orchestration"]
    notify["notify"]
    gh["github"]
    gl["gitlab"]
  end
  qccd --> claude --> c1["claude -p"]
  qccd --> codex --> c2["codex app-server"]
  qccd --> acp --> c3["opencode acp"]
  qccd --> agy --> c4["agy acp"]
  qccd --> cursor --> c5["agent acp"]
  qccd --> dsh --> c6["dsh acp"]
  qccd --> wt --> git["git"]
  qccd --> orch
  qccd --> notify -. "notification.show" .-> app
  qccd --> gh -. "https" .-> github["GitHub API"]
  qccd --> gl -. "https" .-> gitlab["GitLab API"]
```

- **`qccd`** — демон: треды, журнал событий и хост плагинов. Агенты продолжают работать, когда
  приложение закрыто.
- **`qcc`** — CLI, у каждой команды есть `--json`. Через тот же CLI агенты запускают других агентов
  и ждут их.
- **Desktop-приложение** (Electron + React) — пульт поверх того же демона.

Главное правило: *мост знает диалект, ядро знает ленту.* Ядро никогда не ветвится по тому, с каким
агентом говорит, а встроенные плагины пользуются тем же публичным API, что и ваши.

## Начало работы

Релизы для Linux (x86_64, aarch64) и macOS (Apple Silicon) — на
[странице релизов](https://github.com/quantk/qcc/releases); для Mac на Intel последним был 0.12.1.

Способов установки два; подробности — в [Installation](docs/installation.md).

**Linux (кроме NixOS) и macOS:** одна команда ставит CLI и демон (`qcc` и `qccd`, в
`$XDG_BIN_HOME` или `~/.local/bin`) и десктоп-приложение, без root:

```sh
curl -LsSf https://raw.githubusercontent.com/quantk/qcc/main/install.sh | sh
```

На Linux x86_64 приложение встаёт в `~/.local/lib/qcc-desktop` с пунктом в меню приложений; ему
нужна Ubuntu 22.04 или равная ей система, а начиная с Ubuntu 23.10 — [ещё один шаг или
`.deb`](docs/installation.md#the-sandbox-on-ubuntu). На macOS (12 или новее) `qcc.app` копируется в
`/Applications`, а если туда нельзя писать — в `~/Applications`. Для Linux aarch64 сборки приложения нет, там ставятся
только CLI и демон. Без приложения — `sh -s -- --no-desktop` (или `QCC_NO_DESKTOP=1`), конкретный
релиз — `QCC_VERSION=vX.Y.Z`. Приложение запускает свой `qccd`, если демон не запущен; приложение и
CLI держите из одного релиза.

**Nix и NixOS:** ставьте через flake. На NixOS только так и получится запустить приложение:
AppImage из `install.sh` там не стартует. Flake собирает CLI, демон и приложение из исходников
(бинарного кэша нет, так что первая сборка займёт время):

```sh
nix profile install github:quantk/qcc      # приложение, qcc и qccd
```

`nix run github:quantk/qcc` открывает приложение без установки. Как input во flake:
`inputs.qcc.url = "github:quantk/qcc";` и `inputs.qcc.packages.${pkgs.system}.default` в
`environment.systemPackages` или `home.packages`; см.
[Installation](docs/installation.md#nix-and-nixos).

**Из исходников:** qcc разрабатывается на Linux. Всё собирается внутри Nix flake, и `./dev`
заходит в него сам.

```sh
git clone https://github.com/quantk/qcc.git && cd qcc
./dev app        # собрать release, поставить в ~/.local/lib/qcc и открыть приложение
```

CLI такой сборки — `~/.local/lib/qcc/qcc`; добавьте этот каталог в `PATH`, чтобы звать его как
`qcc`. У установленного релиза `qcc` уже в `PATH`.

Установите нужных агентов (`claude`, `codex`, `opencode`, `agy`, `agent`, `dsh`) и войдите в них как обычно: qcc найдёт
их в `PATH`, а в настройках можно указать конкретный файл. Дальше:

```sh
qcc thread spawn --provider claude-code --permission-mode ask --prompt 'что в этом каталоге?' --follow
qcc thread spawn --provider codex --env git-worktree --prompt 'добавь тесты для парсера'
qcc thread list
qcc thread send <thread-id> 'и ещё вот что' --steer
qcc thread diff <thread-id>
qcc thread deliver <thread-id>     # наложить работу из worktree на свой checkout
```

Агентов ещё нет? `./dev demo` прогоняет несколько тредов встроенного тестового агента `echo` на
временном демоне.

| Агент       | Провайдер     | Через                    | Проверено на версии |
| ----------- | ------------- | ------------------------ | ------------------- |
| Claude Code | `claude-code` | `claude -p`, stream-json | Claude Code 2.1.325, 2.1.332 |
| Codex       | `codex`       | `codex app-server`       | codex-cli 0.166.0   |
| opencode    | `opencode`    | `opencode acp`           | opencode 1.19.4, 2.0.32 |
| Antigravity | `agy`         | `agy acp`                | Antigravity CLI 1.5.27  |
| Cursor      | `cursor`      | `agent acp`              | Cursor Agent / grok 2.0.25 |
| DeepSeek Harness | `dsh`    | `dsh --profile acp`      | DeepSeek Harness 0.3.0-rc.5 |

## Документация

Подробная документация — на английском, в том числе на сайте с поиском:
**[qcc.quantick.dev](https://qcc.quantick.dev)**. Начните с [quick start](docs/quick-start.md) и
[concepts](docs/concepts.md); все команды — в [CLI reference](docs/cli.md).

| | |
| --- | --- |
| 🖥️ [Desktop app](docs/desktop.md) | окно и список тредов; [лента](docs/timeline.md), [боковая панель и изменения](docs/side-panel.md), [браузер](docs/browser.md), [терминал](docs/terminal.md), [горячие клавиши](docs/keyboard.md), [настройки и раскладка](docs/settings.md) |
| 🤖 [Agents](docs/agents.md) | поддерживаемые агенты, их настройки; [модели, effort и смена агента](docs/models.md) |
| 🛡️ [Permission modes](docs/permissions.md) | что агенту можно без вопроса, по агентам |
| 🧵 [Running threads](docs/running-threads.md) | queue и steer, вложения, task list, фоновые задачи, сабагенты, сжатие; [форки и откат](docs/fork-and-rewind.md) |
| 📊 [Context, limits and metrics](docs/context-and-limits.md) | чем занят контекст, лимиты подписок, продолжение после лимита, расход |
| 🔌 [MCP servers](docs/mcp.md) | один набор серверов для всех агентов, вход по OAuth; [skills и slash-команды](docs/skills.md) |
| 🌿 [Projects and worktrees](docs/projects-and-worktrees.md) | проекты, изолированные worktree, возврат работы, комментарии к изменениям |
| 🪆 [Orchestration](docs/orchestration.md) | агенты запускают агентов, наследование режима, `handoff` и `review` |
| ⏰ [Automations](docs/automations.md) | промпты агенту по расписанию: cron или интервалы, наложение и пропуск запусков, история |
| 🧠 [Memory](docs/memory.md) | одна память на всех агентов вместо собственной у каждого: записи, которые сохраняют агенты, индекс в начале каждой сессии, поиск, отзыв и отмена |
| 🔑 [Secrets](docs/secrets.md) | токены и пароли, которыми агенты пользуются, не видя их: хранение в keyring, `qcc secret exec` со скрытием значений в выводе, запрос у пользователя через скрытое поле |
| 📱 [Remote access](docs/remote-access.md) | приложение в браузере телефона, с уведомлениями |
| 🐙 [GitHub](docs/github.md) | pull request'ы ветки треда рядом с тредом: checks, возможность слить, ревью, неразрешённые review threads; сторож, который будит агента при упавших checks, ревью и конфликтах; github.com и GitHub Enterprise |
| 🦊 [GitLab](docs/gitlab.md) | merge request'ы ветки треда рядом с тредом: pipeline, возможность слить, approvals, открытые обсуждения; сторож, который будит агента при упавшем pipeline, комментариях и конфликтах; экран [Reviews](docs/reviews.md) с merge request'ами, которые ждут вашего ревью: каждый открывается целиком в своём worktree, о его строках можно спросить агента, а на обсуждения — ответить и закрыть их; gitlab.com и self-hosted |
| 🧩 [Plugins](docs/using-plugins.md) | установка и права; [как написать плагин](docs/plugins.md), [плагины-провайдеры](docs/provider-plugins.md) |
| 🛠️ [Development](docs/development.md) | команды разработки, устройство, записанный трафик агентов |

Работаете с репозиторием через кодового агента? Правила кодовой базы — в [AGENTS.md](AGENTS.md).

## Лицензия

MIT.
