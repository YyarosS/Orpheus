import 'package:flutter/widgets.dart';

import 'bridge/orpheus_bridge.dart';
import 'ui/mobile_ui_flutter.dart';

void main() {
  runApp(OrpheusApp(bridge: StubOrpheusBridge()));
}

class OrpheusApp extends StatefulWidget {
  const OrpheusApp({super.key, required this.bridge});

  final OrpheusBridge bridge;

  @override
  State<OrpheusApp> createState() => _OrpheusAppState();
}

class _OrpheusAppState extends State<OrpheusApp> {
  late final MobileUIFlutter _controller;

  @override
  void initState() {
    super.initState();
    _controller = MobileUIFlutter(bridge: widget.bridge);
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Directionality(
      textDirection: TextDirection.ltr,
      child: AnimatedBuilder(
        animation: _controller,
        builder: (context, _) {
          final view = _controller.viewState;
          return Container(
            color: const Color(0xFFFFFFFF),
            padding: const EdgeInsets.all(20),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                const Text(
                  'Orpheus',
                  style: TextStyle(
                    fontSize: 24,
                    fontWeight: FontWeight.w700,
                    color: Color(0xFF111111),
                  ),
                ),
                const SizedBox(height: 12),
                Text(
                  'Статус: ${view.stateLabel}',
                  style: const TextStyle(
                    fontSize: 16,
                    color: Color(0xFF222222),
                  ),
                ),
                const SizedBox(height: 16),
                GestureDetector(
                  key: const Key('activate-button'),
                  onTap: view.isActivationLocked
                      ? null
                      : () => _controller.sendInput(CoreInput.activateManually),
                  child: Container(
                    padding: const EdgeInsets.symmetric(
                      vertical: 12,
                      horizontal: 16,
                    ),
                    color: view.isActivationLocked
                        ? const Color(0xFFBDBDBD)
                        : const Color(0xFF1E88E5),
                    child: Text(
                      view.isActivationLocked
                          ? 'Выполняется…'
                          : 'Активировать вручную',
                      textAlign: TextAlign.center,
                      style: const TextStyle(color: Color(0xFFFFFFFF)),
                    ),
                  ),
                ),
                const SizedBox(height: 12),
                Row(
                  children: [
                    Expanded(
                      child: GestureDetector(
                        key: const Key('pause-button'),
                        onTap: () => _controller.sendInput(
                          view.isPaused
                              ? CoreInput.resumeListening
                              : CoreInput.pauseListening,
                        ),
                        child: Container(
                          padding: const EdgeInsets.symmetric(vertical: 10),
                          color: const Color(0xFFE0E0E0),
                          child: Text(
                            view.isPaused ? 'Возобновить' : 'Пауза',
                            textAlign: TextAlign.center,
                            style: const TextStyle(color: Color(0xFF111111)),
                          ),
                        ),
                      ),
                    ),
                    const SizedBox(width: 12),
                    Expanded(
                      child: GestureDetector(
                        key: const Key('reset-button'),
                        onTap: () => _controller
                            .sendInput(CoreInput.resetSettingsToDefaults),
                        child: Container(
                          padding: const EdgeInsets.symmetric(vertical: 10),
                          color: const Color(0xFFE0E0E0),
                          child: const Text(
                            'Сбросить настройки',
                            textAlign: TextAlign.center,
                            style: TextStyle(color: Color(0xFF111111)),
                          ),
                        ),
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 16),
                Text(
                  view.statusMessage,
                  style: const TextStyle(color: Color(0xFF444444)),
                ),
                if (view.securityAlert != null) ...[
                  const SizedBox(height: 12),
                  Container(
                    padding: const EdgeInsets.all(12),
                    color: const Color(0xFFFFE8E8),
                    child: Text(
                      'Безопасность: ${view.securityAlert}',
                      style: const TextStyle(color: Color(0xFF9B1C1C)),
                    ),
                  ),
                ],
              ],
            ),
          );
        },
      ),
    );
  }
}
