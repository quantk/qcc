# Голосовой ввод в поле сообщения: две пробы

Статус: **реализовано в два шага.** 2026-12-14 (ветка `task/20261214-voice-input`) — распознавание
через вход Codex; что вышло не так, как задумано, — в разделе «Реализация». 2026-12-28 (ветка
`task/20261228-local-voice`) — модели на этом компьютере, живой текст и выбор распознавателя: раздел
«Локальные модели и живой текст» в конце; где он расходится с написанным выше, верен он. Ниже —
пробы, на которых строился первый шаг.
Внутренняя заметка: лежит в `researches/`, на сайт не попадает.

Цель — снять два риска до того, как делать голосовой ввод в composer desktop-приложения:
1. можно ли распознавать речь через вход Codex (как делает приложение bb), без своего ключа;
2. можно ли писать звук с микрофона прямо в webview (WebKitGTK под Tauri 2).

## Задуманная схема

- Запись во фронтенде: `getUserMedia` + `MediaRecorder`, модуль в `apps/desktop/src/modules/`.
- Распознавание — новая возможность контракта плагинов с проверкой готовности; первым её
  реализует плагин Codex. Кнопка микрофона видна, только когда есть готовый плагин.
- Движок как в bb (Electron, разобраны 0.49.0 и 0.52.0): плагин читает файл авторизации Codex
  и шлёт аудио по HTTP, без `codex app-server`:
  - вход через ChatGPT → `POST https://chatgpt.com/backend-api/transcribe`;
  - вход по API-ключу → `POST https://api.openai.com/v1/audio/transcriptions`.

## Короткий итог

- **Проба 1 — да.** `backend-api/transcribe` с токеном из `~/.codex/auth.json` отвечает 200 за
  ~1–1,6 с на 5-секундную запись; принимает webm/opus, mp4/aac, wav — в том числе файлы,
  которые реально выдал `MediaRecorder` WebKitGTK. Существующих прав хоста (`http`, `files` +
  `home-files`) плагину хватает. Русская фраза от `espeak-ng` распознана плохо; качество на
  живой речи **не проверено**.
- **Проба 2 — да, с двумя условиями.** В окне приложения запись работает, если (а) оболочка
  отвечает `Allow` на запрос разрешения микрофона и (б) WebKitGTK видит плагины GStreamer.
  Сейчас в nix-окружении и пакете проекта плагинов нет, и без них не работает ничего.
  Проверено на mock-устройстве WebKit; **настоящий микрофон не открывался** — нужна ручная
  проверка (команда ниже).

## Проба 1: распознавание через вход Codex

Окружение: codex-cli 0.166.0, `codex login status` → «Logged in using ChatGPT».
Запросы слал скрипт на Python (`urllib`, multipart собран руками), токен читался из файла в
памяти процесса и нигде не печатался. Всего 10 запросов, записи по 4–6 с.

### Файл авторизации

`$CODEX_HOME/auth.json`, по умолчанию `~/.codex/auth.json` (режим `0600`, ~4 КБ, JSON):

```json
{
  "auth_mode": "chatgpt",
  "OPENAI_API_KEY": null,
  "tokens": {
    "id_token": "<JWT>",
    "access_token": "<JWT>",
    "refresh_token": "<строка>",
    "account_id": "<uuid>"
  },
  "last_refresh": "<RFC 3339>"
}
```

- Токен для `Authorization` — `tokens.access_token`; заголовок `chatgpt-account-id` —
  `tokens.account_id` (тот же id лежит в claim `https://api.openai.com/auth.chatgpt_account_id`
  обоих JWT).
- Срок действия отдельным полем не хранится: он в claim `exp` у `access_token`. На этой
  машине `exp − iat` = 10 дней; у `id_token` — 1 час (для запроса он не нужен).
  `last_refresh` — когда Codex последний раз обновлял токены.
- Вход через ChatGPT: `auth_mode = "chatgpt"`, `OPENAI_API_KEY = null`, есть `tokens`.
  Вход по API-ключу, по разбору bb, — непустой `OPENAI_API_KEY`; на этой машине такого входа
  нет, **структура файла для него не проверена**.
- Обновляет токены сам Codex. Плагину обновлять их нельзя: refresh-токен одноразовый, гонка с
  CLI разлогинит пользователя. Истёк `exp` → плагин «не готов», подсказка — запустить `codex`.

### Запрос

```
POST https://chatgpt.com/backend-api/transcribe
Authorization: Bearer <tokens.access_token>
chatgpt-account-id: <tokens.account_id>
originator: codex_cli_rs
User-Agent: codex_cli_rs/0.166.0
Content-Type: multipart/form-data; boundary=…

file   — аудио, с filename и Content-Type части
model  — gpt-transcribe
prompt — необязательная подсказка
```

### Ответы

Тестовые фразы синтезированы `espeak-ng` (русский голос `ru`, английский `en-us`), перекодированы
`ffmpeg`. Фразы: «перебазируй ветку task на main и прогони cargo clippy в crates qcc-daemon» и
«Rebase the task branch onto main and run cargo clippy in the qcc daemon crate».

| Запрос | Файл | Код | Время | `text` |
| --- | --- | --- | --- | --- |
| en, webm/opus 32 кбит/с | 23,7 КБ | 200 | 1,05 с | `Rebase the task branch onto main and run cargo clippy in the QCC daemon crate.` |
| ru, webm/opus | 23,9 КБ | 200 | 1,56 с | `Има ли нетку таск на мои прогонякаго клипы в crate QCCDemon.` |
| ru, webm/opus + `prompt` с терминами | 23,9 КБ | 200 | 1,00 с | `Nie. task. mainy. pradanie. kago klipy w crate QCCD.` |
| ru, wav 22 кГц | 250 КБ | 200 | 1,63 с | `You taskner main. продажи cargo clip. crate QCC demon.` |
| ru, mp4/aac | 59,5 КБ | 200 | 1,14 с | `Иmaviu task на main, не продалекаго клипы в crate QCCD.` |
| en, без `chatgpt-account-id` | 23,7 КБ | 200 | 1,09 с | та же фраза, верно |
| en, `Authorization: Bearer invalid-token` | — | 401 | 0,49 с | — |
| 4 КБ случайных байт как `audio/webm` | 4 КБ | 500 | 0,55 с | — |
| запись WebKitGTK, `audio/mp4; codecs=mp4a` (тон mock-устройства) | 99 КБ | 200 | 1,03 с | пустая строка |
| запись WebKitGTK, `audio/webm; codecs=opus` (тон) | 97,5 КБ | 200 | 1,09 с | пустая строка |

Форма успешного ответа (`Content-Type: application/json`):

```json
{"text": "…", "asset_pointer": "sediment://file_<id>", "asset_ttl": "30d", "asset_format": "webm"}
```

Ошибки — тоже JSON с полем `detail`:
- 401: `{"detail":"Could not parse your authentication token. Please try signing in again."}`
- 500 на нечитаемое аудио: `{"detail":"Error in ASR API"}`

Что из этого следует:
- **Форматы.** Принимаются webm/opus, mp4/aac, wav (`asset_format` в ответе — `webm`, `m4a`,
  `wav`). ogg и mp3 не отправлял — не нужны.
- **`chatgpt-account-id` не обязателен** при личном аккаунте: без него тот же 200. Слать всё
  равно стоит — у аккаунта с несколькими workspace поведение не проверено.
- **Тишина/шум → 200 с пустым `text`**, не ошибка. UI должен это пережить.
- **`asset_pointer` и `asset_ttl: "30d"`** — похоже, запись сохраняется на стороне OpenAI на
  30 дней. Это вывод из имён полей, не подтверждённый факт; пользователю стоит знать.
- **`prompt`**: на этой пробе вывода нет. Английская фраза распознана точно и без подсказки
  (кроме `qcc daemon` → `QCC daemon`); русская от `espeak-ng` неразборчива и с подсказкой, и без
  (подсказка поменяла один мусор на другой).

### Чего проба 1 не показывает

- **Качество на живой речи**, особенно русской со вставками английских терминов. Русская
  фраза распознана плохо во всех четырёх прогонах — скорее всего из-за качества синтеза
  `espeak-ng`, а не модели: та же по смыслу английская фраза тем же синтезатором распознана
  дословно. Своего голоса у агента нет, более внятный синтез для пробы не брали. Качество на
  живой речи пользователь проверит сам на прототипе (команды — в разделе «Ручная проверка»).
- Вход по API-ключу (`api.openai.com/v1/audio/transcriptions`) — нет такого входа.
- Истёкшая сессия ChatGPT: какой код и тело. По аналогии — 401 с `detail`.
- Лимиты: длина записи, размер файла, частота запросов, как это считается в квоте подписки.
- Параметр `language` и другие поля формы.
- Codex с хранением входа в системном keyring (тогда `auth.json` может не быть).

### Права плагина

Нового права хоста для движка не нужно:

- `http = ["https://chatgpt.com", "https://api.openai.com"]`. `http.send` принимает бинарное
  тело и любые заголовки; ограничен только ответ (4 МиБ) и время (до 120 с), размер запроса
  хост не режет (`crates/qcc-plugin-host/src/services.rs`, `run_http`). Multipart плагин
  собирает сам. Ответ приходит событием `http-response`, значит распознавание отвечает
  `deferred` и завершается через `completions.complete`.
- `files = true` + `home-files = [".codex/auth.json"]`. `allows_home_path` сравнивает по
  компонентам пути, так что можно назвать один файл, а не весь `.codex`
  (сейчас у `provider-codex` там `.codex/memories`). `files.read` отдаёт текст до 1 МиБ —
  хватает.

Ограничения и что учесть:
- Корень `home` — это `$HOME` демона. `CODEX_HOME` вне домашней папки плагин прочитать не
  сможет, и самой переменной он не видит. Для первой версии — только `~/.codex`.
- Плагин читает чужой токен. `home-files` задуман для настроек и инструкций; чтение файла с
  учётными данными — новое по смыслу использование. Плагин встроенный, право явное и видно в
  `plugin.toml`, но в описании права это стоит назвать прямо.
- Токен нельзя писать в лог и `kv`; как и `secrets`, значение живёт только в памяти плагина на
  время запроса.

## Проба 2: микрофон в WebKitGTK под Tauri 2

Версии проекта: Tauri 2.12.5, wry 0.57.2, крейт `webkit2gtk` 2.0.2, WebKitGTK 2.54.1,
GStreamer 1.28.7. Окно — из `tauri.conf.json`, origin страницы — `tauri://localhost`.

### Как проверял

Минимальная правка в оболочке (не закоммичена, лежит в worktree
`tasks/20261214-voice-input-spike/qcc`): модуль `src-tauri/src/voice_probe.rs` +
`voice_probe.js`, включается переменной `QCC_VOICE_PROBE`. Скрипт добавляет на страницу
кнопку «voice probe», та зовёт `getUserMedia({audio:true})`, пишет 4 с через `MediaRecorder` и
отдаёт запись команде Tauri, которая кладёт её в файл. Приложение собрано
`cargo tauri build --debug --no-bundle` и запущено на `Xvfb :97` со своими `QCC_DATA_DIR`,
`QCC_SOCKET`, `XDG_DATA_HOME`, `XDG_CACHE_HOME`.

Суть правки:

```rust
// tauri::Builder
.on_permission_request(|_webview, kind| match kind {
    PermissionKind::Microphone => PermissionResponse::Allow,
    _ => PermissionResponse::Default,
})

// setup, только для пробы: mock-устройства WebKit вместо настоящего микрофона
window.with_webview(|webview| {
    use webkit2gtk::{SettingsExt, WebViewExt};
    let settings = webview.inner().settings().unwrap();
    settings.set_enable_media_stream(true);          // уже true, см. ниже
    settings.set_enable_mock_capture_devices(mock);
});
```

```js
const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
const recorder = new MediaRecorder(stream, { mimeType: "audio/webm;codecs=opus" });
recorder.ondataavailable = (e) => chunks.push(e.data);
recorder.start(); /* … */ recorder.stop();
```

### Что получилось

| Прогон | Результат |
| --- | --- |
| Приложение как есть, окружение `nix develop .#desktop` | `mediaDevices`, `getUserMedia`, `MediaRecorder` есть, `isSecureContext = true`. Но: `GStreamer element appsink not found`, `MediaRecorder.isTypeSupported` = false для всех типов, `Audio capture was requested but no device was found amongst 0 devices`, `getUserMedia` → `OverconstrainedError` |
| + плагины GStreamer, без обработчика разрешения | WebKit шлёт `permission-request` (Microphone); его никто не решает → `NotAllowedError`. Запроса пользователю WebKitGTK сам не показывает |
| + плагины + `Allow` + mock-устройство | `getUserMedia` ok за ~60–90 мс, запись 4 с сохранена |

Факты из успешного прогона:
- **Настройки webview менять не нужно**: `enable-media-stream` уже `true` (до правки),
  `enable-mediasource` тоже; `enable-webrtc = false` записи не мешает.
- **Нужен обработчик разрешения.** `tauri::Builder::on_permission_request` есть в 2.12.5
  (wry 0.57 различает `Microphone`). `navigator.permissions.query({name:"microphone"})` при этом
  всегда отвечает `prompt`.
- **Жест пользователя не требуется**: программный вызов без клика тоже прошёл.
- **Mime-тип.** По умолчанию `MediaRecorder` даёт `audio/mp4; codecs=mp4a` (AAC в MP4, файл
  начинается с `ftyp mp42`). `audio/webm;codecs=opus` поддерживается и выдаётся, если попросить
  (`recorder.mimeType` → `audio/webm; codecs=opus`, файл — EBML). `isTypeSupported`: webm, ogg/opus,
  mp4 — true; `audio/wav` — false.
- **Битрейт по умолчанию 192 кбит/с** (`audioBitsPerSecond = 192000`, 4 с ≈ 98 КБ) — для речи
  лишнее. Задавать `audioBitsPerSecond: 32000`: минута ≈ 240 КБ.
- Оба файла WebKitGTK endpoint принял (см. таблицу пробы 1).

### Плагины GStreamer — главное условие на Linux

Захват звука и `MediaRecorder` в WebKitGTK целиком на GStreamer. В `flake.nix` (shell
`desktop`) и `nix/desktop.nix` плагинов нет, поэтому сейчас на NixOS микрофон в приложении не
заработает ни в dev-сборке, ни в пакете. Для пробы хватило переменной:

```sh
GST_PLUGIN_SYSTEM_PATH_1_0=<gstreamer>/lib/gstreamer-1.0:<gst-plugins-base>/…:<gst-plugins-good>/…:<gst-plugins-bad>/…:<pipewire>/…
```

Что понадобится в фиче:
- `nix/desktop.nix`: добавить `gst_all_1.gstreamer`, `gst-plugins-base`, `gst-plugins-good`,
  `gst-plugins-bad` (и, вероятно, `pipewire`) в `buildInputs` — `wrapGAppsHook3` сам пропишет
  `GST_PLUGIN_SYSTEM_PATH_1_0`; dev-shell — то же через переменную.
- deb: зависимости на системные пакеты плагинов; AppImage: `bundleMediaFramework`.
- Минимальный набор плагинов не выяснял — подложил все пять разом.
- На чужой системе плагинов может не быть. Фронтенд должен прятать кнопку, если
  `MediaRecorder.isTypeSupported(...)` ложно для всех нужных типов.

### Чего проба 2 не показывает

- **Настоящий микрофон.** Запись шла с mock-устройства WebKit («Mock audio device 1», тон).
  Косвенно: с плагинами и без mock WebKit дошёл до запроса разрешения, а не упал на «0
  devices», то есть устройства системы (PipeWire) он видит. Сам захват не открывал, чтобы не
  писать комнату пользователя без спроса.
- Окно на Wayland/Hyprland (прогон был на Xvfb/X11) и релизная сборка.
- Выбор устройства, поведение при отключении микрофона посреди записи, длинные записи.

### Ручная проверка

Сборка с пробой уже лежит в worktree. Запуск на своём экране с настоящим микрофоном:

```sh
cd ~/home-repo/tasks/20261214-voice-input-spike/qcc
scripts/voice-probe.sh                    # webm/opus; `scripts/voice-probe.sh ""` — тип по умолчанию
```

Откроется отдельное окно qcc с пустыми данными (в `/tmp/qcc-voice-probe`, рабочее приложение не
трогает) и красной кнопкой «🎤 voice probe» справа внизу. Нажать, 4 секунды говорить. Что должно
быть:
- кнопка меняется на `recording 4s… speak`, потом `done: audio/webm; codecs=opus, N B`;
- в терминале строки `[voice-probe] permission request: Microphone`, `getUserMedia ok`,
  `track label="<имя настоящего микрофона>"`, `saved N bytes … to /tmp/qcc-voice-probe/out/recording.webm`;
- при неудаче — строка `[voice-probe] FAILED: <ошибка>`.

Заодно закрывается пробел пробы 1 — качество на живой речи:

```sh
python3 scripts/voice-probe-transcribe.py /tmp/qcc-voice-probe/out/recording.webm
python3 scripts/voice-probe-transcribe.py /tmp/qcc-voice-probe/out/recording.webm "audio/webm;codecs=opus" "Термины: task, main, cargo clippy, crates, qcc-daemon"
```

Скрипт печатает код, время и `text`. Оба скрипта и модуль пробы не закоммичены.

### macOS (не проверялось, Mac нет)

По исходникам wry 0.57.2 и документации:
- WKWebView спрашивает через `requestMediaCapturePermissionForOrigin` (macOS 12+); wry это
  реализует: без обработчика отвечает `Grant`, с нашим — `Allow` → `Grant`. В
  `tauri.conf.json` `minimumSystemVersion` сейчас `11.0`.
- Системный запрос TCC остаётся, и ему нужен `NSMicrophoneUsageDescription` в `Info.plist`
  (Tauri подмешивает `src-tauri/Info.plist`; сейчас файла нет). Без строки обращение к
  микрофону завершит процесс.
- Entitlement `com.apple.security.device.audio-input` нужен при hardened runtime (подпись и
  нотаризация). Сборки qcc не подписываются (`.github/workflows/desktop.yml`), так что сейчас не
  нужен; у неподписанного приложения TCC может спрашивать заново после каждого обновления.
- `MediaRecorder` в WKWebView даёт `audio/mp4` (AAC); webm/opus — только в новых WebKit.
  Поэтому тип выбирать перебором `isTypeSupported`, а не задавать жёстко.

### Браузерное приложение удалённого доступа

Тот же фронтенд, значит тот же модуль записи, но:
- `getUserMedia` есть только в secure context. Шлюз (`crates/qcc-daemon/src/remote/`) говорит
  по plain HTTP: на `http://192.168.x.x:7470` `navigator.mediaDevices` не определён, голосового
  ввода не будет. Работает за HTTPS-прокси (`docs/remote-access.md`, «Behind a reverse proxy
  with HTTPS») и на `localhost`.
- Chrome даёт `audio/webm;codecs=opus`, Safari на iOS — `audio/mp4`; оба формата endpoint
  принимает.
- Запись едет в демон по тому же RPC (base64 в JSON, как вложения: `NewAttachment.data`), так
  что распознавание на стороне демона работает и для телефона.
- В браузере не проверял.

### Запасной вариант: запись в Rust (`cpal`)

Оболочка пишет звук сама (ALSA/PipeWire, CoreAudio), фронтенд только командует «старт/стоп».
- Плюсы: не зависит от GStreamer и разрешений webview.
- Минусы: нужен кодек (проще всего wav 16 кГц моно ≈ 1,9 МБ/мин — endpoint wav принимает;
  opus — сишная зависимость), новые зависимости сборки (`alsa-lib`), индикатор уровня —
  событиями; не работает в браузерном приложении, то есть там всё равно нужен `MediaRecorder` и
  получится две реализации; `NSMicrophoneUsageDescription` на macOS нужен так же.
- Оценка: только если настоящий микрофон в WebKitGTK не заработает на ручной проверке.

## Вывод

**Движок на Codex — делать.** Endpoint отвечает быстро, форматы webview принимает, прав хоста
хватает, логика готовности простая (файл есть, `tokens.access_token` не истёк, либо есть
`OPENAI_API_KEY`).

**Контракт (API плагинов 0.15 → 0.16):**
- Новое право, например `transcription = true`: плагин объявляет себя распознавателем. Ядро не
  знает, что это Codex.
- Событие «состояние»: плагин отвечает `ready` или причиной («Codex не залогинен», «сессия
  истекла»). Ядро спрашивает его, когда приложение открывает composer, и не кэширует надолго:
  файл авторизации меняется без ведома qcc.
- Событие «распознай»: `audio: list<u8>`, `mime`, необязательный `hint`; ответ — текст или
  ошибка, через `deferred`.
- Протокол (поднять `PROTOCOL_VERSION`): метод состояния для проекции (есть ли готовый
  распознаватель) и метод распознавания с base64-аудио. Сырой ответ сервиса наружу не отдавать.
- Права плагина Codex: `http` на два origin, `home-files = [".codex/auth.json"]`.

**Запись звука:** `MediaRecorder` в webview, модуль `modules/voice-input`. Тип — первый
поддерживаемый из `audio/webm;codecs=opus`, `audio/mp4`; `audioBitsPerSecond: 32000`; предел
длины записи. В оболочке — `on_permission_request` с `Allow` для `Microphone`. Кнопку показывать
при трёх условиях: есть готовый плагин, есть `navigator.mediaDevices`, есть поддерживаемый тип.
Отдельной работой — плагины GStreamer в `flake.nix`, `nix/desktop.nix` и в бандлах, `Info.plist`
для macOS.

## Открытые вопросы и риски

- **`backend-api/transcribe` недокументирован.** Адрес, поля и ответ могут смениться без
  предупреждения, а запросы от стороннего клиента с токеном Codex — быть запрещены или
  ограничены. Сломается — голосовой ввод тихо пропадёт; поэтому движок за контрактом, чтобы
  второй плагин (локальный whisper, ключ OpenAI из `secrets`) подключался без правок ядра.
- Запись, похоже, хранится у OpenAI 30 дней (`asset_ttl`). Нужна ли пометка в UI?
- Качество на живой русской речи с терминами и польза `prompt` — после ручной проверки.
  Что класть в `prompt`: имена веток и файлов треда?
- Что считать «сессия истекла»: только `exp` токена или ещё и ответ 401 — и нужно ли тогда
  переспрашивать состояние.
- `CODEX_HOME` вне `~` и хранение входа в keyring: плагин будет «не готов» без объяснимой
  причины.
- Настоящий микрофон на Wayland и минимальный набор плагинов GStreamer.
- Куда в composer встаёт кнопка: есть ли в `ui/registry.ts` точка для вклада другого модуля в
  поле сообщения — не смотрел.

## Реализация (2026-12-14)

Сделано по выводу выше; отличия и то, что выяснилось по ходу:

- **Распознаватель — отдельный плагин `codex-transcribe`**, а не часть `provider-codex`. Так права
  на файл входа и сеть не попадают в мост агента, а голосовой ввод можно выключить, не теряя агента.
  Права: `transcription`, `files` + `home-files = [".codex/auth.json"]`,
  `http = ["https://chatgpt.com", "https://api.openai.com"]`.
- **Контракт (API 0.16):** право `transcription`, событие `transcription` с вариантами `status` и
  `transcribe(audio, mime, hint)`, ответы `transcriber-status` (`ready` | `unavailable(причина)`) и
  `transcript`. В SDK — трейт `Transcriber` и `Plugin::transcriber`. Хост отказывает плагину без права.
- **Протокол (32):** `voice.status` и `voice.transcribe` (base64, до 8 МиБ), в `PluginPermissions` —
  поле `transcription`. Демон опрашивает распознавателей каждый раз, без кэша, параллельно, с
  таймаутом 3 с; первый готовый — **по id плагина**, а не по порядку загрузки (иначе включённый позже
  плагин уходил в конец списка). Приложение спрашивает `voice.status`, только если в `plugin.list`
  есть включённый плагин с правом, — при показе composer, смене плагинов и фокусе окна, не чаще раза
  в 10 с.
- **Запрос — от своего имени:** `originator: qcc` и `User-Agent: qcc/<версия>` вместо
  `codex_cli_rs` (bb так же шлёт `originator: bb`); endpoint принял — 200 за 1,1 с, живой запрос
  2026-12-14. Сырой ответ наружу не идёт: пользователь видит фразу по коду
  (401/403 — «перелогиньтесь в Codex», 429, 5xx), `detail` — только в лог плагина.
  Истёкший `exp` (с запасом 60 с) — «не готов» с подсказкой; 401 на запросе — ошибка, состояние
  при следующем опросе пересчитается. Вход по API-ключу: модель тоже `gpt-transcribe` — **не
  проверено**, такого входа на машине нет.
- **GStreamer:** минимального набора base + good **мало** — `MediaRecorder` WebKitGTK запускает
  `uritranscodebin` из **bad**, без него запись не завершается. В dev shell и пакете — base, good,
  bad; `pipewire` не нужен: `pulsesrc` из good видит микрофоны через PipeWire (проверено
  `gst-device-monitor-1.0`, устройства не открывались). В `.deb` — `recommends` на пакеты плагинов;
  AppImage не трогал (`bundleMediaFramework` выключен), там голосовой ввод зависит от системы.
  На случай неполного набора рекордер через 5 с после «стоп» сообщает, что запись не завершилась.
- **Тестовый распознаватель:** `provider-echo` с настройкой `transcribe` отвечает `heard N bytes of
  <mime>` — для e2e и GUI без сети. Оболочка в debug-сборке с `QCC_MOCK_MICROPHONE=1` включает
  mock-устройства WebKit.
- **GUI на Xvfb** теперь требует `WEBKIT_DISABLE_DMABUF_RENDERER=1`, иначе окно пустое (так и с
  кодом пробы; внесено в `AGENTS.md`). И важное: без mock-устройства и с недоступным
  `PULSE_SERVER` WebKit всё равно открыл какое-то устройство (видимо, через ALSA) — один такой
  прогон на 3 с был отменён Esc, ничего не отправлено и не сохранено.
- **Интерфейс:** чип `voice-input` в слоте `thread.composer` первым, перед агентом. Хоткей
  Ctrl+Shift+Space: удержание — запись до отпускания, короткое нажатие — переключатель; Esc —
  отмена; предел записи 3 минуты; 32 кбит/с. Текст вставляется в позицию курсора через общий канал
  `state/composerInput.ts` (раньше он жил в модуле ленты). Подсказка `hint` в протоколе и контракте
  есть, приложение её пока не шлёт: польза не проверена.
- **macOS:** `src-tauri/Info.plist` с `NSMicrophoneUsageDescription` и `Entitlements.plist` с
  `com.apple.security.device.audio-input` — по документации, **не проверено**.
- **Не проверено:** настоящий микрофон и качество живой речи (особенно русской) — ручная проверка
  пользователем; Wayland; браузерное приложение за HTTPS.

## Локальные модели и живой текст (2026-12-28)

### Что сделано

- **Движок** — `crates/qcc-speech` на transcribe.cpp (`transcribe-cpp` 0.6.0, ggml собран статически),
  отдельный процесс: его падение и память не задевают демон. Модель грузится с первой записью, процесс
  сам завершается через 300 с простоя. Core dump выключен: в нём осталась бы речь.
- **Живой текст** без потокового режима модели: Silero VAD делит речь на фразы, открытая фраза
  распознаётся заново с начала по мере роста (серый черновик), после паузы 0,7 с застывает. Фраза
  длиннее 18 с режется в самом тихом месте. Черновики занимают не больше половины времени, а если один
  дольше 1,5 с — текст идёт только на паузах. В конце вся запись распознаётся ещё раз целиком.
- **Плагин `local-voice`** запускает движок, качает и удаляет модели (докачка, SHA-256, версии файлов
  закреплены). Упавший движок запускается заново один раз со всем звуком записи; второй раз —
  причина сразу, запись остаётся в окне и её можно повторить.
- **Контракт (API 0.25):** плагин отдаёт список распознавателей с состоянием вместо одного «готов»;
  для `live` — `open`/`audio`/`finish`/`cancel` и импорт `transcription`; `install`/`stop-install`/
  `uninstall`. **Протокол (48):** `voice.*`, уведомления `voice.live` и `voice.updated`, выбор — в
  настройке `voice`. **Выбор никогда не подменяется:** не сработала локальная модель — ошибка, в облако
  запись не уходит.
- **Приложение:** полоса записи вместо нижней строки composer, живой текст у курсора, вкладка Voice.
  Живой и итоговый текст вписывает в предложение одна функция (`state/spokenText.ts`).

### Модели

| Модель | Файл | Лицензия | WER, FLEURS ru |
| --- | --- | --- | --- |
| GigaAM v4 e2e RNN-T, Q8_0 (Сбер) | 255 МБ | MIT | 5,08 % |
| Parakeet TDT 0.6B v3, Q8_0 (NVIDIA) | 740 МБ | CC BY 4.0 | 7,01 % |
| Silero VAD v6.2, F32 (Silero Team) | 1,2 МБ | MIT | — |

GGUF — с `huggingface.co/handy-computer` (авторы transcribe.cpp). Parakeet оставлен ради остальных
европейских языков.

### Замеры

GigaAM v4, 6 потоков, 43,7 с речи:

| Сборка ggml | Время |
| --- | --- |
| под процессор этой машины | ~1,0 с |
| AVX2 + FMA + F16C + BMI2 (в релизе) | ~1,17 с |
| SSE4.2 | ~3,0 с |

Поэтому на x86-64 нужен AVX2: без него программа выходит с кодом 3, и настройки показывают модели
недоступными. Проверено в qemu: Nehalem и Ivy Bridge — отказ, Haswell и EPYC — работает.

- Загрузка модели из дискового кэша — 6–27 мс.
- Новый движок догоняет 3 с записи за ~22 мс: перезапуск незаметен.
- Codex на настоящем сервисе отвечает за ~1,4 с. Из двух русских записей FLEURS вторая вернулась
  по-белорусски: подсказку о языке мы не шлём, принимает ли её сервис — неизвестно.

### Не проверено

- Сборки macOS и Linux ARM и сами рабочие процессы GitHub Actions. На ARM Linux ggml получает базовый
  набор инструкций и может быть медленным.
- Запуск из `.deb` и AppImage (что движок в них лежит — проверено) и `install.sh` с настоящим релизом.
- Телефон через удалённый доступ по HTTPS.

### Дальше

GigaAM v4 умеет и потоковый режим (160–640 мс), но transcribe.cpp его для этой модели пока не
поддерживает. Появится — черновики можно не распознавать заново.
