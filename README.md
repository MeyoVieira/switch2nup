# Switch2NUP

Aplicación de escritorio moderna (Rust + Tauri v2) para convertir juegos de Nintendo Switch 1 (`.nsp` y `.xci`) al formato contenedor **`.nup`** (`a55uka/nup` v1), combinando **Juego Base + Updates (con parches BKTR) + DLCs** en un único archivo verificado.

## Características

- **Soporte `.nsp` y `.xci`**: extrae particiones `PFS0` (NSP) y `secure` (XCI) mediante `nstool` empaquetado como sidecar.
- **Unificación Base + Update + DLC**: combina juego base, una o varias actualizaciones (aplicando parches BKTR con `--basenca`) y múltiples DLCs en un solo `.nup`.
- **Clasificación automática**: arrastra y suelta varios archivos juntos y la app detecta automáticamente Base, Update y DLC leyendo sus metadatos CNMT/NACP.
- **Empaquetador `.nup` v1 nativo en Rust**:
  - Compatible con `SPEC.md` v1 (`a55uka/nup`).
  - Compresión por archivo con **Zstandard multi-hilo (`zstdmt`)** (aprovecha múltiples núcleos CPU, fallback automático a `raw` si no ahorra tamaño).
  - **Deduplicación por SHA-256** entre Base y Updates para evitar duplicar archivos idénticos.
  - Incluye metadatos TLV (NPDM, NACP, título, publisher, versión, iconos y Build ID).
  - **Verificador integrado** (TOC SHA-256 + verificación completa de contenidos).
- **Multiplataforma**: instaladores listos en **GitHub Releases** para **Linux**, **Windows** y **macOS**.
- **Auto-actualización integrada**: revisa automáticamente nuevas versiones firmadas (`latest.json`) en GitHub Releases y actualiza con 1 clic dentro de la app.

---

## Descarga (GitHub Releases)

Descarga el instalador para tu sistema desde **[GitHub Releases](https://github.com/MeyoVieira/switch2nup/releases)**:

| Plataforma | Formatos disponibles |
| :--- | :--- |
| **Linux (`x86_64`)** | `.AppImage` (portable), `.deb` (Ubuntu/Debian/Mint), `.rpm` (Fedora/openSUSE/Bazzite) |
| **Windows (`x64`)** | `.exe` (NSIS) y `.msi` |
| **macOS** | `.dmg` para Apple Silicon (`aarch64`) e Intel (`x64`) |

### Uso rápido en Linux (`.AppImage`)

```bash
chmod +x Switch2NUP_*.AppImage
./Switch2NUP_*.AppImage
```

> **Consejos para Linux PC (`x86_64` / AMD & Intel):**
> - Si tu distro (ej. Ubuntu 22.04/24.04) no trae FUSE 2 por defecto, instala `libfuse2` (`sudo apt install libfuse2t64` o `libfuse2`) o ejecuta `./Switch2NUP_*.AppImage --appimage-extract-and-run`.
> - Si usas GPU NVIDIA con Wayland y la ventana aparece en blanco, ejecuta: `WEBKIT_DISABLE_DMABUF_RENDERER=1 ./Switch2NUP_*.AppImage`.

### Primer uso
1. En la barra superior, selecciona tu archivo **`prod.keys`** (extraído legalmente de tu propia consola; si ya lo tienes en `~/.switch/prod.keys`, la app lo detecta automáticamente).
2. Arrastra tu archivo **`.nsp`** o **`.xci`** base (y opcionalmente tus **Updates** y **DLCs**).
3. Haz clic en **Convertir a `.nup`**.

> **Nota legal:** Switch2NUP no incluye claves criptográficas, firmware ni contenido propietario. Debes proporcionar tu propio archivo `prod.keys`.

---

## Desarrollo local

### Requisitos
- Node.js 22+
- Rust (`rustup` / `cargo`)
- En Linux: `libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf libssl-dev libgtk-3-dev`

### Comandos

```bash
# 1. Instalar dependencias del frontend
npm install

# 2. Descargar binario sidecar nstool para tu plataforma
./scripts/fetch-nstool.sh

# 3. Ejecutar pruebas unitarias en Rust
cargo test --manifest-path src-tauri/Cargo.toml

# 4. Iniciar la app en modo desarrollo
npm run tauri dev
```

---

## Publicar un nuevo Release multiplataforma

Al subir un tag con formato `v*` (por ejemplo `v0.2.0`), GitHub Actions compila en paralelo **Linux** (`.AppImage`, `.deb`, `.rpm`), **Windows** (`.exe`, `.msi`) y **macOS** (`.dmg` Apple Silicon + Intel) y publica todos los instaladores juntos en **GitHub Releases** con `SHA256SUMS.txt`:

```bash
git tag -a v0.2.0 -m "Switch2NUP v0.2.0"
git push origin v0.2.0
```

---

## Roadmap y futuros formatos

Consulta [ROADMAP.md](./ROADMAP.md) para ver la lista de futuras conversiones planificadas para otras consolas y formatos de ROMs (`.nsz`/`.xcz`, `.chd`, `.rvz`, `.wua`, `.z3ds`, `.xiso`/GOD, conversión por lotes y verificación No-Intro/Redump).
