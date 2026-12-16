# Darter

Windows için hızlı, paralel dosya kopyalama aracı. Rust ile yazıldı.
A fast, parallel file copy tool for Windows, written in Rust.

[Türkçe](#türkçe) · [English](#english)

---

## Türkçe

### Ne yapar
Darter bir klasör ağacını (alt klasörler dahil) hedefe kopyalar. Asıl hedef binlerce küçük dosyada robocopy'den hızlı olmak: tarama ve kopya aynı anda yürür, hedef klasörler önceden açılır ve dosyalar Windows'un kendi kopya motoruyla (`CopyFileExW`) birden çok işçi tarafından paralel kopyalanır.

Durum: **v0.5.1.** Kurulum programı, logo, sağ tık menüsü, Windows'takine benzer bir kopyalama penceresi ve aynı adlı dosyalar için soran pencereyle gelir.

### Kurulum
1. `Darter-Setup-0.5.1.exe`'yi çalıştırın. Yönetici izni istemez; Darter yalnızca sizin kullanıcınıza, `%LOCALAPPDATA%\Programs\Darter` klasörüne kurulur.
2. Kurulumda seçebileceğiniz parçalar: komut satırına ekleme (PATH), sağ tık menüsü (**Darter ile yapıştır**) ve Başlat menüsü kısayolu.
3. Kurulumdan sonra yeni bir terminal açıp `darter --help` yazın.

Kurulum dosyası imzasız olduğu için Windows SmartScreen uyarı verebilir: **Ek bilgi > Yine de çalıştır**.

Kaldırmak için: **Ayarlar > Uygulamalar > Yüklü uygulamalar > Darter > Kaldır**. Kaldırıcı dosyaları, PATH girişini, sağ tık menüsünü ve kısayolu siler.

Kurulum istemiyorsanız `darter.exe`'yi istediğiniz klasöre koyup doğrudan da kullanabilirsiniz.

### Kullanım
```
darter KAYNAK HEDEF [seçenekler]
```
```
darter D:\Projeler\oyun E:\Yedek\oyun
darter D:\Fotograflar E:\Fotograflar --update --verify
darter C:\kod\app\node_modules D:\kopya -j 32
darter D:\kaynak D:\hedef --dry-run
darter D:\kaynak D:\hedef --check
```

| Seçenek | Ne yapar |
|---|---|
| `-j, --threads N` | İşçi sayısı. Verilmezse diske göre seçilir: SSD/NVMe için 8, HDD için 1–2 |
| `-u, --update` | Hedefte boyutu ve değiştirilme zamanı aynı olan dosyaları atlar |
| `--verify` | Kopyadan sonra her dosyayı xxh3 ile karşılaştırır |
| `-n, --dry-run` | Hiçbir şey yazmadan kopyalanacak dosyaları listeler |
| `--check` | Sadece KAYNAK ve HEDEF'i xxh3 ile karşılaştırır, yazmaz |
| `--json` | Özeti JSON olarak basar (betikler için) |
| `-q, --quiet` | İlerleme satırını gizler |
| `--retries N` | Hatalı dosya için ek deneme sayısı (varsayılan 2, yani en fazla 3 deneme) |
| `--wait SN` | Denemeler arası bekleme (varsayılan 1 sn) |
| `--small-limit` | Bu boyuta kadar tek okuma + tek yazma yolu (Windows'ta varsayılan 0, yani kapalı) |
| `--paste KLASÖR` | Explorer'da Ctrl+C ile kopyalananları bu klasöre yapıştırır |
| `--install-menu` | Sağ tık menüsüne "Darter ile yapıştır" ekler (sadece bu kullanıcı, yönetici gerekmez) |
| `--menu-lang tr\|en` | Menünün dili; verilmezse Windows dili (Türkçe Windows'ta Türkçe, diğerlerinde İngilizce) |
| `--uninstall-menu` | Sağ tık menüsü girişlerini kaldırır |
| `--large-limit` | Bu boyuttan itibaren önbelleksiz yol (varsayılan 256M) |

Çıkış kodları: `0` başarılı, `1` bazı dosyalarda hata (liste sonda), `2` başlatılamadı, `130` Ctrl+C.

Hata olunca kopya durmaz; hatalı dosyalar sonda listelenir (`--json` ile tam liste).

### Sağ tık menüsü
Kurulum programı menüyü kendisi ekler. Kurulum olmadan: `darter.exe`'yi kalıcı bir klasöre koyup bir kez `darter --install-menu` çalıştırın. Sonra Explorer'da dosya ya da klasörleri Ctrl+C ile kopyalayın, hedef klasörde boş bir yere (ya da bir klasörün üstüne) sağ tıklayıp **Darter ile yapıştır**'ı seçin (klasörün üstünde: **Darter ile bu klasöre yapıştır**). Kurulum programı menüyü kurulumda seçtiğiniz dilde ekler; kurulumu tekrar çalıştırmak menüyü yeniler. Windows 11'de bu giriş "Daha fazla seçenek göster" altındadır. exe'yi taşırsanız komutu tekrar çalıştırın; kaldırmak için `darter --uninstall-menu`. Ctrl+X ile kesilenler de kopyalanır, kaynak silinmez.

Menüden yapıştırınca konsol yerine bir kopyalama penceresi açılır (`darterw.exe`): yüzde, ilerleme çubuğu, hız, o anki dosya, kalan süre ve kalan öğeler, bir de **İptal** düğmesi. Kısa kopyalarda pencere hiç görünmez. Her şey kopyalanınca pencere kendiliğinden kapanır; hata olursa hataların listesini gösterir. Hedefte aynı adlı bir dosya varsa sorar: **değiştir**, **atla** ya da **ikisini de tut** (yenisi "ad (2).uzantı" olarak kaydedilir). "Bundan sonrakilerde de bunu yap" kutusuyla tek seferde karar verebilirsiniz. Komut satırındaki `darter` sormaz, üzerine yazar (`--update` ile aynı olanları atlar).

Windows 11'de menünün ilk sayfasında ("Daha fazla seçenek göster"e basmadan) görünmek için uygulamanın sertifikayla imzalı bir paket olması gerekir; bu sürümde yok. **Shift tuşuna basılı tutup sağ tıklarsanız** tam menü doğrudan açılır ve **Darter ile yapıştır** orada görünür.

### Nasıl çalışır
- **Tarayıcı** kaynağı okurken hedef klasörleri önceden açar ve dosyaları sınırlı bir kuyruğa atar; kopya, tarama bitmeden başlar.
- **Kopya işçileri** dosyayı boyutuna göre üç yoldan birinden kopyalar:
  - Küçük (`--small-limit` altı): tek okuma, tek yazma. Windows'ta varsayılan olarak kapalı; ölçümde aynı işi Windows motoru çok daha hızlı yaptı.
  - Orta: Windows'un kendi kopya motoru (`CopyFileExW`).
  - Büyük (≥ 256 MB): önbelleksiz `CopyFileExW`, geçici adla yazılır ve bitince yeniden adlandırılır. Ctrl+C'de yarım kalan dosya silinir.
- **Disk algılama**: kaynak ya da hedef HDD ise işçi sayısı düşürülür.
- Uzun yollar (260 karakterden uzun) desteklenir.

### Bu sürümde olmayanlar
- ACL, sahip bilgisi; küçük dosyalarda alternatif veri akışları (ADS). Orta ve büyük dosyalarda Windows motoru ADS'yi taşır.
- Sembolik bağlantılar ve junction'lar izlenmez, sadece sayılır.
- Klasör zaman damgaları, ayna modu (hedefte fazla olanı silme), kaldığı yerden devam.
- Ağ paylaşımları (SMB) test edilmedi.

Darter Windows Defender ayarlarına dokunmaz. İsterseniz Microsoft'un Dev Drive performans modu kopya hızını artırabilir; bu sizin kararınız.

### Benchmark
`scripts` klasöründe iki PowerShell betiği var:

```powershell
# Test setlerini üret (A: 100.000 x 4 KB, C: 1.000 x 1 MB; D ve E isteğe bağlı)
.\scripts\gen-testsets.ps1 -Root D:\darter-bench
.\scripts\gen-testsets.ps1 -Root D:\darter-bench -Sets D,E
.\scripts\gen-testsets.ps1 -Root D:\darter-bench -Sets B -SetB C:\kod\app\node_modules

# Aynı kaynağı Explorer, robocopy, FastCopy, TeraCopy (kuruluysa) ve Darter ile 3'er kez kopyala
.\scripts\bench.ps1 -Source D:\darter-bench\A -Target D:\bench-out
.\scripts\bench.ps1 -Source D:\darter-bench\A -Target E:\bench-out -Runs 5 -Verify
```
`bench.ps1` her çalıştırmadan önce hedefi siler, araçları sırayla dönüşümlü çalıştırır, her sonucu dosya sayısı ve bayt ile (`-Verify` ile içerikle de) kontrol eder ve tabloyu CSV olarak kaydeder. `-Target` olarak yeni bir klasör verin; betik başka bir dolu klasörü silmeyi reddeder. Soğuk önbellek ölçümü için `-RamMapPath` ile Sysinternals RAMMap verin (yönetici olarak çalıştırın).

Script çalışmazsa: `Set-ExecutionPolicy -Scope Process Bypass`

#### Sonuçlar
Ölçüm koşulları: i5-12450H, NVMe SSD, Windows 11, sıcak önbellek. Set A: 100.000 dosya x 4 KB (409,6 MB).

| Araç | Çalıştırma | Medyan (sn) | Dosya/s |
|---|---|---|---|
| Darter 0.5.0 | 3 | 36,11 | 2769 |
| robocopy /MT:8 | 3 | 41,70 | 2398 |
| Darter 0.1.2 | 5 | 37,97 | 2634 |
| robocopy /MT:8 | 5 | 44,16 | 2264 |
| FastCopy (varsayılan ayarlar) | 1 | 287,1 | 348 |
| TeraCopy (varsayılan ayarlar) | 1 | 372,9 | 268 |

Bu kurulumda Darter, robocopy /MT:8'den yaklaşık %14 hızlı (3 çalıştırma medyanı). FastCopy ve TeraCopy satırları tek çalıştırmadır; ayarları iyileştirilmedi, bu yüzden kesin karşılaştırma sayılmamalı. Büyük dosyalar, soğuk önbellek ve HDD ölçülmedi. Sonuçlar donanıma ve antivirüs ayarlarına göre değişir; kendi makinenizde `bench.ps1` ile ölçebilirsiniz.

### Derleme
```
cargo build --release
cargo test
```
Linux'tan Windows exe'si: `rustup target add x86_64-pc-windows-gnu`, mingw-w64 kur, sonra `cargo build --release --target x86_64-pc-windows-gnu`. Logo ve sürüm bilgisi derlemede exe'ye gömülür (`assets/darter.ico`).

Kurulum programı (NSIS gerekir): `./installer/build-installer.sh` → `installer/Darter-Setup-<sürüm>.exe`. Windows'ta: `makensis -DVERSION=0.5.1 installer\darter.nsi`.

---

## English

### What it does
Darter copies a folder tree (with subfolders) to a destination. The main goal is to beat robocopy on many small files: scanning and copying run at the same time, destination folders are created ahead, and several workers copy files in parallel with Windows' own copy engine (`CopyFileExW`).

Status: **v0.5.1.** Comes with an installer, an icon, the right-click menu, a copy window like the one in Windows and a question when a file name is taken.

### Install
1. Run `Darter-Setup-0.5.1.exe`. It needs no admin rights; Darter is installed for your user only, in `%LOCALAPPDATA%\Programs\Darter`.
2. Parts you can pick during setup: add to the command line (PATH), the right-click menu (**Paste with Darter**) and a Start menu shortcut.
3. After setup, open a new terminal and type `darter --help`.

The installer is not signed, so Windows SmartScreen may warn: **More info > Run anyway**.

To remove it: **Settings > Apps > Installed apps > Darter > Uninstall**. The uninstaller removes the files, the PATH entry, the right-click menu and the shortcut.

If you don't want an installer, you can also put `darter.exe` in any folder and run it directly.

### Usage
```
darter SOURCE DEST [options]
```
```
darter D:\Projects\game E:\Backup\game
darter D:\Photos E:\Photos --update --verify
darter C:\code\app\node_modules D:\copy -j 32
darter D:\src D:\dst --dry-run
darter D:\src D:\dst --check
```

| Option | What it does |
|---|---|
| `-j, --threads N` | Number of workers. Default is picked from the disk: 8 for SSD/NVMe, 1–2 for HDD |
| `-u, --update` | Skip files whose size and modified time already match |
| `--verify` | After copying, compare every file with xxh3 |
| `-n, --dry-run` | List what would be copied, write nothing |
| `--check` | Only compare SOURCE and DEST with xxh3, write nothing |
| `--json` | Print the summary as JSON (for scripts) |
| `-q, --quiet` | Hide the progress line |
| `--retries N` | Extra tries for a failed file (default 2, so at most 3 tries) |
| `--wait SECS` | Wait between tries (default 1 s) |
| `--small-limit` | Files up to this size use one read + one write (default 0 = off on Windows) |
| `--paste FOLDER` | Paste what was copied in Explorer (Ctrl+C) into this folder |
| `--install-menu` | Add "Paste with Darter" to the right-click menu (current user, no admin) |
| `--menu-lang tr\|en` | Menu language; without it, the Windows language (Turkish on Turkish Windows, else English) |
| `--uninstall-menu` | Remove the right-click menu entries |
| `--large-limit` | Files from this size use the unbuffered path (default 256M) |

Exit codes: `0` success, `1` some files failed (listed at the end), `2` could not start, `130` Ctrl+C.

A failed file does not stop the copy; failures are listed at the end (full list with `--json`).

### Right-click menu
The installer adds the menu for you. Without the installer: put `darter.exe` in a folder where it will stay and run `darter --install-menu` once. Then copy files or folders in Explorer with Ctrl+C, right-click empty space in the target folder (or a folder) and pick **Paste with Darter**. The installer adds the menu in the language you pick for setup; running setup again refreshes it. On Windows 11 it is under "Show more options". If you move the exe, run the command again; to remove it, `darter --uninstall-menu`. Files cut with Ctrl+X are copied too; the source is not deleted.

Pasting from the menu opens a copy window instead of a console (`darterw.exe`): percentage, progress bar, speed, the current file, time and items remaining, and a **Cancel** button. Short copies finish without showing it. When everything is copied the window closes by itself; if anything failed it lists the errors. If a file with the same name is already there, it asks: **replace**, **skip** or **keep both** (the new one is saved as "name (2).ext"). Tick "do this for the rest" to decide once. The command-line `darter` does not ask; it overwrites (`--update` skips unchanged files).

To show up on the first page of the Windows 11 menu (without "Show more options") the app has to be a package signed with a certificate; this version is not. **Hold Shift while you right-click** to open the full menu directly, with **Paste with Darter** in it.

### How it works
- The **scanner** creates destination folders ahead of time and pushes files into a bounded queue, so copying starts before the scan ends.
- **Copy workers** pick one of three paths by size:
  - Small (under `--small-limit`): one read, one write. Off by default on Windows; in measurements the Windows engine did the same work much faster.
  - Mid: Windows' own copy engine (`CopyFileExW`).
  - Large (≥ 256 MB): unbuffered `CopyFileExW` into a temp name, renamed when done. Ctrl+C removes the half-copied file.
- **Disk detection**: fewer workers when the source or destination is an HDD.
- Long paths (over 260 characters) are supported.

### Not in this version
- ACLs, owner; alternate data streams (ADS) on small files. On mid and large files the Windows engine copies ADS.
- Symbolic links and junctions are not followed, only counted.
- Folder timestamps, mirror mode (deleting extra files in the destination), resume.
- Network shares (SMB) are not tested.

Darter does not touch Windows Defender settings. Microsoft's Dev Drive performance mode can make copies faster; that choice is yours.

### Benchmark
Two PowerShell scripts are in `scripts`:

```powershell
# Make test sets (A: 100,000 x 4 KB, C: 1,000 x 1 MB; D and E optional)
.\scripts\gen-testsets.ps1 -Root D:\darter-bench
.\scripts\gen-testsets.ps1 -Root D:\darter-bench -Sets D,E
.\scripts\gen-testsets.ps1 -Root D:\darter-bench -Sets B -SetB C:\code\app\node_modules

# Copy the same source with Explorer, robocopy, FastCopy, TeraCopy (if installed) and Darter, 3 times each
.\scripts\bench.ps1 -Source D:\darter-bench\A -Target D:\bench-out
.\scripts\bench.ps1 -Source D:\darter-bench\A -Target E:\bench-out -Runs 5 -Verify
```
`bench.ps1` deletes the target before every run, interleaves the tools, checks every result by file count and bytes (and content with `-Verify`), and saves the table as CSV. Give a new folder as `-Target`; the script refuses to delete any other non-empty folder. For cold-cache runs pass Sysinternals RAMMap with `-RamMapPath` (run as administrator).

If scripts are blocked: `Set-ExecutionPolicy -Scope Process Bypass`

#### Results
Conditions: i5-12450H, NVMe SSD, Windows 11, warm cache. Set A: 100,000 files x 4 KB (409.6 MB).

| Tool | Runs | Median (s) | Files/s |
|---|---|---|---|
| Darter 0.5.0 | 3 | 36.11 | 2769 |
| robocopy /MT:8 | 3 | 41.70 | 2398 |
| Darter 0.1.2 | 5 | 37.97 | 2634 |
| robocopy /MT:8 | 5 | 44.16 | 2264 |
| FastCopy (default settings) | 1 | 287.1 | 348 |
| TeraCopy (default settings) | 1 | 372.9 | 268 |

On this setup Darter is about 14% faster than robocopy /MT:8 (median of 3 runs). The FastCopy and TeraCopy rows are single runs with default settings, not tuned, so don't read them as a final comparison. Large files, cold cache and HDDs were not measured. Results depend on hardware and antivirus settings; you can measure on your own machine with `bench.ps1`.

### Build
```
cargo build --release
cargo test
```
Windows exe from Linux: `rustup target add x86_64-pc-windows-gnu`, install mingw-w64, then `cargo build --release --target x86_64-pc-windows-gnu`. The icon and version details are embedded at build time (`assets/darter.ico`).

Installer (needs NSIS): `./installer/build-installer.sh` → `installer/Darter-Setup-<version>.exe`. On Windows: `makensis -DVERSION=0.5.1 installer\darter.nsi`.

## Lisans / License
MIT
