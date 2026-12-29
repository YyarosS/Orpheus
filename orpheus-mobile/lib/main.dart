import 'package:flutter/widgets.dart';

void main() {
  runApp(const OrpheusApp());
}

class OrpheusApp extends StatelessWidget {
  const OrpheusApp({super.key});

  @override
  Widget build(BuildContext context) {
    return const Directionality(
      textDirection: TextDirection.ltr,
      child: Center(
        child: Text('Orpheus'),
      ),
    );
  }
}
