# Protocolo iPhone ↔ PC (versión 1)

La app del iPhone escucha en `127.0.0.1:48620` **del propio iPhone**, así que no
es accesible por Wi-Fi. La PC llega a ese puerto por el cable, a través de
`usbmuxd` (en Windows, `127.0.0.1:27015`, incluido en iTunes / Dispositivos Apple).

Cada mensaje, en ambos sentidos:

| bytes | contenido |
|---|---|
| 1 | tipo |
| 4 | longitud del contenido, big-endian |
| n | contenido |

| tipo | sentido | contenido |
|---|---|---|
| 1 HOLA | iPhone → PC | JSON `{"app":"webcam-iphone","proto":1,"name":"…"}`; siempre es el primero |
| 2 VIDEO | iPhone → PC | 1 byte de marcas (bit 0: fotograma clave), 8 bytes de tiempo en µs big-endian, y H.264 Annex B |
| 3 ESTADO | iPhone → PC | JSON `{"camera":"back","height":1080,"torch":false,"running":true}` |
| 16 CONTROL | PC → iPhone | JSON con cualquiera de `camera` (`front`/`back`), `height` (720/1080), `torch`, `keyframe: true` |

Los fotogramas clave llevan delante SPS y PPS. El tamaño puede cambiar en cualquier
fotograma clave (por ejemplo, al girar el teléfono). Los tipos desconocidos se ignoran.
