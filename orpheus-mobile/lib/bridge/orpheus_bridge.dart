import 'dart:async';

/// Состояния машины состояний `AssistantState` (отражают `orpheus-core`).
enum AssistantState {
  idle,
  paused,
  listening,
  recognizing,
  executing,
  speaking,
}

/// Режим питания устройства `PowerState`.
enum PowerState {
  acPower,
  battery,
  powerSaver,
}

/// Режим темы оформления `ThemeMode`.
enum OrpheusThemeMode {
  system,
  light,
  dark,
}

/// Снимок состояния ядра `CoreSnapshot` для тонкого мобильного UI.
class CoreSnapshot {
  const CoreSnapshot({
    required this.state,
    required this.isActivationLocked,
    required this.powerState,
    required this.powerOptimizationActive,
    required this.theme,
    this.activeInputDevice,
    this.activeOutputDevice,
  });

  final AssistantState state;
  final bool isActivationLocked;
  final String? activeInputDevice;
  final String? activeOutputDevice;
  final PowerState powerState;
  final bool powerOptimizationActive;
  final OrpheusThemeMode theme;
}

/// Входящее действие `CoreInput`, отправляемое из Flutter UI в `orpheus-core`.
class CoreInput {
  const CoreInput(this.kind, [this.payload]);

  final String kind;
  final Object? payload;

  static const activateManually = CoreInput('ActivateManually');
  static const pauseListening = CoreInput('PauseListening');
  static const resumeListening = CoreInput('ResumeListening');
  static const resetSettingsToDefaults = CoreInput('ResetSettingsToDefaults');
}

/// Исходящее событие ядра `CoreEvent`, получаемое Flutter UI из `orpheus-core`.
class CoreEvent {
  const CoreEvent(this.kind, {this.message});

  final String kind;
  final String? message;
}

/// Контракт тонкого моста `flutter_rust_bridge` к `orpheus-core`.
abstract class OrpheusBridge {
  CoreSnapshot snapshot();
  Stream<CoreEvent> get events;
  void sendInput(CoreInput input);
  void dispose();
}

/// Локальный адаптер-заглушка моста для автономного запуска и widget-тестов
/// (в Android-сборке подменяется сгенерированным клиентом `flutter_rust_bridge`).
class StubOrpheusBridge implements OrpheusBridge {
  final StreamController<CoreEvent> _events =
      StreamController<CoreEvent>.broadcast();

  AssistantState _state = AssistantState.idle;
  PowerState _powerState = PowerState.acPower;
  OrpheusThemeMode _theme = OrpheusThemeMode.system;

  @override
  CoreSnapshot snapshot() {
    final locked = _state == AssistantState.listening ||
        _state == AssistantState.recognizing ||
        _state == AssistantState.executing ||
        _state == AssistantState.speaking;
    return CoreSnapshot(
      state: _state,
      isActivationLocked: locked,
      powerState: _powerState,
      powerOptimizationActive: _powerState != PowerState.acPower,
      theme: _theme,
    );
  }

  @override
  Stream<CoreEvent> get events => _events.stream;

  @override
  void sendInput(CoreInput input) {
    switch (input.kind) {
      case 'ActivateManually':
        if (snapshot().isActivationLocked) {
          return;
        }
        _state = AssistantState.listening;
        _events.add(const CoreEvent('StateChanged', message: 'Прослушивание'));
      case 'PauseListening':
        _state = AssistantState.paused;
        _events.add(const CoreEvent('StateChanged', message: 'Пауза'));
      case 'ResumeListening':
        _state = AssistantState.idle;
        _events.add(const CoreEvent('StateChanged', message: 'Ожидание'));
      case 'ResetSettingsToDefaults':
        _theme = OrpheusThemeMode.system;
        _powerState = PowerState.acPower;
        _events.add(
          const CoreEvent('SettingsUpdated', message: 'Настройки сброшены'),
        );
    }
  }

  @override
  void dispose() {
    _events.close();
  }
}
