import 'dart:async';

import 'package:flutter/foundation.dart';

import '../bridge/orpheus_bridge.dart';

/// Проекция `CoreSnapshot` для тонкого Flutter UI.
class MobileViewState {
  const MobileViewState({
    required this.stateLabel,
    required this.isActivationLocked,
    required this.isPaused,
    required this.statusMessage,
    this.securityAlert,
  });

  final String stateLabel;
  final bool isActivationLocked;
  final bool isPaused;
  final String statusMessage;
  final String? securityAlert;
}

/// Тонкий мобильный UI-контроллер на Android (`MobileUIFlutter` из `UML.md`).
/// Не дублирует бизнес-логику: делегирует все действия в `orpheus-core` через `bridge`.
class MobileUIFlutter extends ChangeNotifier {
  MobileUIFlutter({required this.bridge}) {
    _subscription = bridge.events.listen(onEvent);
    _viewState = render(bridge.snapshot());
  }

  final OrpheusBridge bridge;
  late final StreamSubscription<CoreEvent> _subscription;

  String _statusMessage = 'Готов к работе';
  String? _securityAlert;
  late MobileViewState _viewState;

  MobileViewState get viewState => _viewState;

  void sendInput(CoreInput input) {
    bridge.sendInput(input);
    _viewState = render(bridge.snapshot());
    notifyListeners();
  }

  void onEvent(CoreEvent event) {
    if (event.kind == 'ProtectedAppBlocked') {
      _securityAlert = event.message;
    } else if (event.message != null) {
      _statusMessage = event.message!;
    }
    _viewState = render(bridge.snapshot());
    notifyListeners();
  }

  MobileViewState render(CoreSnapshot snapshot) {
    return MobileViewState(
      stateLabel: _formatState(snapshot.state),
      isActivationLocked: snapshot.isActivationLocked,
      isPaused: snapshot.state == AssistantState.paused,
      statusMessage: _statusMessage,
      securityAlert: _securityAlert,
    );
  }

  static String _formatState(AssistantState state) {
    return switch (state) {
      AssistantState.idle => 'Ожидание',
      AssistantState.paused => 'Пауза',
      AssistantState.listening => 'Прослушивание',
      AssistantState.recognizing => 'Распознавание',
      AssistantState.executing => 'Выполнение',
      AssistantState.speaking => 'Ответ',
    };
  }

  @override
  void dispose() {
    _subscription.cancel();
    bridge.dispose();
    super.dispose();
  }
}
