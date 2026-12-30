# Friday Night Funkin' (V-Slice) Android Hybrid Bootstrap + BYOA Asset Loader

Kerangka port Android untuk **Friday Night Funkin' (V-Slice)** dengan arsitektur hybrid:
- **Wrapper**: Kotlin / Android Native (`GLSurfaceView` OpenGL ES 3.0)
- **Core Engine**: Rust (`fnf_core`) dikompilasi dengan `cargo-ndk` ke `arm64-v8a` & `armeabi-v7a`

## Lokasi Aset BYOA (Bring Your Own Assets)
Salin folder aset resmi Friday Night Funkin' (V-Slice) ke:
```
Android/data/com.funkin.vslice/files/assets/
```
Jika folder belum ada, aplikasi **tidak crash** dan mencatat log error di logcat tag `fnf_assets`:
`Folder aset BYOA tidak ditemukan: ...`

## Modul `rust-core/src/asset_loader.rs`
- **Scan folder BYOA** (`AssetLoader::scan()`): menghitung file `.json`, `.xml`, `.png` tanpa decode penuh ke RAM.
- **Parser JSON** (`serde_json`):
  - `load_song_chart()` → `SongChart` (difficulty notes `t`/`d`/`l`/`k`, events, scroll speed).
  - `load_character()` → `CharacterData` (assetPath, scale, flipX, offsets, animasi).
  - `load_stage()` → `StageData` (cameraZoom, props, posisi, zIndex, scroll).
- **Parser XML Sparrow Atlas** (`quick-xml`):
  - `load_sparrow_atlas()` → `SparrowAtlas` (`imagePath` & daftar `SubTexture` dengan `x`, `y`, `width`, `height`, `frameX`, `frameY`, `frameWidth`, `frameHeight`, `rotated`).
- **Loader Tekstur `.png` ke OpenGL ES 3.0** (`load_png_texture_gl()`):
  - Decode streaming per baris (`png::Decoder::next_row()`), tanpa memuat seluruh buffer RGBA uncompressed sekaligus di RAM.
  - Upload VRAM bertahap per band 64 baris dengan `glTexSubImage2D`.
  - Default batas resolusi `max_dimension = 1536 px` + format hemat `RGBA4444` (50% lebih ringan dari `RGBA8888`, ramah GPU PowerVR GE8320 di RAM 4 GB).

## Mengganti Ikon Resmi FNF
Timpa PNG placeholder di `app/src/main/res/mipmap-*/`:
- `mipmap-mdpi/`: `48x48 px`
- `mipmap-hdpi/`: `72x72 px`
- `mipmap-xhdpi/`: `96x96 px`
- `mipmap-xxhdpi/`: `144x144 px`
- `mipmap-xxxhdpi/`: `192x192 px`

## Build APK Debug via GitHub Actions
Push ke branch `main`/`master` atau jalankan manual di tab **Actions** → **Build FNF V-Slice Debug APK** → unduh artifact `fnf-vslice-debug-apk`.
