# Docky

Docky adalah app macOS berupa panel mengambang yang merapikan Mac dengan satu klik: jalankan preset, app di luar preset ditutup, app preset dibuka, dan isi dock diganti.

Gratis dan open source (MIT), dibagikan di luar Mac App Store karena App Store tidak mengizinkan app mengubah dock. Dibangun dengan [Tauri 2](https://v2.tauri.app): tampilan React + TypeScript, logika sistem Rust.

> Status: **beta 0.x**. Butuh macOS 13 Ventura atau lebih baru.

## Cara kerja

Docky berjalan tanpa ikon di dock. Klik ikon Docky di menu bar untuk membuka panel di tengah layar (layar tempat kursor berada). Panel bisa diseret dari strip tab; klik dua kali strip atau pilih "Kembalikan panel ke tengah" di menu ⋯ untuk mengembalikannya ke tengah. Tombol merah di kiri atas menutup panel.

- **Tab preset** di atas, seperti folder di Chrome, memilih preset. Titik di tab menunjukkan modenya (biru Bersih total, oranye Bersih brutal, abu-abu Ganti dock saja). Tombol **+** di ujung tab membuat preset kosong atau preset dari kondisi sekarang: app yang sedang terbuka ditandai "buka otomatis", app yang hanya ada di dock ditandai tidak.
- **Rak dock** menampilkan app di preset sesuai urutannya, tanpa nama. Titik di bawah ikon = dibuka otomatis, garis = pemisah. Seret ikon (atau pemisah) ke kiri-kanan untuk mengubah urutan; klik ikon untuk menyalakan/mematikan "buka otomatis" atau menghapusnya. Kotak **+** membuka popover Tambah app: daftar app, **Tambah pemisah**, lalu kolom cari dan **Telusuri…** paling bawah, dekat tombolnya.
- **Mode** di kiri bawah:
  - *Bersih total*: tutup app di luar preset, ganti dock, lalu buka app yang ditandai "buka otomatis".
  - *Bersih brutal*: tutup **semua** app, termasuk browser dan app di preset, ganti dock, lalu buka ulang app preset dari awal tanpa jendela dan tab lama (`open -F`). Yang dibuka ulang hanya app yang "buka otomatis"-nya menyala; app dengan saklar mati tetap tertutup. Docky, Finder, app menu bar, dan daftar Pengecualian dibiarkan; app dengan pekerjaan belum disimpan tetap tidak dipaksa tutup. Browser yang diatur memulihkan tab sendiri (misalnya Chrome "Continue where you left off", atau Arc) tetap membuka tab lamanya; matikan pengaturan itu kalau ingin benar-benar bersih.
  - *Ganti dock saja*: hanya mengganti isi dock.
- **Jalankan** (kanan bawah) menjalankan preset.
- **Menu ⋯** berisi Riwayat clipboard, Pengaturan, Kembalikan preset terakhir, Dock asli, Ciutkan, Periksa update, dan Keluar. Saat Pengaturan terbuka, panel disembunyikan; panel muncul lagi saat Pengaturan ditutup.
- **Kembalikan preset terakhir** membatalkan preset terakhir: dock dipulihkan dan app yang tadi ditutup dibuka lagi. Dokumen di dalam app belum tentu ikut kembali, tergantung apakah app itu memulihkan jendelanya sendiri.
- **Dock asli** (menu ⋯ atau menu ikon menu bar) memulihkan dock seperti sebelum Docky pertama dipakai.
- **Pemisah** ditulis ke dock sebagai spasi kecil (`small-spacer-tile`), karena macOS tidak punya garis di antara app.

Contoh preset *Kerja*:

| App    | Urutan di dock | Buka otomatis |
|--------|----------------|---------------|
| Claude | 1              | Ya            |
| Figma  | 2              | Ya            |
| Slack  | 3              | Ya            |
| Notion | 4              | Tidak         |

Yang ditutup hanya app yang sama sekali tidak ada di preset. Notion dibiarkan kalau sudah terbuka, dan tidak dibuka kalau belum.

### Alur menjalankan preset

1. **Potret kondisi sekarang**: catat app yang terbuka dan isi dock, untuk Kembalikan.
2. **Tutup app di luar preset**: semua diminta tutup bersamaan dengan sopan, seperti ⌘Q. Yang dilewati: app di preset, daftar pengecualian, Finder, dan app latar belakang / menu bar.
3. **Tunggu maksimal sekitar 5 detik**: dialog "Save?" tidak dijawab dan app tidak pernah dipaksa tutup. Setelah batas waktu, Docky lanjut tanpa app itu dan menyebutnya di ringkasan.
4. **Ganti isi dock**: deretan app diganti sesuai preset dan urutannya, folder di sisi kanan (misalnya Downloads) dibiarkan, "recent apps" dimatikan, lalu Dock di-restart. Setelah restart isi dock dibaca ulang; kalau tidak sesuai, isi sebelumnya dipulihkan.
5. **Buka app "buka otomatis"**: yang sudah berjalan dilewati. Langkah ini sengaja setelah restart Dock.

Mode *Bersih brutal* menjalankan lima langkah yang sama, tapi langkah 2 menutup semua app (bukan hanya yang di luar preset) dan langkah 5 membuka ulang app dari awal. Mode *Ganti dock saja* hanya menjalankan langkah 1 dan 4.

Prinsip penanganan masalah: kalau ragu, Docky lebih baik tidak mengubah apa pun daripada merusak Mac.

| Masalah | Yang dilakukan Docky |
|---|---|
| App di preset sudah dihapus | Tampil abu-abu di editor; dilewati saat dijalankan dan disebut di ringkasan |
| Format dock tidak dikenali (misalnya macOS baru) | Batalkan ganti dock tanpa mengubah apa pun, lalu beri tahu pengguna |
| Dock tidak sesuai setelah restart | Baca ulang isi dock; kalau salah, pulihkan isi sebelumnya |
| `presets.json` rusak | Simpan sebagai `presets.broken.json`, mulai dengan daftar kosong, beri tahu pengguna |
| App gagal dibuka | Catat di ringkasan; preset tetap selesai |
| App punya pekerjaan belum disimpan atau macet | Tunggu sekitar 5 detik, lanjut tanpa app itu, sebut di ringkasan |

### Balik arah scroll

Pengaturan → **Scroll** membalik arah scroll untuk mouse tanpa mengubah trackpad, atau sebaliknya. Naik-turun dan kiri-kanan bisa dipilih terpisah. Fitur ini mati sampai dinyalakan; begitu dinyalakan, yang dibalik hanya mouse.

- "Dibalik" artinya kebalikan dari arah yang diatur di Pengaturan macOS (Natural scrolling).
- Trackpad dan Magic Mouse diatur bersama, karena macOS mengirim scroll keduanya dengan cara yang sama. Mouse dengan driver yang memperhalus scroll tetap dianggap mouse.
- Docky hanya menerima event scroll. Ketikan, klik, dan isi layar tidak pernah dibaca.

Mengubah arah scroll butuh izin dari macOS. Nama izinnya tergantung versi:

| macOS | Bagian di Privacy & Security | Cara |
|---|---|---|
| 13 sampai 26 | Accessibility | Nyalakan Docky |
| 27.0 sampai 27.2 | Device Control and Data Access | Nyalakan Docky |
| 27.3 atau lebih baru | System & App Protection Override | Klik **+**, pilih Docky, pilih **Override System Protections**, setujui kelima peringatannya |

Tanpa izin ini scroll tetap seperti biasa, dan Docky menampilkan langkahnya di Pengaturan. Sebelum mencabut izin, matikan dulu fiturnya di Docky: macOS bisa menahan input sebentar kalau izin dicabut selagi fitur aktif. Docky mengecek izin setiap setengah detik dan langsung melepas diri.

**Izin berhenti berlaku setelah update.** Build beta ditandatangani ad-hoc, jadi macOS menganggap setiap versi sebagai app berbeda. Kalau scroll tidak dibalik lagi setelah update, hapus Docky dari daftar izin dengan tombol **−** lalu tambahkan lagi, atau jalankan ini di Terminal lalu beri izin ulang:

```bash
tccutil reset Accessibility com.gandariastudio.docky
```

### Riwayat clipboard

Pengaturan → **Clipboard** menyalakan pencatatan teks dan gambar yang disalin, termasuk tangkapan layar yang disalin ke clipboard. Buka riwayat dengan **⇧⌘V** (bisa diganti atau dimatikan; selama aktif, fungsi shortcut itu di app lain tidak jalan), dari menu ⋯, atau dari menu ikon menu bar. Ketik untuk mencari, pilih dengan panah, tekan Return atau klik: isinya langsung tertempel di app yang tadi dipakai. Salinan bisa disematkan supaya tidak ikut terhapus.

- Menempel otomatis butuh izin yang sama dengan balik arah scroll (lihat tabel di atas), karena Docky mengirim ⌘V ke app itu. Tanpa izin, Return hanya menyalin dan mengembalikan fokus, tinggal tempel dengan ⌘V. Di macOS 27.3 atau lebih baru, **Choose Apps** juga cukup untuk menempel ke app yang dipilih. Seperti scroll, izinnya perlu diberikan ulang setelah update.
- ⌘V hanya dikirim kalau app sebelumnya sudah benar-benar di depan dan clipboard masih berisi yang dipilih. Kalau tidak, isinya tetap tersalin tanpa ditempel.
- Fitur ini mati sampai dinyalakan. Selama mati, clipboard tidak dibaca sama sekali.
- Isi yang ditandai rahasia, sementara, atau buatan app ([nspasteboard.org](https://nspasteboard.org)) dilewati tanpa dibaca. Pengelola kata sandi umum juga diabaikan sejak awal; daftarnya bisa diubah. macOS tidak memberi tahu app mana yang menyalin, jadi Docky memakai app yang sedang atau baru saja di depan. Kata sandi yang disalin dari app yang tidak memberi tanda dan tidak ada di daftar itu tetap tercatat.
- Riwayat hanya ada di memori dan hilang saat Docky ditutup, kecuali yang disematkan atau kalau **Simpan setelah Docky ditutup** dinyalakan. File-nya hanya bisa dibaca akunmu, tapi tidak dienkripsi.
- Maksimal 100 salinan (bisa diganti 50 sampai 500). Teks sampai 200 KB. Format teks seperti tebal dan warna tidak ikut.
- Gambar disimpan sebagai PNG dengan ukuran asli, sampai 20 MB atau 64 juta piksel per gambar, dan total 100 MB; kalau lewat, gambar paling lama yang tidak disematkan dibuang. Selama tidak disimpan ke disk, gambar ini memakai memori sebesar itu. GIF jadi gambar diam.
- Kalau yang disalin membawa teks dan gambar sekaligus (misalnya sel spreadsheet), yang dicatat teksnya, kecuali teksnya hanya alamat gambar itu. File yang disalin dari Finder tercatat namanya saja.
- macOS 15.4 atau lebih baru bisa meminta izin membaca clipboard. Atur Docky ke pilihan yang selalu mengizinkan di Privacy & Security → **Paste from Other Apps**; kalau macOS masih bertanya setiap kali, Docky berhenti mencatat supaya dialognya tidak muncul terus.

Di luar lingkup versi pertama: tab browser, desktop lain (Spaces), monitor kedua, posisi jendela, shortcut keyboard per preset, jadwal otomatis, Focus mode / Shortcuts, URL atau profil browser per preset, arah scroll per perangkat, dan file di riwayat clipboard.

## Pasang (beta)

1. Unduh `Docky_*_universal.dmg` dari [GitHub Releases](https://github.com/donnyridwan/docky/releases), buka, dan seret Docky ke Applications. Satu file untuk Mac Apple Silicon dan Intel.
2. Build beta belum dinotarisasi Apple, jadi macOS akan menolak membukanya dengan klik dua kali. Buka **System Settings → Privacy & Security**, gulir ke bawah, lalu klik **Open Anyway** untuk Docky. Atau dari Terminal:

   ```bash
   xattr -dr com.apple.quarantine /Applications/Docky.app
   ```

3. Saat pertama dibuka, Docky menyimpan cadangan dock aslimu sebelum mengubah apa pun.

### Update otomatis

Docky mengecek update saat dibuka dan setiap 6 jam. Kalau ada versi baru, update diunduh di latar belakang dan tanda tangannya diperiksa, lalu:

- muncul notifikasi macOS "Update Docky siap",
- tombol biru **Restart untuk update →** muncul di header panel, dan
- item menu ikon menu bar berubah jadi **Restart untuk update ke versi X**.

Update baru dipasang saat tombol itu ditekan, lalu Docky terbuka lagi dengan versi terbaru. Pengecekan manual ada di **Pengaturan → Umum → Periksa update**.

## Data dan privasi

Semua data ada di `~/Library/Application Support/Docky/`:

| File | Isi | Kapan ditulis |
|---|---|---|
| `presets.json` | Semua preset, dengan nomor versi format | Saat preset dibuat atau diedit |
| `settings.json` | Daftar pengecualian, batas waktu tunggu, penanda layar pengenalan, pengaturan scroll dan clipboard | Saat pengaturan diubah |
| `dockbackup.plist` | Cadangan dock asli | Sekali, saat Docky pertama dipakai; tidak pernah ditimpa |
| `lastsnapshot.json` | Potret kondisi sebelum preset terakhir | Setiap kali preset dijalankan |
| `clipboard.json` | Salinan yang disematkan, atau seluruh riwayat kalau diminta disimpan | Saat riwayat berubah; dihapus kalau kosong |
| `clipboard-images/` | Gambar dari `clipboard.json`, satu file PNG per gambar | Sama dengan `clipboard.json` |

App di preset dicatat dengan bundle ID (contoh `com.figma.Desktop`), bukan lokasi file, karena bundle ID tetap sama walaupun app dipindah atau di-update. Setiap penulisan memakai file sementara yang lalu menggantikan file lama, supaya file tidak rusak kalau Mac mati di tengah proses.

Docky tidak mengirim data ke internet. Satu-satunya koneksi adalah mengunduh `latest.json` dan paket update dari GitHub Releases.

## Memulihkan dock secara manual

Untuk jaga-jaga kalau Docky sendiri tidak bisa dibuka. Jalankan di Terminal.

**Kembali ke dock sebelum Docky dipakai** (memakai cadangan yang dibuat Docky; ukuran dan posisi dock juga ikut kembali ke saat itu):

```bash
defaults import com.apple.dock ~/Library/Application\ Support/Docky/dockbackup.plist
```

```bash
killall Dock
```

**Kembali ke dock bawaan macOS** (kalau cadangan tidak ada):

```bash
defaults delete com.apple.dock
```

```bash
killall Dock
```

Untuk menghapus Docky sepenuhnya: keluar dari Docky lewat menu ikon menu bar, hapus `Docky.app` dari Applications, lalu hapus folder data:

```bash
rm -rf ~/Library/Application\ Support/Docky
```

## Pengembangan

Kebutuhan: macOS 13+, [Rust](https://rustup.rs) stabil, Node.js 20+, dan Xcode Command Line Tools.

```bash
npm install
```

```bash
npm run tauri dev
```

Tampilan juga bisa dikembangkan di browser biasa tanpa Mac: `npm run dev` lalu buka `http://localhost:1420` (panel), `http://localhost:1420/settings.html` (Pengaturan), atau `http://localhost:1420/clipboard.html` (riwayat clipboard). Tambahkan `?izin=scroll`, `?izin=clipboard`, atau `?izin=tempel` untuk melihat keadaan izin belum ada. Di luar Tauri, `src/api.ts` memakai data contoh.

### Struktur

```
crates/docky-core/     Logika murni, dites dengan cargo test (jalan juga di Linux)
  src/plan.rs          Penentuan app yang ditutup dan dibuka, preset dari kondisi sekarang
  src/dock.rs          Pengolahan isi dock (com.apple.dock): ganti app, folder kanan utuh
  src/store.rs         PresetStore, settings, SnapshotManager, cadangan dock; tulis atomik
  src/engine.rs        Alur lima langkah, Kembalikan, Dock asli; trait AppController & DockManager
  src/scroll.rs        Balik arah scroll: sumber event (mouse/trackpad) dan sumbu yang dibalik
  src/clipboard.rs     Riwayat clipboard: aturan privasi, urutan, sematan, pencarian
  src/scanner.rs       AppScanner: app terpasang dari Info.plist
  src/fakes.rs         AppController dan DockManager palsu untuk tes
  tests/fixtures/      Contoh file dock beberapa versi macOS
src-tauri/             App Tauri
  src/lib.rs           Tauri command, ikon menu bar, jendela panel dan Pengaturan
  src/clipboard.rs     Pemantau clipboard, shortcut, dan jendela riwayat
  src/platform/        AppController (NSRunningApplication), DockManager, ikon app (NSWorkspace),
                       event tap scroll (scroll.rs), NSPasteboard (pasteboard.rs),
                       menempel ke app lain (paste.rs)
src/                   Tampilan React + TypeScript
  panel/               Panel mengambang (Figma "Docky UI" › eXPERIMENT › Panel Docky · K1)
  settings/            Jendela Pengaturan (Figma "Docky UI" › eXPERIMENT › Redesign Pengaturan, S1–S6)
  clipboard/           Jendela riwayat clipboard (belum ada di Figma, begitu juga bagian Scroll dan Clipboard)
  components/          Tab preset, rak dock, pilihan mode, popover Tambah app, menu
  assets/icons/        Ikon 16 px dari Figma
```

Alur preset menyentuh macOS hanya lewat `AppController` dan `DockManager`. Keduanya trait dengan versi palsu, jadi sebagian besar tes tidak menutup app atau mengubah dock sungguhan.

Isi dock dibaca dan ditulis lewat `defaults export` / `defaults import com.apple.dock` (isi yang sama dengan `~/Library/Preferences/com.apple.dock.plist`), supaya perubahan melewati `cfprefsd` dan tidak ditimpa cache preferensi, lalu Dock di-restart dengan `killall Dock`.

Tauri command yang dipanggil tampilan: `scan_apps`, `list_presets`, `save_preset`, `delete_preset`, `preset_from_current`, `get_settings`, `save_settings`, `run_preset`, `undo_last`, `restore_original_dock`, `app_status`, `feature_status`, `request_input_permission`, `clipboard_search`, `clipboard_can_paste`, `clipboard_use`, `clipboard_toggle_pin`, `clipboard_remove`, `clipboard_clear`, serta perintah jendela (`resize_panel`, `hide_panel`, `open_settings`, `quit_app`). Progres `run_preset` dikirim lewat event `run-progress`, satu event per langkah.

### Tes

```bash
cargo test
```

```bash
npm run typecheck
```

Tes otomatis mencakup penentuan app yang ditutup (dari daftar app berjalan, isi preset, dan pengecualian), pengolahan file dock dari beberapa versi macOS (folder di sisi kanan tetap utuh), konversi format preset lama ke baru, penanganan file rusak, seluruh alur menjalankan preset dengan versi palsu, serta aturan scroll dan riwayat clipboard. Di Mac, `cargo test --workspace` juga membalik event scroll buatan dan membaca-tulis clipboard sementara, tanpa menyentuh clipboard pengguna.

Contoh file dock di `crates/docky-core/tests/fixtures/` adalah tiruan format macOS 13, 14, dan 15. Tambahkan salinan asli dari Mac uji (`defaults export com.apple.dock dock-macosXX.plist`) setiap kali menguji versi macOS baru.

### Uji manual sebelum setiap rilis

Lakukan di akun pengguna macOS terpisah supaya dock kerja tetap aman, di macOS 13 sampai versi terbaru:

- [ ] Preset saat TextEdit punya dokumen belum disimpan
- [ ] Preset saat ada app macet
- [ ] Preset berisi app yang sudah dihapus
- [ ] Tombol "Kembalikan"
- [ ] Pilihan "Dock asli"
- [ ] Pengalaman pertama membuka Docky
- [ ] Menjalankan preset selesai dalam kurang dari 10 detik, termasuk restart Dock
- [ ] Balik arah scroll: mouse terbalik, trackpad tidak, di Finder, Safari, dan Chrome; termasuk sesudah Mac tidur
- [ ] Mencabut izin scroll saat fiturnya aktif: mouse dan keyboard tetap bisa dipakai
- [ ] Memberi izin scroll di macOS 27.3+ lewat tombol + dan Override System Protections
- [ ] Riwayat clipboard: shortcut, cari, lalu Return langsung menempel di app sebelumnya; juga di atas app layar penuh
- [ ] Tanpa izin input: Return hanya menyalin, fokus kembali, dan ⌘V manual jalan
- [ ] Tangkapan layar ke clipboard (⌃⇧⌘4) dan Salin Gambar dari Safari dan Chrome: muncul di riwayat dan bisa ditempel lagi di Figma dan Slack
- [ ] Menyalin kata sandi dari pengelola kata sandi: tidak muncul di riwayat
- [ ] Izin "Paste from Other Apps" ditolak: tidak ada dialog berulang, Pengaturan menampilkan caranya

## Rilis dan distribusi

1. **Beta 0.x** untuk lingkaran kecil, lewat GitHub Releases. Ditandatangani ad-hoc tapi belum dinotarisasi; lihat cara membukanya di atas.
2. **Rilis publik**: daftar Apple Developer, lalu tandatangani dan notarisasi app (lihat komentar di `.github/workflows/release.yml`).
3. **Update otomatis** dengan plugin updater Tauri; `latest.json` di GitHub Releases.
4. **Homebrew**, setelah ada pengguna.

### Membuat rilis baru

```bash
npm run version:set -- 0.2.0
```

Commit dan push perubahan versi, lalu jalankan rilis dengan salah satu cara:

- **Dari GitHub:** buka tab Actions → **Release** → **Run workflow** di branch yang berisi versi baru. Tag `v0.2.0` dibuat otomatis.
- **Dari terminal:** buat dan push tag yang sama.

  ```bash
  git tag v0.2.0 && git push origin v0.2.0
  ```

Workflow `release` membangun `Docky_0.2.0_universal.dmg` di runner macOS dan menerbitkan GitHub Release. App yang sudah terpasang akan menemukan versi itu lewat `https://github.com/donnyridwan/docky/releases/latest/download/latest.json`.

Syarat update otomatis:

- **Secret `TAURI_SIGNING_PRIVATE_KEY`** berisi kunci privat updater (pasangan kunci publik di `src-tauri/tauri.conf.json` → `plugins.updater.pubkey`). Tanpa secret ini rilis tetap membuat `.dmg`, tapi tanpa paket update. Kunci privat jangan pernah masuk repo; kalau hilang, buat pasangan baru dengan `npx tauri signer generate` dan ganti `pubkey`. App yang sudah terpasang dengan kunci lama perlu dipasang ulang manual sekali.
- **Repo harus publik.** App mengunduh `latest.json` tanpa login; dari repo privat GitHub menjawab 404 sehingga update tidak pernah terlihat.
- Rilis harus terbit (bukan draft atau prerelease), karena `releases/latest` melewati keduanya.

Catatan nama: "Docky" pernah dipakai untuk dock populer di Linux. Perlu dicek sebelum rilis publik.

## Lisensi

[MIT](LICENSE). Font [Archivo](https://fonts.google.com/specimen/Archivo) disertakan dengan lisensi SIL Open Font License 1.1.
