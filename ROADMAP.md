# Roadmap de Futuros Desarrollos — Switch2NUP

Ideas y conversiones planificadas para evolucionar **Switch2NUP** hacia un conversor moderno multi-consola manteniendo la interfaz limpia (estilo bento), rendimiento nativo en Rust y distribución multiplataforma con auto-actualización.

---

## 1. Nintendo Switch 1 / 2 (Mejoras prioritarias)
- [ ] **Soporte directo para `.nsz` y `.xcz`**: descomprimir automáticamente contenedores comprimidos antes de empaquetar en `.nup`.
- [ ] **Cola por lotes (Batch Queue)**: soltar una carpeta completa con múltiples juegos (Base + Updates + DLCs mezclados), agruparlos automáticamente por `Title ID` y convertirlos en secuencia.
- [ ] **Modo dividir / extraer `.nup`**: explorar contenidos de un `.nup`, extraer `ExeFS`/`RomFS` o generar paquetes separados (`base`, `update`, `dlc`).
- [ ] **Conversión inversa y utilidades Switch**: `.xci` ↔ `.nsp`, recorte (trimming) de `.xci` y verificación de firmas NCA.

---

## 2. Conversiones para otras consolas (ROMs e imágenes)

| Consola(s) | Formatos de entrada | Formato destino | Motor / Herramienta sugerida | Notas |
| :--- | :--- | :--- | :--- | :--- |
| **PS1, PS2, Dreamcast, Saturn, Sega CD, PC Engine CD** | `.bin` + `.cue`, `.iso`, `.gdi`, `.img` | **`.chd`** | `chdman` (MAME) | Estándar sin pérdida para DuckStation, PCSX2, Flycast y RetroArch. |
| **PSP** | `.iso` | **`.chd`** / **`.cso`** / **`.zso`** | `chdman` / `maxcso` | Compresión rápida compatible con PPSSPP. |
| **GameCube / Wii** | `.iso`, `.gcm`, `.wbfs`, `.ciso`, `.nkit.iso` | **`.rvz`** | `dolphin-tool` (Dolphin) | Compresión moderna con Zstandard y preservación exacta para Dolphin. |
| **Wii U** | Carpetas WUP, `.wud`, `.wux`, `.rpx` | **`.wua`** | Cemu / `wua` packer | Unifica Base + Update + DLC en un solo archivo (concepto equivalente a `.nup`). |
| **Nintendo 3DS** | `.3ds`, `.cia` | **`.cci` / `.z3ds`** | `makerom` / `ctrtool` / `z3ds` | Descifrado y compresión para Azahar / forks de Citra. |
| **Xbox / Xbox 360** | `.iso` (Redump) | **`.xiso`** / **GOD** | `extract-xiso` / `iso2god-rs` | Listo para xemu y Xenia (`iso2god-rs` está escrito en Rust). |
| **PS3** | Carpetas JB, `.iso` | **`.iso` descifrado** | `ps3dec` / `makeps3iso` | Organización y verificación para RPCS3. |
| **Consolas 8/16/32-bit (NES, SNES, N64, GBA, NDS, Mega Drive)** | `.nes`, `.sfc`, `.z64`, `.gba`, `.nds`, `.md` | **`.zip` / `.7z`** | `zip` / `sevenz-rust` | Empaquetado limpio por juego + renombrado automático. |

---

## 3. Funciones transversales y arquitectura futura
- [ ] **Verificación contra bases Redump / No-Intro**: comprobar hashes (`CRC32`, `MD5`, `SHA-1`) y renombrar automáticamente al título oficial limpio.
- [ ] **Gestor modular de motores (Sidecars bajo demanda)**: mantener el instalador base ligero descargando herramientas adicionales (`chdman`, `dolphin-tool`, `iso2god-rs`, etc.) solo cuando el usuario active esa consola.
- [ ] **Selector de perfil por consola en la UI**: pestañas o selector limpio en la barra superior (*Switch*, *PlayStation*, *GameCube/Wii*, *Wii U*, *3DS*, *Xbox*, *Retro*) reutilizando el mismo stepper visual y la cola de conversión en Rust.
- [ ] **Perfiles de salida por emulador / dispositivo**: presets rápidos (por ejemplo *Steam Deck / EmuDeck*, *PC Linux*, *RetroArch*, *Biblioteca de archivo*).
- [ ] **Notificaciones del sistema y sonido opcional** al terminar colas largas de varios juegos.
