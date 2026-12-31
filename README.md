# Ombak

Pemutar Spotify desktop **native Rust murni** — UI egui di atas wgpu
(GPU), **tanpa WebView/Tauri/Electron**. Dibuat dari nol.

Tampilannya liquid glass mengikuti acuan client Spotify Rust modern:
rail ikon ramping di kiri, search pill di tengah atas, greeting +
filter pill, quick-pick chips, kartu cover besar, player bar bawah,
lirik full-area, latar gradasi mengikuti warna cover album.
Kode dan isinya tulisan sendiri; tidak memakai kode/aset aplikasi lain.
Aksen teal Arusin `#35c4b5`.

## Fitur

- Beranda: greeting, quick-pick, baru diputar, lagu teratas, playlist
- Pencarian lagu/album/playlist, pustaka (playlist + album tersimpan)
- Detail playlist & album, klik lagu buat putar
- Player bar: play/pause, next/prev, acak, ulang, seek, volume
- Lirik sinkron full-area dari [LRCLIB](https://lrclib.net)
  (Spotify API resmi tidak menyediakan lirik)
- **Discord Rich Presence**: lagu yang diputar tampil di profil Discord
- Mode demo sebelum login, biar UI-nya bisa dilihat dulu

## Login Spotify (resmi, OAuth PKCE)

1. Bikin aplikasi gratis di <https://developer.spotify.com/dashboard>
2. Di pengaturan aplikasi itu, tambahkan Redirect URI persis:
   `http://127.0.0.1:47831/callback`
3. Salin **Client ID**-nya, tempel di Ombak → ⚙ Pengaturan →
   Simpan & Login Spotify
4. Browser kebuka ke halaman login resmi Spotify, setujui, beres

Catatan jujur:

- Pemutaran berjalan lewat **Spotify Connect** di perangkatmu yang lagi
  buka Spotify (HP/PC/TV). Perintah play dari API butuh akun **Premium**
  dan perangkat aktif; akun Free tetap bisa lihat playlist/cari/lirik.
- Ombak tidak mengunduh atau membajak audio; tidak ada client secret,
  token cuma tersimpan lokal di folder data aplikasi
  (`%APPDATA%\Ombak` di Windows, `~/.config/Ombak` di Linux).

## Discord Rich Presence

1. Bikin aplikasi gratis di <https://discord.com/developers/applications>
2. Salin **Application ID**, tempel di Ombak → Pengaturan, nyalakan
   toggle Discord Rich Presence
3. (Opsional) Upload gambar bernama `ombak` di Rich Presence → Art
   Assets biar ikonnya tampil
4. Aplikasi Discord di PC harus lagi kebuka; RPC lewat IPC lokal Discord

## Jalanin / build

```bash
cargo run --release     # jalanin
cargo build --release   # binary di target/release/ombak(.exe)
```

Butuh Rust saja, tanpa Node. Exe Windows diterbitkan lewat GitHub
Actions (`.github/workflows/build.yml`): push ke `main` menghasilkan
release berisi `Ombak.exe` portable, tanpa WebView2.

## Lisensi

MIT — lihat [LICENSE](LICENSE).
