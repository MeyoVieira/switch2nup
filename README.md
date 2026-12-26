# Switch2NUP

Aplicación de escritorio moderna (Rust + Tauri v2) para convertir juegos de Nintendo Switch 1 (`.nsp` y `.xci`) al formato contenedor **`.nup`** (`a55uka/nup` v1), combinando **Juego Base + Updates (con parches BKTR) + DLCs** en un único archivo verificado.

## Características

- **Soporte `.nsp` y `.xci`**: extrae particiones `PFS0` (NSP) y `secure` (XCI) mediante `nstool` empaquetado como sidecar.
- **Unificación Base + Update + DLC**: combina juego base, una o varias actualizaciones (aplicando parches BKTR con `--basenca`) y múltiples DLCs en un solo `.nup`.
- **Clasificación automática**: arrastra y suelta varios archivos juntos y la app detecta automáticamente Base, Update y DLC leyendo sus metadatos CNMT/NACP.
- **Empaquetador `.nup` v1 nativo en Rust**:
  - Compatible con `SPEC.md` v1 (`a55uka/nup`).
  - Compresión por archivo con **Zstandard** (fallback automático a `raw` si no ahorra tamaño).
  - **Deduplicación por SHA-256** entre Base y Updates para evitar duplicar archivos idénticos.
  - Incluye metadatos TLV (NPDM, NACP, título, publisher, versión, iconos y Build ID).
  - **Verificador integrado** (TOC SHA-256 + verificación completa de contenidos).
- **Portable en Linux**: distribuido como **`.AppImage` (`x86_64`)** listo para descargar desde **GitHub Releases**.

---

## Descarga y uso en Linux (AppImage)

1. Descarga el archivo `Switch2NUP_*.AppImage` desde **[GitHub Releases](https://github.com/MeyoVieira/switch2nup/releases)**.
2. Dale permisos de ejecución y ábrelo:

```bash
chmod +x Switch2NUP_*.AppImage
./Switch2NUP_*.AppImage
```

> **Consejos para Linux PC (`x86_64` / AMD & Intel):**
> - Si tu distro (ej. Ubuntu 22.04/24.04) no trae FUSE 2 por defecto, instala `libfuse2` (`sudo apt install libfuse2t64` o `libfuse2`) o ejecuta `./Switch2NUP_*.AppImage --appimage-extract-and-run`.
> - Si usas GPU NVIDIA con Wayland y la ventana aparece en blanco, ejecuta: `WEBKIT_DISABLE_DMABUF_RENDERER=1 ./Switch2NUP_*.AppImage`.

3. En la barra superior, selecciona tu archivo **`prod.keys`** (extraído legalmente de tu propia consola; si ya lo tienes en `~/.switch/prod.keys`, la app lo detecta automáticamente).
4. Arrastra tu archivo **`.nsp`** o **`.xci`** base (y opcionalmente tus **Updates** y **DLCs**).
5. Haz clic en **Convertir a .nup**.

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

# 3. Ejecutar pruebas unitarias en Rust (packer/verifier NUP + parsers CNMT/NACP/Ticket)
cargo test --manifest-path src-tauri/Cargo.toml

# 4. Iniciar la app en modo desarrollo
npm run tauri dev

# 5. Compilar .AppImage en Linux x86_64
npx tauri build --bundles appimage
```

---

## Publicar un nuevo Release en GitHub

Al subir un tag con formato `v*` (por ejemplo `v0.1.0`), GitHub Actions compilará automáticamente el `.AppImage` en Ubuntu 22.04 y lo publicará en **GitHub Releases** junto con `SHA256SUMS.txt`:

```bash
git tag v0.1.0
git push origin v0.1.0
```
