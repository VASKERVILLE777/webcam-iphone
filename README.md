# Webcam iPhone

Usa la cámara del iPhone en una PC con Windows, por cable USB.

- `ios/`: app del iPhone (Swift). Captura la cámara, comprime en H.264 por hardware y espera a la PC.
- `pc/`: programa de Windows (Rust). Llega a la app por el cable, descomprime el video y lo muestra.
- `PROTOCOLO.md`: mensajes que se cruzan entre los dos.

El video no pasa por la red: la app solo acepta conexiones que llegan por el cable.

## Estado

1. Ver la cámara en una ventana de la PC: escrito.
2. Que Windows 11 la muestre como webcam en Zoom, Meet, etc. (`MFCreateVirtualCamera`): pendiente.

## Compilar

- **iPhone:** `builder ios build`, con [ios-builder](https://github.com/MobAI-App/ios-builder), o la acción "iOS Build" en GitHub. Sale un `.ipa` sin firmar en los artefactos.
- **PC:** `cargo run --release` dentro de `pc/`, o el artefacto de la acción "Programa de PC".

## Usar

1. En la PC, instala "Dispositivos Apple" o iTunes, que traen el servicio USB de Apple.
2. Conecta el iPhone por cable y toca **Confiar**.
3. Abre la app Webcam en el iPhone y déjala en pantalla.
4. Abre `webcam-iphone.exe`.

Para probar la ventana sin iPhone, mira `pc/examples/iphone_simulado.rs`.
