import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:orpheus_mobile/bridge/orpheus_bridge.dart';
import 'package:orpheus_mobile/main.dart';

void main() {
  testWidgets('OrpheusApp locks activation button after manual activation',
      (WidgetTester tester) async {
    await tester.pumpWidget(OrpheusApp(bridge: StubOrpheusBridge()));

    expect(find.text('Статус: Ожидание'), findsOneWidget);
    final activateButton = find.byKey(const Key('activate-button'));
    expect(activateButton, findsOneWidget);

    await tester.tap(activateButton);
    await tester.pump();

    expect(find.text('Статус: Прослушивание'), findsOneWidget);
    expect(find.text('Выполняется…'), findsOneWidget);
    final gesture = tester.widget<GestureDetector>(activateButton);
    expect(gesture.onTap, isNull);
  });
}
