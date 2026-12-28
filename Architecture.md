# Orpheus — Архитектура, сущности, состояния и события

Документ описывает доменную модель, машину состояний и событийный контракт `Ядро ↔ UI` для `orpheus-core` в соответствии с [SPEC.md](SPEC.md) и [AGENTS.md](AGENTS.md).

Вся бизнес-логика, аудио-пайплайн, политика безопасности, управление командами и настройками сосредоточены исключительно в `orpheus-core` (Rust). UI-слои (Slint на десктопе, Flutter на Android) отправляют в ядро входные действия (`CoreInput`) и подписываются на поток состояний и событий (`CoreEvent`).

---

## 1. Сущности (Доменные модели)

### 1.1. Голосовые команды и действия

- **`VoiceCommand`** — пользовательская голосовая команда:
  - `id: CommandId` — уникальный идентификатор;
  - `name: String` — отображаемое название;
  - `enabled: bool` — флаг активности (включение/выключение команды без удаления из списка; отключённые команды сохраняются в хранилище и при экспорте, но исключаются из сопоставления и грамматики STT);
  - `triggers: Vec<TriggerPhrase>` — список фраз-триггеров;
  - `action: CommandAction` — привязанное действие;
  - `response_text: Option<String>` — опциональный текст голосового ответа (TTS);
  - `created_at` / `updated_at` — метаданные.
- **`TriggerPhrase`** — фраза активации команды:
  - `text: String` — нормализованный текст фразы;
  - `language: Option<Locale>` — опциональная привязка к конкретному языку.
- **`CommandAction`** — расширяемое перечисление действий:
  - *Этап 1 (MVP):*
    - `LaunchApp(AppTarget)` — запуск приложения;
    - `CloseApp(AppTarget)` — закрытие приложения;
    - `SystemAction(SystemActionKind)` — системное действие (управление громкостью, медиа, блокировка экрана, беспроводные модули и т.п.).
  - *Архитектурный задел (последующие этапы):*
    - `RunShellScript { script, args, working_dir }` — выполнение shell-скрипта;
    - `SendHotkey { modifiers, key }` — эмуляция горячих клавиш.
- **`AppTarget`** — описание целевого приложения:
  - `identifier: String` — платформенный идентификатор (имя процесса / `.desktop` ID на Linux / package name на Android);
  - `display_name: String` — человекочитаемое имя.
- **`CommandBundle`** — контейнер для импорта и экспорта команд:
  - `schema_version: u32` — версия формата;
  - `exported_at` — время экспорта;
  - `commands: Vec<VoiceCommand>` — список команд (включая их состояние `enabled`).
- **`ImportReport`** — результат валидации импорта:
  - `imported: Vec<CommandId>` — успешно добавленные/обновлённые команды;
  - `rejected_invalid: Vec<ImportValidationError>` — отклонённые из-за ошибок схемы/формата;
  - `blocked_security: Vec<SecurityViolation>` — заблокированные политикой защищённых приложений.

### 1.2. Безопасность

- **`ProtectedAppRegistry`** — реестр защищённых приложений (встроенный системный список + пользовательские дополнения). Проверяется на всех путях: при создании, редактировании, импорте и непосредственно перед выполнением команды.
- **`ProtectedAppRule`** — правило защиты:
  - `category: ProtectedCategory` (`Antivirus`, `Banking`, `PasswordManager`, `SensitiveData`);
  - `matchers: Vec<AppMatcher>` — шаблоны сопоставления по идентификатору пакета, имени процесса, `.desktop` ID и алиасам.
- **`SecurityViolation`** — запись о блокировке действия:
  - `target: AppTarget` — затронутое приложение;
  - `category: ProtectedCategory` — категория защиты;
  - `stage: SecurityCheckStage` (`Create`, `Edit`, `Import`, `Execute`);
  - `message: String` — понятное уведомление для пользователя.

### 1.3. Аудио, языки и модели

- **`AudioDevice`** — аудиоустройство:
  - `id: AudioDeviceId`;
  - `name: String`;
  - `direction: AudioDirection` (`Input` | `Output`);
  - `kind: AudioDeviceKind` (`BuiltIn`, `Headset`, `Headphones`, `Bluetooth`, `External`) — используется для автопереключения на наушники/гарнитуру и возврата на встроенные микрофон/динамики;
  - `is_system_default: bool`.
- **`VoiceModel`** — локальная языковая или голосовая модель:
  - `id: ModelId`;
  - `kind: ModelKind` (`WakeWord` | `Stt` | `Tts`);
  - `languages: Vec<Locale>`;
  - `path: PathBuf`;
  - `size_bytes: u64`;
  - `status: ModelStatus` (`Ready` | `Loading` | `Missing` | `Error(String)`).
- **`VoiceProfile`** — голос синтеза речи (TTS):
  - `id: VoiceId`;
  - `name: String`;
  - `language: Locale`;
  - `model_id: ModelId`.

### 1.4. Настройки и состояние среды

- **`AppSettings`** — корневая структура пользовательских настроек (реализует `Default` — неудаляемый базовый набор параметров в коде ядра для отката к настройкам по умолчанию):
  - **`ActivationSettings`**:
    - `wake_word_enabled: bool`;
    - `wake_word_phrase: String`;
    - `sensitivity: f32`.
  - **`AudioSettings`**:
    - `input_device_id: Option<AudioDeviceId>` — выбранный микрофон (`None` = системный по умолчанию);
    - `output_device_id: Option<AudioDeviceId>` — выбранное устройство вывода (`None` = системное по умолчанию);
    - `auto_switch_input_on_headset: bool` — отдельный переключатель: автоматически переключать ввод на микрофон гарнитуры при подключении и возвращать на встроенный микрофон устройства при отключении;
    - `auto_switch_output_on_headset: bool` — отдельный переключатель: автоматически переключать вывод на наушники при подключении и возвращать на встроенные динамики при отключении;
    - `voice_profile_id: Option<VoiceId>` — выбранный голос помощника.
  - **`LanguageSettings`**:
    - `mode: LanguageMode` (`SystemDefault` | `Manual(Locale)`);
    - `active_models: Vec<ModelId>` — поддержка нескольких выбранных языковых/голосовых моделей.
  - **`AppearanceSettings`**:
    - `theme: ThemeMode` (`System` | `Light` | `Dark`), **по умолчанию — `ThemeMode::System`** (следование системной теме).
  - **`BackgroundSettings`**:
    - `autostart: bool`;
    - `minimize_to_tray_or_background: bool`;
    - `listening_paused: bool`.
  - **`PowerSettings`**:
    - `disable_power_optimization: bool` — отдельный переключатель (галочка) для полного отключения автоматической адаптации под режим энергопотребления;
    - `battery_policy: PowerAdaptationPolicy` — поведение при работе от батареи;
    - `power_saver_policy: PowerAdaptationPolicy` — поведение в режиме энергосбережения.
- **`PowerState`** — текущий режим питания устройства (`AcPower`, `Battery`, `PowerSaver`).
- **`SettingsBundle`** — контейнер для импорта и экспорта настроек приложения:
  - `schema_version: u32` — версия формата;
  - `exported_at` — время экспорта;
  - `settings: AppSettings` — сохраняемый набор настроек.
- **`SettingsImportReport`** — результат валидации и применения импортируемых настроек:
  - `applied: bool` — были ли настройки применены;
  - `warnings: Vec<SettingsImportWarning>` — предупреждения при мягкой адаптации к текущему устройству (например, откат отсутствующих `AudioDeviceId` в `None` или пропуск отсутствующих `ModelId` / `VoiceId`).
- **`CoreSnapshot`** — актуальный снимок состояния ядра для тонкого UI:
  - `state: AssistantState`;
  - `is_activation_locked: bool`;
  - `active_input_device: Option<AudioDeviceId>`;
  - `active_output_device: Option<AudioDeviceId>`;
  - `power_state: PowerState`;
  - `power_optimization_active: bool`;
  - `settings: AppSettings`.

---

## 2. Состояния (Машина состояний `AssistantState`)

Жизненный цикл обработки голосовой команды управляется детерминированной машиной состояний в `orpheus-core`:

1. **`Idle`** — ожидание активации. Кнопка активации **разблокирована**. Если включён Wake Word, фоново анализируется поток с активного устройства ввода.
2. **`Paused`** — фоновое прослушивание приостановлено пользователем или активной политикой энергосбережения (Wake Word выключен).
3. **`Listening`** — активный захват речи с микрофона после ручного нажатия кнопки или срабатывания Wake Word. Кнопка активации **заблокирована**.
4. **`Recognizing`** — потоковое распознавание речи (STT) по словарю/грамматике активных (`enabled == true`) команд и поиск совпадения. Кнопка активации **заблокирована**.
5. **`Executing`** — обязательная проверка действия через `ProtectedAppRegistry` и его выполнение через платформенный адаптер. Кнопка активации **заблокирована**.
6. **`Speaking`** — синтез и воспроизведение голосового ответа пользователю (TTS) через активное устройство вывода. Кнопка активации **заблокирована**.

### Переходы и инварианты

- **Основной цикл:** `Idle → Listening → Recognizing → Executing → Speaking → Idle`.
- **Обработка паузы:** `Idle ↔ Paused`.
- **Гарантия разблокировки кнопки:**
  - `is_activation_locked` является строгой функцией состояния: кнопка заблокирована в `Listening`, `Recognizing`, `Executing`, `Speaking` и разблокируется только после полного завершения цикла (возврата в `Idle` или `Paused`).
  - При любом сбое (ошибка аудио, команда не распознана, команда отключена, блокировка защищённого приложения, ошибка выполнения) ядро публикует соответствующее событие, при необходимости озвучивает короткий ответ в `Speaking` и гарантированно возвращается в `Idle`.

---

## 3. События (Контракт `Ядро ↔ UI` и платформенные сигналы)

### 3.1. Входящие действия в ядро (`CoreInput`)

#### Жизненный цикл и прослушивание
- `ActivateManually` — запрос ручной активации (игнорируется, если `is_activation_locked == true`).
- `PauseListening` / `ResumeListening` — приостановка и возобновление фонового прослушивания.

#### Управление командами
- `CreateCommand(VoiceCommand)`
- `UpdateCommand(VoiceCommand)`
- `DeleteCommand(CommandId)`
- `SetCommandEnabled { id: CommandId, enabled: bool }` — включение/выключение команды без удаления из списка (пересобирает активную грамматику STT).
- `ImportCommands(PathBuf)`
- `ExportCommands(PathBuf)`

#### Настройки
- `UpdateSettings(AppSettings)` — массовое обновление настроек.
- `ResetSettingsToDefaults` — откат к неудаляемому базовому набору `AppSettings::default()`.
- `ImportSettings(PathBuf)` — импорт настроек из файла (`SettingsBundle`) с валидацией и мягкой адаптацией к текущему устройству.
- `ExportSettings(PathBuf)` — экспорт текущих настроек в файл (`SettingsBundle`).
- Гранулярные действия (для удобной привязки к элементам UI):
  - `SelectInputDevice(Option<AudioDeviceId>)`
  - `SelectOutputDevice(Option<AudioDeviceId>)`
  - `SetAutoSwitchInputOnHeadset(bool)`
  - `SetAutoSwitchOutputOnHeadset(bool)`
  - `SelectVoiceProfile(VoiceId)`
  - `SetLanguageMode(LanguageMode)`
  - `SetActiveModels(Vec<ModelId>)`
  - `SetTheme(ThemeMode)`
  - `UpdateBackgroundSettings(BackgroundSettings)`
  - `SetDisablePowerOptimization(bool)`
  - `UpdatePowerSettings(PowerSettings)`

#### Системные сигналы ОС (от платформенных адаптеров)
- `AudioDeviceConnected(AudioDevice)` — подключение нового устройства (триггер автопереключения ввода/вывода при подключении наушников/гарнитуры).
- `AudioDeviceDisconnected(AudioDeviceId)` — отключение устройства (триггер возврата на встроенные микрофон/динамики).
- `AudioDevicesRefreshed(Vec<AudioDevice>)` — обновление полного списка доступных аудиоустройств.
- `PowerStateChanged(PowerState)` — смена режима питания ОС (`AcPower` / `Battery` / `PowerSaver`).
- `SystemLocaleChanged(Locale)` — смена системного языка/региона.
- `SystemThemeChanged(ResolvedTheme)` — смена системной темы (актуально при `ThemeMode::System`).
- `AppVisibilityChanged(VisibilityState)` — сворачивание в трей / переход в фоновый режим.

---

### 3.2. Исходящие события ядра (`CoreEvent`)

#### Жизненный цикл и распознавание
- `StateChanged { from: AssistantState, to: AssistantState, is_activation_locked: bool }`
- `WakeWordDetected`
- `PartialSpeechRecognized(String)` — промежуточный текст потокового распознавания.
- `FinalSpeechRecognized(String)` — итоговая распознанная фраза.

#### Команды и выполнение
- `CommandMatched(CommandId)`
- `CommandNotRecognized(String)`
- `CommandExecuted(CommandId)`
- `CommandExecutionFailed { command_id: CommandId, reason: String }`
- `CommandsUpdated` — список команд или состояние `enabled` какой-либо команды изменено.
- `ImportCompleted(ImportReport)` / `ImportFailed(String)`
- `ExportCompleted(PathBuf)` / `ExportFailed(String)`

#### Безопасность
- `ProtectedAppBlocked(SecurityViolation)` — оповещение UI и пользователя о блокировке защищённого приложения при создании, редактировании, импорте или попытке выполнения команды.

#### Аудио, модели и настройки
- `SettingsUpdated(AppSettings)`
- `SettingsImportCompleted(SettingsImportReport)` / `SettingsImportFailed(String)`
- `SettingsExportCompleted(PathBuf)` / `SettingsExportFailed(String)`
- `AudioDevicesUpdated { inputs: Vec<AudioDevice>, outputs: Vec<AudioDevice> }`
- `AudioRouteChanged { direction: AudioDirection, device_id: Option<AudioDeviceId>, reason: AudioRouteChangeReason }` — где `reason` может быть `ManualSelection`, `HeadsetConnectedAutoSwitch`, `HeadsetDisconnectedFallbackToBuiltIn`, `DeviceUnavailableFallback`.
- `AudioError(String)` — ошибка доступа к микрофону, вывода звука или потери устройства.
- `ModelStatusChanged { model_id: ModelId, status: ModelStatus }`
- `PowerProfileApplied { power_state: PowerState, optimization_active: bool }` — уведомление о применении (или пропуске при `disable_power_optimization == true`) оптимизации энергопотребления.

---

## 4. Абстракции подсистем (Трейты в `orpheus-core`)

Чтобы движки и платформенные адаптеры (Linux, Android и будущие ОС) можно было заменять независимо от ядра и UI, внешние взаимодействия выносятся за трейты:

- **`WakeWordEngine`** — локальное обнаружение ключевого слова в аудиопотоке.
- **`SttEngine`** — локальное потоковое распознавание речи с поддержкой ограничения грамматики/словаря по активным командам (MVP: `vosk-api`).
- **`TtsEngine`** — локальный синтез речи с поддержкой выбора `VoiceProfile`.
- **`AudioBackend`** — захват и воспроизведение звука, перечисление устройств и отслеживание подключения/отключения наушников/гарнитур.
- **`SystemActionExecutor`** — платформенное выполнение разрешённых действий (запуск/закрытие приложений, системные действия).
