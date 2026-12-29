# Waifu Dashboard

Satu aplikasi Windows: dashboard suhu CPU/GPU, baterai, dan waktu main, plus Ruka (model 3D yang bisa diajak ngobrol) di sidebar.

## Prasyarat

| Kebutuhan | Untuk apa | Pasang | Kalau tidak ada |
|---|---|---|---|
| Windows 10/11 64-bit | semuanya | - | - |
| WebView2 Runtime | panel Ruka | sudah ada di Windows 11; Windows 10: [unduh](https://developer.microsoft.com/microsoft-edge/webview2/) | sidebar menampilkan pesan dan alamat untuk dibuka di browser |
| Claude Code (`claude.exe`) | obrolan | PowerShell: `irm https://claude.ai/install.ps1 \| iex`, lalu jalankan `claude` sekali untuk login | chat menjawab "claude tidak ditemukan" |
| VOICEVOX | suara | [voicevox.hiroshiba.jp](https://voicevox.hiroshiba.jp/), biarkan aplikasinya terbuka | teks tetap tampil, ada catatan "tanpa suara" |
| uv | mikrofon (opsional) | `winget install astral-sh.uv` (Python diunduh otomatis oleh uv) | tombol Bicara memberi tahu Whisper belum terpasang |

Pakai installer native Claude Code. Instalasi lewat npm (`claude.cmd`) tidak ditemukan oleh aplikasi.

## Pasang

1. Salin seluruh folder `dist\` ke mana saja yang bisa ditulis (misalnya `C:\Users\<kamu>\WaifuDashboard`). Isinya:
   `waifu-dashboard.exe`, `sensor-bridge.exe`, `assets\waifu.vrm`, `setup-voice.ps1`, `README.md`.
2. Opsional, untuk mikrofon (unduhan sekitar 500 MB, hasilnya di `tts\` di folder yang sama):
   `powershell -ExecutionPolicy Bypass -File setup-voice.ps1`
3. Buka `waifu-dashboard.exe`. Terima prompt admin (UAC): `sensor-bridge.exe` butuh itu untuk membaca suhu.

Catatan:
- SmartScreen bisa memperingatkan karena exe tidak ditandatangani.
- Aplikasi memakai port `127.0.0.1:7878`; jangan buka dua sekaligus.
- Sesi obrolan: `%LOCALAPPDATA%\WaifuDashboard`. Data sensor dan profil WebView2: `%LOCALAPPDATA%\PerformanceTracker`.
- Variabel lingkungan opsional: `WAIFU_MODEL` (bawaan `haiku`), `WAIFU_VOICE=mochiko`.
- `assets\waifu.vrm` dilarang disebarkan ulang oleh lisensinya. Jangan bagikan folder `dist\` ke orang lain.

## Build (dari Linux)

Butuh Rust, `cargo-xwin`, dan .NET SDK (`~/.dotnet`):

```sh
scripts/build-windows.sh
```

Di Linux, `cargo run` menampilkan Ruka di panel kanan lewat WebKitGTK (jendela berjalan di XWayland). Paket untuk compile di Fedora: `sudo dnf install gtk3-devel webkit2gtk4.1-devel`.

## Checklist tes manual di Windows

- [ ] Salin `dist\` ke folder lain (tanpa folder project), buka exe: tidak ada error DLL (`VCRUNTIME140.dll`).
- [ ] Tidak ada jendela console yang muncul atau berkedip, termasuk saat chat dan bicara.
- [ ] UAC diterima: suhu CPU dan GPU muncul. UAC ditolak: ada pesan dan tombol "Coba lagi".
- [ ] Persen baterai dan status colok benar.
- [ ] Ruka 3D tampil di sidebar, tidak terpotong, juga setelah resize, maximize, minimize, dan pada skala layar 125%/150%.
- [ ] Klik Ruka (kepala, pipi, telinga, tangan), putar dengan drag, zoom dengan scroll.
- [ ] Ketik pesan: dijawab. Tutup dan buka lagi: obrolan masih diingat.
- [ ] VOICEVOX terbuka: ada suara dan mulut bergerak. Ditutup: teks tetap tampil dengan catatan "tanpa suara".
- [ ] Setelah `setup-voice.ps1`: tombol Bicara merekam (tanpa prompt izin) dan menulis ucapanmu.
- [ ] Tanpa `claude.exe`: pesan error jelas.
- [ ] Tutup aplikasi: `sensor-bridge.exe` berhenti sendiri beberapa detik kemudian (cek Task Manager).
