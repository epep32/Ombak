# Ombak — Liquid Glass

Pemutar musik Liquid Glass, satu file web di `www/index.html`, dibungkus dua target:

| Target | Teknologi | Hasil |
|---|---|---|
| Windows | Tauri v2 (WebView2 bawaan Windows) | `ombak.exe` portable + installer NSIS |
| Android | Capacitor (Android System WebView) | `app-debug.apk` |

## Struktur

```
www/index.html                  UI final (Liquid Glass, lirik LRCLIB, playlist lokal)
src-tauri/                      proyek Tauri v2 (judul Ombak, jendela 1280x820)
capacitor.config.json           config Capacitor (id.epep32.ombak, webDir www)
android/                        proyek Android Capacitor
.github/workflows/
  build-windows.yml             build .exe di GitHub Actions
  build-android.yml             build .apk debug di GitHub Actions
```

## Build otomatis (GitHub Actions)

1. Upload/extract zip ini ke repo GitHub baru, push ke branch `main`.
2. Buka tab **Actions** → pilih **Build Windows (.exe)** atau **Build Android (.apk)** → **Run workflow**.
3. Selesai: unduh artifact `Ombak-Windows-exe` / `Ombak-Android-apk` dari halaman run.

Catatan: Muse tidak bisa push folder `.github/workflows/` — kalau zip di-upload lewat web GitHub, workflow ikut terbawa; kalau push lewat Muse, tempel 2 file workflow manual.

## Build lokal (opsional)

```bash
npm install
npx tauri build          # Windows: src-tauri/target/release/ombak.exe
npx cap sync android     # Android, lalu buka folder android/ di Android Studio
```

## Catatan jujur

- APK hasil workflow adalah **debug/unsigned** (bisa di-install langsung, bukan buat Play Store).
- Exe portable butuh WebView2 (sudah bawaan Windows 10/11 modern); installer NSIS akan mengunduhnya kalau belum ada.
- Streaming Spotify butuh login Premium + Client ID sendiri di dalam app; lirik dari LRCLIB. Playback di dalam app lewat Web Playback SDK/Connect resmi.
- Ikon aplikasi gambar gelombang teal sederhana, ganti `src-tauri/icons/` kalau mau logo lain.
