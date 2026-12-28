# Orpheus — UML-диаграммы классов и последовательности

Документ содержит UML-диаграмму классов, UML-диаграммы последовательности и отчёт о проверке соответствия требованиям [Architecture.md](Architecture.md) и [SPEC.md](SPEC.md).

---

## 1. UML-диаграмма классов

Диаграмма отражает доменную модель `orpheus-core`, машину состояний, настройки, контракт `Ядро ↔ UI`, абстракции (трейты) подключаемых подсистем и тонкие нативные UI-слои (без WebView).

> Примечание: класс `OrpheusCore` добавлен как фасадный контейнер ядра для связности диаграммы — в коде `orpheus-core` он объединяет состояние, реестр безопасности, команды, настройки и ссылки на реализации трейтов.

```mermaid
classDiagram
    direction TB

    %% ══════════════════════════════════════════
    %% Тонкие UI-слои и фасад ядра
    %% ══════════════════════════════════════════
    class DesktopUISlint {
        <<UI: Linux>>
        +tray: ksni/zbus
        +send_input(input: CoreInput)
        +on_event(event: CoreEvent)
        +render(snapshot: CoreSnapshot)
    }

    class MobileUIFlutter {
        <<UI: Android>>
        +bridge: flutter_rust_bridge
        +send_input(input: CoreInput)
        +on_event(event: CoreEvent)
        +render(snapshot: CoreSnapshot)
    }

    class OrpheusCore {
        <<facade: orpheus-core>>
        -state: AssistantState
        -commands: Vec~VoiceCommand~
        -settings: AppSettings
        -protected_apps: ProtectedAppRegistry
        -power_state: PowerState
        -active_input_device: Option~AudioDeviceId~
        -active_output_device: Option~AudioDeviceId~
        -models: Vec~VoiceModel~
        -voice_profiles: Vec~VoiceProfile~
        +handle_input(input: CoreInput)
        +snapshot() CoreSnapshot
        +is_activation_locked() bool
        +emit(event: CoreEvent)
    }

    %% ══════════════════════════════════════════
    %% Машина состояний и контракт Ядро ↔ UI
    %% ══════════════════════════════════════════
    class AssistantState {
        <<enumeration>>
        Idle
        Paused
        Listening
        Recognizing
        Executing
        Speaking
    }

    class CoreSnapshot {
        +state: AssistantState
        +is_activation_locked: bool
        +active_input_device: Option~AudioDeviceId~
        +active_output_device: Option~AudioDeviceId~
        +power_state: PowerState
        +power_optimization_active: bool
        +settings: AppSettings
    }

    class CoreInput {
        <<enumeration>>
        ActivateManually
        PauseListening
        ResumeListening
        CreateCommand(VoiceCommand)
        UpdateCommand(VoiceCommand)
        DeleteCommand(CommandId)
        SetCommandEnabled(id, enabled)
        ImportCommands(PathBuf)
        ExportCommands(PathBuf)
        UpdateSettings(AppSettings)
        ResetSettingsToDefaults
        ImportSettings(PathBuf)
        ExportSettings(PathBuf)
        SelectInputDevice(Option~AudioDeviceId~)
        SelectOutputDevice(Option~AudioDeviceId~)
        SetAutoSwitchInputOnHeadset(bool)
        SetAutoSwitchOutputOnHeadset(bool)
        SelectVoiceProfile(VoiceId)
        SetLanguageMode(LanguageMode)
        SetActiveModels(Vec~ModelId~)
        SetTheme(ThemeMode)
        UpdateBackgroundSettings(BackgroundSettings)
        SetDisablePowerOptimization(bool)
        UpdatePowerSettings(PowerSettings)
        AudioDeviceConnected(AudioDevice)
        AudioDeviceDisconnected(AudioDeviceId)
        AudioDevicesRefreshed(Vec~AudioDevice~)
        PowerStateChanged(PowerState)
        SystemLocaleChanged(Locale)
        SystemThemeChanged(ResolvedTheme)
        AppVisibilityChanged(VisibilityState)
    }

    class CoreEvent {
        <<enumeration>>
        StateChanged(from, to, is_activation_locked)
        WakeWordDetected
        PartialSpeechRecognized(String)
        FinalSpeechRecognized(String)
        CommandMatched(CommandId)
        CommandNotRecognized(String)
        CommandExecuted(CommandId)
        CommandExecutionFailed(command_id, reason)
        CommandsUpdated
        ImportCompleted(ImportReport)
        ImportFailed(String)
        ExportCompleted(PathBuf)
        ExportFailed(String)
        ProtectedAppBlocked(SecurityViolation)
        SettingsUpdated(AppSettings)
        SettingsImportCompleted(SettingsImportReport)
        SettingsImportFailed(String)
        SettingsExportCompleted(PathBuf)
        SettingsExportFailed(String)
        AudioDevicesUpdated(inputs, outputs)
        AudioRouteChanged(direction, device_id, reason)
        AudioError(String)
        ModelStatusChanged(model_id, status)
        PowerProfileApplied(power_state, optimization_active)
    }

    class AudioRouteChangeReason {
        <<enumeration>>
        ManualSelection
        HeadsetConnectedAutoSwitch
        HeadsetDisconnectedFallbackToBuiltIn
        DeviceUnavailableFallback
    }

    %% ══════════════════════════════════════════
    %% 1.1. Голосовые команды и действия
    %% ══════════════════════════════════════════
    class VoiceCommand {
        +id: CommandId
        +name: String
        +enabled: bool
        +triggers: Vec~TriggerPhrase~
        +action: CommandAction
        +response_text: Option~String~
        +created_at: Timestamp
        +updated_at: Timestamp
    }

    class TriggerPhrase {
        +text: String
        +language: Option~Locale~
    }

    class CommandAction {
        <<enumeration>>
        LaunchApp(AppTarget)
        CloseApp(AppTarget)
        SystemAction(SystemActionKind)
        RunShellScript(script, args, working_dir)
        SendHotkey(modifiers, key)
    }

    class AppTarget {
        +identifier: String
        +display_name: String
    }

    class CommandBundle {
        +schema_version: u32
        +exported_at: Timestamp
        +commands: Vec~VoiceCommand~
    }

    class ImportReport {
        +imported: Vec~CommandId~
        +rejected_invalid: Vec~ImportValidationError~
        +blocked_security: Vec~SecurityViolation~
    }

    %% ══════════════════════════════════════════
    %% 1.2. Безопасность
    %% ══════════════════════════════════════════
    class ProtectedAppRegistry {
        -builtin_rules: Vec~ProtectedAppRule~
        -user_rules: Vec~ProtectedAppRule~
        +check_target(target: AppTarget, stage: SecurityCheckStage) Option~SecurityViolation~
        +check_command(cmd: VoiceCommand, stage: SecurityCheckStage) Option~SecurityViolation~
    }

    class ProtectedAppRule {
        +category: ProtectedCategory
        +matchers: Vec~AppMatcher~
    }

    class ProtectedCategory {
        <<enumeration>>
        Antivirus
        Banking
        PasswordManager
        SensitiveData
    }

    class SecurityViolation {
        +target: AppTarget
        +category: ProtectedCategory
        +stage: SecurityCheckStage
        +message: String
    }

    class SecurityCheckStage {
        <<enumeration>>
        Create
        Edit
        Import
        Execute
    }

    %% ══════════════════════════════════════════
    %% 1.3. Аудио, языки и модели
    %% ══════════════════════════════════════════
    class AudioDevice {
        +id: AudioDeviceId
        +name: String
        +direction: AudioDirection
        +kind: AudioDeviceKind
        +is_system_default: bool
    }

    class AudioDirection {
        <<enumeration>>
        Input
        Output
    }

    class AudioDeviceKind {
        <<enumeration>>
        BuiltIn
        Headset
        Headphones
        Bluetooth
        External
    }

    class VoiceModel {
        +id: ModelId
        +kind: ModelKind
        +languages: Vec~Locale~
        +path: PathBuf
        +size_bytes: u64
        +status: ModelStatus
    }

    class ModelKind {
        <<enumeration>>
        WakeWord
        Stt
        Tts
    }

    class ModelStatus {
        <<enumeration>>
        Ready
        Loading
        Missing
        Error(String)
    }

    class VoiceProfile {
        +id: VoiceId
        +name: String
        +language: Locale
        +model_id: ModelId
    }

    %% ══════════════════════════════════════════
    %% 1.4. Настройки и состояние среды
    %% ══════════════════════════════════════════
    class AppSettings {
        +activation: ActivationSettings
        +audio: AudioSettings
        +language: LanguageSettings
        +appearance: AppearanceSettings
        +background: BackgroundSettings
        +power: PowerSettings
        +default() AppSettings
    }

    class SettingsBundle {
        +schema_version: u32
        +exported_at: Timestamp
        +settings: AppSettings
    }

    class SettingsImportReport {
        +applied: bool
        +warnings: Vec~SettingsImportWarning~
    }

    class ActivationSettings {
        +wake_word_enabled: bool
        +wake_word_phrase: String
        +sensitivity: f32
    }

    class AudioSettings {
        +input_device_id: Option~AudioDeviceId~
        +output_device_id: Option~AudioDeviceId~
        +auto_switch_input_on_headset: bool
        +auto_switch_output_on_headset: bool
        +voice_profile_id: Option~VoiceId~
    }

    class LanguageSettings {
        +mode: LanguageMode
        +active_models: Vec~ModelId~
    }

    class LanguageMode {
        <<enumeration>>
        SystemDefault
        Manual(Locale)
    }

    class AppearanceSettings {
        +theme: ThemeMode
    }

    class ThemeMode {
        <<enumeration>>
        System
        Light
        Dark
    }

    class BackgroundSettings {
        +autostart: bool
        +minimize_to_tray_or_background: bool
        +listening_paused: bool
    }

    class PowerSettings {
        +disable_power_optimization: bool
        +battery_policy: PowerAdaptationPolicy
        +power_saver_policy: PowerAdaptationPolicy
    }

    class PowerState {
        <<enumeration>>
        AcPower
        Battery
        PowerSaver
    }

    %% ══════════════════════════════════════════
    %% 4. Абстракции подсистем (Трейты)
    %% ══════════════════════════════════════════
    class WakeWordEngine {
        <<interface>>
        +start(phrase: String, sensitivity: f32)
        +stop()
        +process_frame(samples: AudioFrame) bool
    }

    class SttEngine {
        <<interface>>
        +set_grammar(phrases: Vec~String~)
        +accept_audio(samples: AudioFrame) Option~String~
        +finalize() String
        +reset()
    }

    class VoskSttEngine {
        <<MVP adapter: vosk-api>>
        -model_paths: Vec~PathBuf~
        +set_grammar(phrases: Vec~String~)
        +accept_audio(samples: AudioFrame) Option~String~
        +finalize() String
        +reset()
    }

    class TtsEngine {
        <<interface>>
        +select_voice(profile: VoiceProfile)
        +synthesize(text: String) AudioBuffer
    }

    class AudioBackend {
        <<interface>>
        +list_devices() Vec~AudioDevice~
        +start_capture(device_id: Option~AudioDeviceId~)
        +stop_capture()
        +play(device_id: Option~AudioDeviceId~, buffer: AudioBuffer)
    }

    class SystemActionExecutor {
        <<interface>>
        +execute(action: CommandAction) Result~Unit, String~
    }

    %% ══════════════════════════════════════════
    %% Связи
    %% ══════════════════════════════════════════
    DesktopUISlint ..> CoreInput : sends
    MobileUIFlutter ..> CoreInput : sends
    OrpheusCore ..> CoreEvent : publishes
    OrpheusCore ..> CoreSnapshot : provides
    DesktopUISlint ..> CoreEvent : subscribes
    MobileUIFlutter ..> CoreEvent : subscribes
    CoreInput ..> OrpheusCore : handled by

    OrpheusCore *-- AssistantState
    OrpheusCore *-- AppSettings
    OrpheusCore *-- ProtectedAppRegistry
    OrpheusCore *-- PowerState
    OrpheusCore o-- VoiceCommand
    OrpheusCore o-- VoiceModel
    OrpheusCore o-- VoiceProfile
    OrpheusCore o-- AudioDevice

    OrpheusCore --> WakeWordEngine : uses
    OrpheusCore --> SttEngine : uses
    OrpheusCore --> TtsEngine : uses
    OrpheusCore --> AudioBackend : uses
    OrpheusCore --> SystemActionExecutor : uses
    VoskSttEngine ..|> SttEngine : implements

    CoreSnapshot *-- AssistantState
    CoreSnapshot *-- PowerState
    CoreSnapshot *-- AppSettings
    CoreEvent ..> AudioRouteChangeReason : carries
    CoreEvent ..> ImportReport : carries
    CoreEvent ..> SettingsImportReport : carries
    CoreEvent ..> SecurityViolation : carries

    VoiceCommand *-- TriggerPhrase
    VoiceCommand *-- CommandAction
    CommandAction ..> AppTarget : LaunchApp / CloseApp
    CommandBundle o-- VoiceCommand
    ImportReport o-- SecurityViolation

    ProtectedAppRegistry *-- ProtectedAppRule
    ProtectedAppRule *-- ProtectedCategory
    ProtectedAppRegistry ..> SecurityViolation : produces
    SecurityViolation *-- AppTarget
    SecurityViolation *-- ProtectedCategory
    SecurityViolation *-- SecurityCheckStage

    AudioDevice *-- AudioDirection
    AudioDevice *-- AudioDeviceKind
    VoiceModel *-- ModelKind
    VoiceModel *-- ModelStatus
    VoiceProfile --> VoiceModel : model_id

    AppSettings *-- ActivationSettings
    AppSettings *-- AudioSettings
    AppSettings *-- LanguageSettings
    AppSettings *-- AppearanceSettings
    AppSettings *-- BackgroundSettings
    AppSettings *-- PowerSettings
    SettingsBundle *-- AppSettings
    LanguageSettings *-- LanguageMode
    AppearanceSettings *-- ThemeMode
```

---

## 2. UML-диаграммы последовательности

### 2.1. Основной цикл обработки голосовой команды

Показаны оба пути активации (ручной и по ключевому слову), блокировка кнопки активации во всех активных фазах (`Listening`, `Recognizing`, `Executing`, `Speaking`), потоковое распознавание по активным (`enabled == true`) командам, обязательная проверка `ProtectedAppRegistry` перед выполнением, голосовой ответ TTS и гарантированный возврат в `Idle`.

```mermaid
sequenceDiagram
    autonumber
    actor User as Пользователь
    participant UI as UI (Slint / Flutter)
    participant Core as OrpheusCore
    participant Audio as AudioBackend
    participant WW as WakeWordEngine
    participant STT as SttEngine (vosk-api)
    participant Sec as ProtectedAppRegistry
    participant Exec as SystemActionExecutor
    participant TTS as TtsEngine

    Note over Core,UI: Начальное состояние: Idle (is_activation_locked = false)

    alt Ручная активация
        User->>UI: Нажать кнопку активации
        UI->>Core: CoreInput::ActivateManually
        alt is_activation_locked == true
            Core-->>UI: (игнорирование запроса)
        else is_activation_locked == false
            Core->>Core: Idle → Listening
        end
    else Активация по ключевому слову (Wake Word)
        Audio->>WW: Аудиопоток (активное устройство ввода)
        WW-->>Core: Ключевое слово обнаружено
        Core-->>UI: CoreEvent::WakeWordDetected
        Core->>Core: Idle → Listening
    end

    Core-->>UI: CoreEvent::StateChanged(Idle, Listening, locked=true)
    Note over UI: Кнопка активации заблокирована

    Core->>Audio: start_capture(active_input_device)
    Core->>Core: Listening → Recognizing
    Core-->>UI: CoreEvent::StateChanged(Listening, Recognizing, locked=true)

    loop Потоковое распознавание (активная грамматика: enabled == true)
        Audio->>STT: accept_audio(frame)
        opt Промежуточный результат
            STT-->>Core: partial text
            Core-->>UI: CoreEvent::PartialSpeechRecognized(text)
        end
    end

    STT-->>Core: finalize() → final text
    Core->>Audio: stop_capture()
    Core-->>UI: CoreEvent::FinalSpeechRecognized(text)
    Core->>Core: Сопоставление с командами (enabled == true)

    alt Команда не распознана или отключена
        Core-->>UI: CoreEvent::CommandNotRecognized(text)
        opt Озвучить короткое сообщение
            Core->>Core: Recognizing → Speaking
            Core-->>UI: CoreEvent::StateChanged(Recognizing, Speaking, locked=true)
            Core->>TTS: synthesize(message)
            TTS-->>Core: AudioBuffer
            Core->>Audio: play(active_output_device, buffer)
        end
    else Команда найдена
        Core-->>UI: CoreEvent::CommandMatched(command_id)
        Core->>Core: Recognizing → Executing
        Core-->>UI: CoreEvent::StateChanged(Recognizing, Executing, locked=true)

        Core->>Sec: check_command(cmd, SecurityCheckStage::Execute)

        alt Приложение защищено (SecurityViolation)
            Sec-->>Core: Some(violation)
            Core-->>UI: CoreEvent::ProtectedAppBlocked(violation)
            Note over Exec: SystemActionExecutor не вызывается
            opt Озвучить причину блокировки
                Core->>Core: Executing → Speaking
                Core-->>UI: CoreEvent::StateChanged(Executing, Speaking, locked=true)
                Core->>TTS: synthesize(violation.message)
                TTS-->>Core: AudioBuffer
                Core->>Audio: play(active_output_device, buffer)
            end
        else Проверка безопасности пройдена
            Sec-->>Core: None
            Core->>Exec: execute(cmd.action)
            alt Успешное выполнение
                Exec-->>Core: Ok(())
                Core-->>UI: CoreEvent::CommandExecuted(command_id)
            else Ошибка выполнения
                Exec-->>Core: Err(reason)
                Core-->>UI: CoreEvent::CommandExecutionFailed(command_id, reason)
            end
            opt Есть текст ответа (response_text / уведомление об ошибке)
                Core->>Core: Executing → Speaking
                Core-->>UI: CoreEvent::StateChanged(Executing, Speaking, locked=true)
                Core->>TTS: synthesize(response)
                TTS-->>Core: AudioBuffer
                Core->>Audio: play(active_output_device, buffer)
            end
        end
    end

    Core->>Core: → Idle (гарантированный возврат при успехе или сбое)
    Core-->>UI: CoreEvent::StateChanged(prev, Idle, locked=false)
    Note over UI: Кнопка активации разблокирована
```

### 2.2. Управление командами, импорт и проверка безопасности

Показаны создание команды, переключение `enabled` без удаления (с пересборкой активной грамматики STT) и импорт `CommandBundle` с валидацией схемы и проверкой защищённых приложений на этапах `Create`, `Edit` и `Import`.

```mermaid
sequenceDiagram
    autonumber
    actor User as Пользователь
    participant UI as UI (Slint / Flutter)
    participant Core as OrpheusCore
    participant Sec as ProtectedAppRegistry
    participant STT as SttEngine (vosk-api)

    rect rgb(235, 245, 255)
        Note over User,STT: Создание (или редактирование) команды
        User->>UI: Сохранить команду
        UI->>Core: CoreInput::CreateCommand(cmd)
        Core->>Sec: check_command(cmd, SecurityCheckStage::Create)
        alt Защищённое приложение
            Sec-->>Core: Some(violation)
            Core-->>UI: CoreEvent::ProtectedAppBlocked(violation)
        else Разрешено
            Sec-->>Core: None
            Core->>Core: Сохранить команду в хранилище
            opt cmd.enabled == true
                Core->>STT: set_grammar(active_trigger_phrases)
            end
            Core-->>UI: CoreEvent::CommandsUpdated
        end
    end

    rect rgb(245, 245, 235)
        Note over User,STT: Включение / выключение команды без удаления
        User->>UI: Переключить статус команды
        UI->>Core: CoreInput::SetCommandEnabled(id, enabled)
        Core->>Core: Обновить cmd.enabled (без удаления)
        Core->>STT: set_grammar(active_trigger_phrases where enabled == true)
        Core-->>UI: CoreEvent::CommandsUpdated
    end

    rect rgb(240, 255, 240)
        Note over User,STT: Импорт команд из файла (CommandBundle)
        User->>UI: Выбрать файл для импорта
        UI->>Core: CoreInput::ImportCommands(path)
        alt Ошибка чтения файла или формата контейнера
            Core-->>UI: CoreEvent::ImportFailed(reason)
        else Файл прочитан
            loop Для каждой команды в CommandBundle.commands
                Core->>Core: Валидация схемы и полей
                alt Ошибка схемы
                    Core->>Core: Добавить в report.rejected_invalid
                else Схема валидна
                    Core->>Sec: check_command(cmd, SecurityCheckStage::Import)
                    alt Защищённое приложение
                        Sec-->>Core: Some(violation)
                        Core->>Core: Добавить в report.blocked_security
                        Core-->>UI: CoreEvent::ProtectedAppBlocked(violation)
                    else Разрешено
                        Sec-->>Core: None
                        Core->>Core: Добавить/обновить команду и в report.imported
                    end
                end
            end
            Core->>STT: set_grammar(active_trigger_phrases where enabled == true)
            Core-->>UI: CoreEvent::ImportCompleted(ImportReport)
            Core-->>UI: CoreEvent::CommandsUpdated
        end
    end
```

### 2.3. Автопереключение аудиоустройств и режимы энергопотребления

Показана независимая обработка автопереключения ввода и вывода при подключении/отключении гарнитуры/наушников, а также адаптация под режим питания с учётом флага `disable_power_optimization`.

```mermaid
sequenceDiagram
    autonumber
    participant OS as Платформенный адаптер / ОС
    participant Core as OrpheusCore
    participant WW as WakeWordEngine
    participant UI as UI (Slint / Flutter)

    rect rgb(240, 248, 255)
        Note over OS,UI: Подключение наушников / гарнитуры
        OS->>Core: CoreInput::AudioDeviceConnected(device)
        Core-->>UI: CoreEvent::AudioDevicesUpdated(inputs, outputs)
        opt device.direction == Input и auto_switch_input_on_headset == true
            Core->>Core: active_input_device = Some(device.id)
            Core-->>UI: CoreEvent::AudioRouteChanged(Input, Some(device.id), HeadsetConnectedAutoSwitch)
        end
        opt device.direction == Output и auto_switch_output_on_headset == true
            Core->>Core: active_output_device = Some(device.id)
            Core-->>UI: CoreEvent::AudioRouteChanged(Output, Some(device.id), HeadsetConnectedAutoSwitch)
        end
    end

    rect rgb(255, 245, 240)
        Note over OS,UI: Отключение гарнитуры / наушников
        OS->>Core: CoreInput::AudioDeviceDisconnected(device_id)
        Core-->>UI: CoreEvent::AudioDevicesUpdated(inputs, outputs)
        opt Отключён активный ввод и auto_switch_input_on_headset == true
            Core->>Core: active_input_device = builtin_input_id
            Core-->>UI: CoreEvent::AudioRouteChanged(Input, builtin_input_id, HeadsetDisconnectedFallbackToBuiltIn)
        end
        opt Отключён активный вывод и auto_switch_output_on_headset == true
            Core->>Core: active_output_device = builtin_output_id
            Core-->>UI: CoreEvent::AudioRouteChanged(Output, builtin_output_id, HeadsetDisconnectedFallbackToBuiltIn)
        end
    end

    rect rgb(245, 240, 255)
        Note over OS,UI: Смена режима питания ОС
        OS->>Core: CoreInput::PowerStateChanged(power_state)
        alt settings.power.disable_power_optimization == true
            Core->>Core: Оптимизация отключена пользователем
            Core-->>UI: CoreEvent::PowerProfileApplied(power_state, optimization_active=false)
        else Оптимизация разрешена
            Core->>Core: Применить battery_policy / power_saver_policy
            opt Политика требует паузы фонового прослушивания
                Core->>WW: stop()
                Core->>Core: Idle → Paused
                Core-->>UI: CoreEvent::StateChanged(Idle, Paused, locked=false)
            end
            Core-->>UI: CoreEvent::PowerProfileApplied(power_state, optimization_active=true)
        end
    end
```

### 2.4. Импорт/экспорт настроек и сброс к настройкам по умолчанию

Показаны экспорт и импорт `SettingsBundle` с валидацией схемы и мягкой адаптацией отсутствующих устройств/моделей при переносе между устройствами, а также откат к неудаляемому базовому набору `AppSettings::default()`.

```mermaid
sequenceDiagram
    autonumber
    actor User as Пользователь
    participant UI as UI (Slint / Flutter)
    participant Core as OrpheusCore
    participant Audio as AudioBackend
    participant WW as WakeWordEngine

    rect rgb(240, 255, 240)
        Note over User,WW: Экспорт настроек
        User->>UI: Экспортировать настройки
        UI->>Core: CoreInput::ExportSettings(path)
        Core->>Core: Собрать SettingsBundle (schema_version, exported_at, settings)
        alt Успешная запись файла
            Core-->>UI: CoreEvent::SettingsExportCompleted(path)
        else Ошибка записи
            Core-->>UI: CoreEvent::SettingsExportFailed(reason)
        end
    end

    rect rgb(235, 245, 255)
        Note over User,WW: Импорт настроек
        User->>UI: Выбрать файл настроек
        UI->>Core: CoreInput::ImportSettings(path)
        alt Ошибка чтения или несовместимая схема
            Core-->>UI: CoreEvent::SettingsImportFailed(reason)
        else Схема валидна
            Core->>Audio: list_devices()
            Audio-->>Core: доступные устройства
            Core->>Core: Валидация AudioDeviceId / ModelId / VoiceId
            opt Отсутствуют устройства или модели
                Core->>Core: Сбросить AudioDeviceId в None, пропустить отсутствующие ModelId/VoiceId
                Core->>Core: Записать предупреждения в SettingsImportReport.warnings
            end
            Core->>Core: Применить и сохранить AppSettings
            Core-->>UI: CoreEvent::SettingsImportCompleted(report)
            Core-->>UI: CoreEvent::SettingsUpdated(settings)
        end
    end

    rect rgb(255, 245, 235)
        Note over User,WW: Сброс к настройкам по умолчанию (неудаляемый набор)
        User->>UI: Нажать «Сбросить настройки»
        UI->>Core: CoreInput::ResetSettingsToDefaults
        Core->>Core: settings = AppSettings::default()
        Core->>Core: Сохранить настройки и обновить подсистемы
        opt Изменён режим Wake Word / энергопотребления
            Core->>WW: Обновить состояние (start/stop)
        end
        Core-->>UI: CoreEvent::SettingsUpdated(settings)
    end
```

---

## 3. Проверка соответствия `Architecture.md` и `SPEC.md`

### 3.1. Сверка с `Architecture.md`

| Раздел `Architecture.md` | Статус | Что проверено |
| --- | --- | --- |
| 1.1. Команды и действия | Соответствует | Включены `VoiceCommand` (с `enabled`, `triggers`, `action`, `response_text`, `created_at`/`updated_at`), `TriggerPhrase`, `CommandAction` (MVP: `LaunchApp`, `CloseApp`, `SystemAction`; задел: `RunShellScript`, `SendHotkey`), `AppTarget`, `CommandBundle`, `ImportReport`. |
| 1.2. Безопасность | Соответствует | Включены `ProtectedAppRegistry`, `ProtectedAppRule`, `ProtectedCategory` (`Antivirus`, `Banking`, `PasswordManager`, `SensitiveData`), `SecurityViolation`, `SecurityCheckStage` (`Create`, `Edit`, `Import`, `Execute`). |
| 1.3. Аудио, языки и модели | Соответствует | Включены `AudioDevice`, `AudioDirection`, `AudioDeviceKind`, `VoiceModel`, `ModelKind`, `ModelStatus`, `VoiceProfile`. |
| 1.4. Настройки и состояние среды | Соответствует | Включены `AppSettings` (с `Default` для отката к базовому набору), все 6 вложенных структур (`ActivationSettings`, `AudioSettings`, `LanguageSettings`, `AppearanceSettings`, `BackgroundSettings`, `PowerSettings`), `SettingsBundle`, `SettingsImportReport`, `PowerState`, `ThemeMode`, `LanguageMode`, а также все 7 полей `CoreSnapshot`. |
| 2. Машина состояний `AssistantState` | Соответствует | Все 6 состояний (`Idle`, `Paused`, `Listening`, `Recognizing`, `Executing`, `Speaking`), основной цикл, `Idle ↔ Paused`, блокировка `is_activation_locked` в активных фазах и гарантированный возврат в `Idle` при ошибках и блокировках. |
| 3.1. Входящие действия `CoreInput` | Соответствует | Все 4 группы (жизненный цикл, управление командами, настройки включая `ResetSettingsToDefaults`/`ImportSettings`/`ExportSettings`, системные сигналы ОС) — все 31 вариант отражены в `CoreInput`. |
| 3.2. Исходящие события `CoreEvent` | Соответствует | Все 4 группы (жизненный цикл и STT, команды/импорт/экспорт, безопасность, аудио/модели/настройки/питание включая `SettingsImport*`/`SettingsExport*`) — все 24 варианта и `AudioRouteChangeReason` отражены. |
| 4. Абстракции (трейты) | Соответствует | Все 5 трейтов (`WakeWordEngine`, `SttEngine`, `TtsEngine`, `AudioBackend`, `SystemActionExecutor`) и MVP-реализация `VoskSttEngine` (`vosk-api`). |

### 3.2. Сверка с `SPEC.md`

| Требование `SPEC.md` | Статус | Комментарий |
| --- | --- | --- |
| Гибридная архитектура без WebView | Соответствует | Бизнес-логика сосредоточена в `OrpheusCore` (Rust); UI-слои `DesktopUISlint` (Linux, `ksni`/`zbus`) и `MobileUIFlutter` (Android, `flutter_rust_bridge`) тонкие. HTML/CSS/JS/WebView отсутствуют. |
| FR 1: Активация и блокировка кнопки | Соответствует | Оба режима активации (Wake Word и ручная кнопка) и блокировка до полного завершения цикла отражены в диаграмме 2.1. |
| FR 2: Локальные STT/TTS, языки, несколько моделей | Соответствует | `LanguageMode` (`SystemDefault` / `Manual`), `active_models: Vec<ModelId>`, `VoiceProfile`, `SttEngine` (`vosk-api`) и `TtsEngine` отражены. |
| FR 3: Управление командами, `enabled`, импорт/экспорт, задел действий | Соответствует | Добавление, редактирование, удаление, включение/выключение без удаления (исключение из грамматики STT), импорт/экспорт `CommandBundle` и будущие `RunShellScript`/`SendHotkey` присутствуют. |
| FR 4: Ограничения безопасности | Соответствует | Проверка `ProtectedAppRegistry` на всех 4 этапах (`Create`, `Edit`, `Import`, `Execute`) и оповещение через `ProtectedAppBlocked(SecurityViolation)` отражены; `SystemActionExecutor` не вызывается при блокировке. |
| FR 5: Аудио, голос и раздельное автопереключение | Соответствует | Раздельный выбор устройств ввода/вывода, `VoiceProfile`, а также независимые флаги `auto_switch_input_on_headset` и `auto_switch_output_on_headset` с возвратом на встроенные устройства отражены в диаграммах классов и 2.3. |
| FR 6: Тема, фон, энергопотребление, перенос и сброс настроек | Соответствует | `ThemeMode` (`System`, `Light`, `Dark`, по умолчанию `System`), `BackgroundSettings`, `PowerSettings` (включая `disable_power_optimization`), `SettingsBundle`/`SettingsImportReport` и `ResetSettingsToDefaults` → `AppSettings::default()` отражены в диаграммах классов и 2.4. |
| NFR: Приватность и автономность | Соответствует | В диаграммах нет сетевых участников и вызовов внешних облачных сервисов — вся обработка локальна. |

### 3.3. Замеченные нюансы (мелкие уточнения на будущее)

1. **`OrpheusCore` отсутствует как именованный тип в `Architecture.md`:** он добавлен в UML-диаграмму как фасадный контейнер ядра, чтобы явно связать сущности, настройки, машину состояний и трейты.
2. **`CoreSnapshot` и `SystemThemeChanged(ResolvedTheme)` / `AppVisibilityChanged(VisibilityState)`:** оба системных сигнала описаны в `CoreInput` в `Architecture.md`, однако в `CoreSnapshot` сейчас нет поля `resolved_theme: ResolvedTheme` и состояния видимости (равно как в `CoreEvent` нет отдельного события для смены видимости). Это не блокирует реализацию и может быть уточнено в `Architecture.md` при проектировании UI-слоя.
3. **Валидация схемы и редактирование команды:** в диаграмме 2.2 этап `Edit` (`UpdateCommand`) объединён с `CreateCommand` по одинаковому потоку проверки через `ProtectedAppRegistry`, но с `SecurityCheckStage::Edit`.
4. **Неизменяемые/нефункциональные требования вне UML:** численные лимиты из NFR (≤ 300 МБ на диске, задержки ≤ 200–300 мс / ≤ 300–500 мс, CPU ≤ 2–5%, RAM ≤ 100–150 МБ) относятся к реализации и профилированию и не кодируются в UML-диаграммах классов и последовательностей.
5. **Значение по умолчанию `ThemeMode::System`:** зафиксировано в `Architecture.md` и `SPEC.md`; в Mermaid-диаграмме классов значения по умолчанию полей не выражаются синтаксически, поэтому учтено в таблице соответствия.
6. **Откат на встроенное устройство при `AudioDeviceDisconnected`:** при отключении гарнитуры в диаграмме 2.3 используется `builtin_input_id` / `builtin_output_id` (устройства с `AudioDeviceKind::BuiltIn`), а при недоступности выбранного вручную устройства в `Architecture.md` предусмотрена причина `DeviceUnavailableFallback`.
