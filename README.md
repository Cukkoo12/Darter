<p align="center">
  <img src="assets/darter-256.png" width="128" alt="Darter logo">
</p>

<h1 align="center">Darter</h1>

<p align="center">
  A fast, parallel file copy tool for Windows, written in Rust.<br>
  <a href="#english">English</a> · <a href="#türkçe">Türkçe</a>
</p>

---

## English

### Overview
Darter copies a folder tree to a destination, built to be fast on folders with thousands of small files. Scanning and copying run at the same time, destination folders are created ahead, and several workers copy files in parallel with Windows' own copy engine (`CopyFileExW`).

**Features**
- Command-line tool `darter`
- Right-click menu: **Paste with Darter**
- Copy window with progress, speed, time remaining and Cancel
- Asks on name conflicts: replace, skip or keep both
- Optional xxh3 verification, update mode, dry run and JSON output
- Installer with no admin rights needed; menu in English or Turkish

### Install
1. Download `Darter-Setup-0.5.1.exe` from [Releases](../../releases) and run it.
2. Pick what you want: PATH entry, right-click menu, Start menu shortcut.
3. Open a new terminal and run `darter --help`.

Darter installs for your user only, in `%LOCALAPPDATA%\Programs\Darter`. The installer is not signed, so SmartScreen may warn: **More info > Run anyway**. To uninstall: **Settings > Apps > Installed apps > Darter > Uninstall**.

### Usage
```
darter SOURCE DEST [options]
```
```
darter D:\Projects\game E:\Backup\game
darter D:\Photos E:\Photos --update --verify
darter D:\src D:\dst --dry-run
```

| Option | Description |
|---|---|
| `-j, --threads N` | Number of workers (default: 8 for SSD/NVMe, 1–2 for HDD) |
| `-u, --update` | Skip files whose size and modified time already match |
| `--verify` | Compare every copied file with xxh3 |
| `-n, --dry-run` | List what would be copied, write nothing |
| `--check` | Only compare SOURCE and DEST with xxh3 |
| `--json` | Print the summary as JSON |
| `-q, --quiet` | Hide the progress line |
| `--retries N` / `--wait SECS` | Extra tries for a failed file (default 2) and the wait between them (default 1 s) |
| `--paste FOLDER` | Paste what was copied in Explorer (Ctrl+C) into a folder |
| `--install-menu` / `--uninstall-menu` | Add or remove the right-click menu (current user, no admin) |
| `--menu-lang tr\|en` | Menu language (default: Windows language) |
| `--small-limit` / `--large-limit` | Size thresholds for the copy paths (defaults: 0 on Windows, 256M) |

Exit codes: `0` success, `1` some files failed (listed at the end), `2` could not start, `130` Ctrl+C. A failed file never stops the copy.

### Right-click menu
Copy files or folders in Explorer with Ctrl+C, right-click empty space in the target folder (or a folder) and pick **Paste with Darter**. A copy window opens; it closes by itself when done and lists any errors.

On Windows 11 the entry is under **Show more options**. **Hold Shift while you right-click** to open the full menu directly.

Files cut with Ctrl+X are copied too; the source is not deleted. The command-line `darter` never asks about conflicts: it overwrites, or skips unchanged files with `--update`.

### Benchmarks
Set: 100,000 files × 4 KB (409.6 MB). Machine: i5-12450H, NVMe SSD, Windows 11, warm cache.

| Tool | Runs | Median (s) | Files/s |
|---|---|---|---|
| **Darter 0.5.0** | 3 | **36.11** | **2769** |
| robocopy /MT:8 | 3 | 41.70 | 2398 |
| Darter 0.1.2 | 5 | 37.97 | 2634 |
| robocopy /MT:8 | 5 | 44.16 | 2264 |
| FastCopy (default settings) | 1 | 287.1 | 348 |
| TeraCopy (default settings) | 1 | 372.9 | 268 |

- On this setup Darter is about **14% faster** than robocopy /MT:8 (median of 3 runs).
- FastCopy and TeraCopy were run once with default settings, not tuned; don't read them as a final comparison.
- Large files, cold cache and HDDs were not measured. Results depend on hardware and antivirus settings.

Measure on your own machine with the scripts in `scripts/`:
```powershell
.\scripts\gen-testsets.ps1 -Root D:\darter-bench
.\scripts\bench.ps1 -Source D:\darter-bench\A -Target D:\bench-out
```
`bench.ps1` runs each tool 3 times (interleaved), checks every result and saves a CSV. Use `-Runs`, `-Verify`, and `-RamMapPath` (cold cache, run as admin) for more. If scripts are blocked: `Set-ExecutionPolicy -Scope Process Bypass`.

### How it works
- **Scanner:** creates destination folders ahead of time and feeds files into a bounded queue, so copying starts before the scan ends.
- **Workers:** small and mid files use `CopyFileExW`; files ≥ 256 MB use unbuffered `CopyFileExW` into a temp name and are renamed when done (Ctrl+C removes the partial file).
- **Disk detection:** fewer workers when the source or destination is an HDD.
- Long paths (over 260 characters) are supported.

### Limitations
- No ACLs or owner info; alternate data streams are only kept on files copied by the Windows engine.
- Symbolic links and junctions are counted, not followed.
- No folder timestamps, mirror mode or resume.
- Network shares (SMB) are not tested.

Darter does not change Windows Defender settings.

### Build
```
cargo build --release
cargo test
```
Cross-compile from Linux: `rustup target add x86_64-pc-windows-gnu`, install mingw-w64, then `cargo build --release --target x86_64-pc-windows-gnu`.

Installer (needs NSIS): `./installer/build-installer.sh`, or on Windows `makensis -DVERSION=0.5.1 installer\darter.nsi`.

### License
[MIT](LICENSE)

---

## Türkçe

### Genel bakış
Darter bir klasör ağacını hedefe kopyalar; binlerce küçük dosyalı klasörlerde hızlı olmak için yapıldı. Tarama ve kopya aynı anda yürür, hedef klasörler önceden açılır ve dosyalar Windows'un kendi kopya motoruyla (`CopyFileExW`) birden çok işçi tarafından paralel kopyalanır.

**Özellikler**
- Komut satırı aracı `darter`
- Sağ tık menüsü: **Darter ile yapıştır**
- İlerleme, hız, kalan süre ve İptal düğmesi olan kopyalama penceresi
- Aynı adlı dosyada sorar: değiştir, atla ya da ikisini de tut
- İsteğe bağlı xxh3 doğrulama, güncelleme modu, deneme çalıştırması ve JSON çıktısı
- Yönetici izni istemeyen kurulum; menü Türkçe veya İngilizce

### Kurulum
1. [Releases](../../releases) sayfasından `Darter-Setup-0.5.1.exe`'yi indirip çalıştırın.
2. İstediklerinizi seçin: PATH, sağ tık menüsü, Başlat menüsü kısayolu.
3. Yeni bir terminal açıp `darter --help` yazın.

Darter yalnızca sizin kullanıcınıza, `%LOCALAPPDATA%\Programs\Darter` klasörüne kurulur. Kurulum dosyası imzasız olduğu için SmartScreen uyarabilir: **Ek bilgi > Yine de çalıştır**. Kaldırmak için: **Ayarlar > Uygulamalar > Yüklü uygulamalar > Darter > Kaldır**.

### Kullanım
```
darter KAYNAK HEDEF [seçenekler]
```
Seçeneklerin tam listesi için yukarıdaki İngilizce tabloya bakın veya `darter --help` yazın. Sık kullanılanlar: `--update` (aynı olanları atla), `--verify` (xxh3 ile doğrula), `--dry-run` (yazmadan listele), `-j N` (işçi sayısı).

Çıkış kodları: `0` başarılı, `1` bazı dosyalarda hata (liste sonda), `2` başlatılamadı, `130` Ctrl+C. Hatalı bir dosya kopyayı durdurmaz.

### Sağ tık menüsü
Explorer'da dosya ya da klasörleri Ctrl+C ile kopyalayın, hedef klasörde boş bir yere (ya da bir klasörün üstüne) sağ tıklayıp **Darter ile yapıştır**'ı seçin. Kopyalama penceresi açılır; bitince kendiliğinden kapanır, hata varsa listeler.

Windows 11'de giriş **Daha fazla seçenek göster** altındadır. **Shift'e basılı tutup sağ tıklarsanız** tam menü doğrudan açılır.

### Ölçümler
Set: 100.000 dosya × 4 KB (409,6 MB). Makine: i5-12450H, NVMe SSD, Windows 11, sıcak önbellek. Tablo yukarıdaki İngilizce bölümde.

- Bu kurulumda Darter, robocopy /MT:8'den yaklaşık **%14 hızlı** (3 çalıştırma medyanı: 36,11 sn ve 41,70 sn).
- FastCopy (287,1 sn) ve TeraCopy (372,9 sn) varsayılan ayarlarla birer kez ölçüldü; kesin karşılaştırma sayılmamalı.
- Büyük dosyalar, soğuk önbellek ve HDD ölçülmedi. Sonuçlar donanıma ve antivirüs ayarlarına göre değişir; `scripts/bench.ps1` ile kendi makinenizde ölçebilirsiniz.

### Sınırlar
- ACL ve sahip bilgisi taşınmaz; sembolik bağlantılar izlenmez, sadece sayılır.
- Klasör zaman damgaları, ayna modu ve kaldığı yerden devam yok.
- Ağ paylaşımları (SMB) test edilmedi.

### Lisans
[MIT](LICENSE)
