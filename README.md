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
1. Download `Darter-Setup-0.8.1.exe` from [Releases](../../releases) and run it.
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
| `-j, --threads N` | Number of workers (default: 16 for SSD/NVMe, 1–2 for HDD) |
| `-u, --update` | Skip files whose size and modified time already match |
| `--verify` | Compare every copied file with xxh3 |
| `-n, --dry-run` | List what would be copied, write nothing |
| `--check` | Only compare SOURCE and DEST with xxh3 |
| `--json` | Print the summary as JSON |
| `-q, --quiet` | Hide the progress line |
| `--retries N` / `--wait SECS` | Extra tries for a failed file (default 2) and the wait between them (default 1 s) |
| `--links skip\|follow\|copy` | Symbolic links and junctions: `skip` counts them (default), `follow` copies what they point to (loops are cut), `copy` makes the same link in the destination (needs Developer Mode or administrator rights; junctions are made as folder links) |
| `--mirror` | After copying, delete files and folders in DEST that are not in SOURCE. Nothing is deleted if the source could not be listed completely or is empty. With `--dry-run` it only lists them (`delete: ...`) |
| `--acl` | Also copy permissions (ACL) and, when Windows allows it, owner and group |
| `--resume` | Keep a half-copied large file (Darter's engine) when a copy stops, and go on from there next time if the source is unchanged |
| `--shutdown` | Turn the PC off when everything was copied without errors. It counts down 60 seconds first; Ctrl+C cancels |
| `--paste FOLDER` | Paste what was copied in Explorer (Ctrl+C) into a folder |
| `--install-menu` / `--uninstall-menu` | Add or remove the right-click menu (current user, no admin) |
| `--menu-lang tr\|en` | Menu language (default: Windows language) |
| `--small-limit` / `--large-limit` | Size thresholds for the copy paths (defaults: 0 on Windows, 256M) |
| `--large-engine auto\|darter\|system` | Engine for large files (default `auto`: Darter's own where it can, else Windows') |
| `--large-block SIZE` | Block size for Darter's large-file engine, like `16M` (default: picked from the disks) |
| `--large-parallel auto\|on\|off` | Several large files at the same time: auto = yes on SSDs, no on HDDs (small files always go in parallel) |
| `--large-read auto\|cached\|direct` | How large files are read (default `auto`: through the Windows cache when both sides are on one disk, past it otherwise) |

Exit codes: `0` success, `1` some files failed (listed at the end), `2` could not start, `130` Ctrl+C. A failed file never stops the copy.

### New in this version
Folder timestamps are now copied; added `--links`, `--mirror`, `--acl` and `--resume` (see the table above).

### Right-click menu
Copy files or folders in Explorer with Ctrl+C, right-click empty space in the target folder (or a folder, a drive in This PC such as a USB stick, or a phone folder) and pick **Paste with Darter** (on a folder: **Paste into this folder with Darter**). A copy window opens; it closes by itself when done. When a file or folder cannot be copied, it asks: try again, skip it, or cancel (0.6.3). If it needs administrator permission, you can continue as administrator: Darter opens again with permission and copies what is left, skipping what is already there.

Tick **Shut down the PC when done** in the copy window for a long copy. When everything has been copied, a 60-second countdown starts, which you can cancel. The PC stays on when the copy was cancelled, when something could not be copied, or while a question is waiting for your answer (files you choose to skip do not count as errors). It also waits for other Darter copies that are still going on. Programs are not closed by force, so one with unsaved work can hold up the shutdown.

On Windows 11 the entry is under **Show more options**. **Hold Shift while you right-click** to open the full menu directly.

**Phones (0.6.4):** to paste onto an Android phone connected by USB (set to File transfer), right-click a folder on the phone, its storage (e.g. Internal storage), or the open folder in Explorer's left pane, and pick **Paste into this folder with Darter**. Windows does not show the menu on empty space inside a phone folder. Darter copies over MTP itself; in a test with 246 files (295 MB) it took 12.6 s, Explorer 58.1 s. When a file with the same name is already on the phone, it asks: replace, skip, or keep both. On replace, the new file is uploaded completely before the old one is deleted.

The other way works too: select files or folders in a phone folder, press Ctrl+C, then on the PC right-click empty space inside a folder and pick **Paste with Darter** (or right-click the folder or drive itself and pick **Paste into this folder with Darter**). Darter pulls them from the phone, keeps the phone's file dates, and asks the same replace, skip or keep both question when a file is already there.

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
- Large files, cold cache and HDDs are not in this table yet. Results depend on hardware and antivirus settings.
- A single large file can't go faster than the slower disk: once an SSD's fast write cache is full, its write speed drops a lot, for every tool.

Measure on your own machine with the scripts in `scripts/`:
```powershell
.\scripts\gen-testsets.ps1 -Root D:\darter-bench
.\scripts\bench.ps1 -Source D:\darter-bench\A -Target D:\bench-out
```
Large files, same disk and to a second disk, in one command (about 19 GB on the first disk, 10 GB on the second):
```powershell
.\scripts\large-bench.ps1 -Disk1 C: -Disk2 D:
```
To compare two builds or two settings of Darter, use `scripts/ab.ps1`: it runs every config once per round, alternating, for 7-10 rounds, and prints the median and minimum. On a machine with an active antivirus and an SSD write cache the same setting can swing from 4 s to 17 s between runs, so only trust a difference that shows in the median over many rounds and again when you repeat it.
```powershell
.\scripts\ab.ps1 -Tree D:\bench\A -Out E:\bench-out -Rounds 9 -Configs @('old|C:\old\darter.exe|', 'new|C:\new\darter.exe|', 'new j16|C:\new\darter.exe|-j 16')
```
`bench.ps1` runs each tool 3 times (interleaved), checks every result and saves a CSV. `-PauseSeconds` waits before each run so an SSD can empty its write cache. Use `-Runs`, `-Verify`, and `-RamMapPath` (cold cache, run as admin) for more. If scripts are blocked: `Set-ExecutionPolicy -Scope Process Bypass`.

### How it works
- **Scanner:** creates destination folders ahead of time and feeds files into a bounded queue, so copying starts before the scan ends.
- **Workers:** small and mid files use `CopyFileExW`. Files ≥ 256 MB go to a temp name and are renamed when done (Ctrl+C removes the partial file).
- **Large-file engine (0.6.0):** reader threads fill big aligned blocks ahead of one writer; the target is written unbuffered (when Darter says done, the data is on the disk) and its space is reserved up front. The source is read unbuffered too, except when both sides are on one disk (0.6.1): then it is read through the Windows cache, like Explorer does, so a file that is still in RAM costs the disk no reads. The block size follows the disks: 8 MB with reads and writes overlapping on SSD/NVMe, 64 MB when both sides are on one hard disk (far fewer head jumps). On SSDs several large files go at once (in tests a little faster and steadier than one at a time); on hard disks they go one at a time. Small files always go in parallel. Network shares, ReFS/Dev Drive (block cloning), compressed or encrypted files, and anything the engine cannot open fall back to unbuffered `CopyFileExW`.
- **Disk detection:** fewer workers when the source or destination is an HDD.
- Long paths (over 260 characters) are supported.

### Limitations
- ACLs and owner are copied only with `--acl`; unchanged files skipped by `--update` do not get their permissions refreshed. Alternate data streams (like the "downloaded from the internet" mark) are kept on mid and large files, not on files under `--small-limit`.
- Symbolic links and junctions are not followed unless you ask (`--links`).
- Folder times are copied (created, modified, accessed), as the last step of a run. Folder attributes are not.
- `--resume` continues large files copied by Darter's own engine only; small and mid files are copied again from the start. It resumes about 8 MB before where the last run stopped (data still in a disk cache is written again). A run that is killed or loses power leaves no note and starts over.
- Network shares (SMB): tested only through the local admin share (`\\localhost\D$`) on one machine, in all three directions (local to share, share to local, share to share) with `--verify`: no errors, and large files went through the system engine. A real network (latency, drops, other servers) is not tested yet.

Darter does not change Windows Defender settings.

### Build
```
cargo build --release
cargo test
```
Cross-compile from Linux: `rustup target add x86_64-pc-windows-gnu`, install mingw-w64, then `cargo build --release --target x86_64-pc-windows-gnu`.

Installer (needs NSIS): `./installer/build-installer.sh`, or on Windows `makensis -DVERSION=0.8.1 installer\darter.nsi`.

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
1. [Releases](../../releases) sayfasından `Darter-Setup-0.8.1.exe`'yi indirip çalıştırın.
2. İstediklerinizi seçin: PATH, sağ tık menüsü, Başlat menüsü kısayolu.
3. Yeni bir terminal açıp `darter --help` yazın.

Darter yalnızca sizin kullanıcınıza, `%LOCALAPPDATA%\Programs\Darter` klasörüne kurulur. Kurulum dosyası imzasız olduğu için SmartScreen uyarabilir: **Ek bilgi > Yine de çalıştır**. Kaldırmak için: **Ayarlar > Uygulamalar > Yüklü uygulamalar > Darter > Kaldır**.

### Kullanım
```
darter KAYNAK HEDEF [seçenekler]
```
Seçeneklerin tam listesi için yukarıdaki İngilizce tabloya bakın veya `darter --help` yazın. Sık kullanılanlar: `--update` (aynı olanları atla), `--verify` (xxh3 ile doğrula), `--dry-run` (yazmadan listele), `-j N` (işçi sayısı).

Yeni seçenekler:
- `--links skip|follow|copy`: sembolik bağlantılar ve junction'lar. `skip` (varsayılan) sayar ama kopyalamaz; `follow` işaret ettikleri yeri kopyalar (döngüler kesilir); `copy` bağlantının kendisini hedefte yeniden oluşturur (Geliştirici Modu ya da yönetici hakkı gerekir; junction'lar klasör bağlantısı olarak yapılır).
- `--mirror`: kopyadan sonra HEDEF'te olup KAYNAK'ta olmayan dosya ve klasörleri siler. Kaynak tam listelenemediyse ya da boşsa hiçbir şey silinmez. `--dry-run` ile yalnızca listeler (`delete: ...`).
- `--acl`: izinleri (ACL) ve Windows izin verirse sahip ile grubu da kopyalar.
- `--resume`: durmuş bir kopyada yarım kalan büyük dosyayı saklar (Darter'ın kendi motoru) ve kaynak değişmediyse bir sonraki çalıştırmada kaldığı yerden sürdürür. Yaklaşık 8 MB geriden başlar; kill ya da elektrik kesintisinde not kalmaz, baştan başlar.
- `--shutdown`: her şey hatasız kopyalanınca bilgisayarı kapatır. Önce 60 saniye geri sayar; Ctrl+C iptal eder.
- Klasör zaman damgaları artık kopyalanır (oluşturma, değiştirme, erişim; her çalıştırmanın son adımında).

Çıkış kodları: `0` başarılı, `1` bazı dosyalarda hata (liste sonda), `2` başlatılamadı, `130` Ctrl+C. Hatalı bir dosya kopyayı durdurmaz.

### Sağ tık menüsü
Explorer'da dosya ya da klasörleri Ctrl+C ile kopyalayın, hedef klasörde boş bir yere (ya da bir klasörün, Bu bilgisayar'daki bir sürücünün, örneğin USB belleğin, ya da telefondaki bir klasörün üstüne) sağ tıklayıp **Darter ile yapıştır**'ı (klasörün üstünde: **Darter ile bu klasöre yapıştır**) seçin. Kopyalama penceresi açılır; bitince kendiliğinden kapanır. Bir dosya ya da klasör kopyalanamazsa sorar: tekrar dene, atla ya da iptal (0.6.3). Yönetici izni gerekiyorsa yönetici olarak devam edebilirsiniz: Darter izinle yeniden açılır ve kalanları kopyalar, zaten kopyalanmış olanları atlar.

Uzun kopyalarda pencerede **Bitince bilgisayarı kapat** kutusunu işaretleyebilirsiniz. Her şey kopyalanınca iptal edilebilen 60 saniyelik bir geri sayım başlar. Kopya iptal edildiyse, kopyalanamayan bir şey varsa ya da ekrandaki bir soru cevabınızı bekliyorsa bilgisayar açık kalır (atlamayı seçtiğiniz dosyalar hata sayılmaz). Süren başka Darter kopyaları da beklenir. Programlar zorla kapatılmaz; kaydedilmemiş işi olan bir program kapanmayı durdurabilir.

Windows 11'de giriş **Daha fazla seçenek göster** altındadır. **Shift'e basılı tutup sağ tıklarsanız** tam menü doğrudan açılır.

**Telefon (0.6.4):** USB ile bağlı (Dosya aktarımı seçili) bir Android telefona yapıştırmak için telefondaki bir klasöre, depolamaya (örneğin Dahili depolama) ya da Gezgin'in sol bölmesinde açık olan klasöre sağ tıklayıp **Darter ile bu klasöre yapıştır**'ı seçin. Windows, telefon klasörünün içinde boş yerde bu menüyü göstermiyor. Darter telefona MTP ile kendisi kopyalar; 246 dosyalık (295 MB) bir testte 12,6 sn sürdü, Gezgin'de 58,1 sn. Telefonda aynı adlı dosya varsa sorar: değiştir, atla ya da ikisini de tut. Değiştir'de yeni dosya tamamen gönderilmeden eskisi silinmez.

Tersi de çalışır: telefondaki bir klasörde dosya ya da klasörleri seçip Ctrl+C yapın, sonra bilgisayarda bir klasörün içinde boş bir yere sağ tıklayıp **Darter ile yapıştır**'ı seçin (ya da klasörün veya sürücünün kendisine sağ tıklayıp **Darter ile bu klasöre yapıştır**'ı). Darter onları telefondan çeker, dosyaların telefondaki tarihlerini korur ve aynı adlı dosya varsa yine değiştir, atla ya da ikisini de tut diye sorar.

### Ölçümler
Set: 100.000 dosya × 4 KB (409,6 MB). Makine: i5-12450H, NVMe SSD, Windows 11, sıcak önbellek. Tablo yukarıdaki İngilizce bölümde.

- Bu kurulumda Darter, robocopy /MT:8'den yaklaşık **%14 hızlı** (3 çalıştırma medyanı: 36,11 sn ve 41,70 sn).
- FastCopy (287,1 sn) ve TeraCopy (372,9 sn) varsayılan ayarlarla birer kez ölçüldü; kesin karşılaştırma sayılmamalı.
- Büyük dosyalar, soğuk önbellek ve HDD bu tabloda henüz yok. Sonuçlar donanıma ve antivirüs ayarlarına göre değişir; `scripts/bench.ps1` ile kendi makinenizde ölçebilirsiniz.
- Tek büyük dosya yavaş diskten hızlı gidemez: SSD'nin hızlı yazma önbelleği dolunca yazma hızı her araçta belirgin düşer.
- Büyük dosya testi, aynı diskte ve ikinci diske, tek komutla: `.\scripts\large-bench.ps1 -Disk1 C: -Disk2 D:`

### Büyük dosyalar (0.6.0+)
256 MB ve üstü dosyalar Darter'ın kendi motoruyla kopyalanır: okuyan iş parçacıkları büyük, hizalı blokları önden okur, tek yazıcı sırayla yazar; hedef önbelleksiz yazılır (Darter bitti dediğinde veri diskte olur) ve yeri baştan ayrılır. Kaynak da önbelleksiz okunur; iki taraf aynı diskteyse (0.6.1) Gezgin gibi Windows önbelleğinden okunur, böylece hâlâ RAM'de olan bir dosya için diskten okuma yapılmaz. Blok boyu diske göre seçilir: SSD/NVMe'de 8 MB ve okuma-yazma üst üste; iki taraf aynı sabit diskteyse 64 MB. SSD'de birden fazla büyük dosya aynı anda kopyalanır (testlerde tek tek kopyalamaktan biraz hızlı ve daha istikrarlı çıktı), sabit diskte tek tek; küçük dosyalar her zaman paralel gider. Ağ paylaşımı, ReFS/Dev Drive, sıkıştırılmış ya da şifreli dosyalar Windows'un motoruna bırakılır. Seçmek için: `--large-engine auto|darter|system`, `--large-block 16M`, `--large-read auto|cached|direct`, `--large-parallel auto|on|off`.

### Sınırlar
- ACL ve sahip yalnızca `--acl` ile taşınır; sembolik bağlantılar `--links` verilmedikçe izlenmez. Ek veri akışları (ör. "internetten indirildi" işareti) orta ve büyük dosyalarda korunur.
- `--resume` yalnızca Darter'ın kendi motoruyla kopyalanan büyük dosyalarda çalışır; küçük ve orta dosyalar baştan kopyalanır.
- Ağ paylaşımları (SMB): yalnızca aynı makinedeki yerel yönetici paylaşımı (`\\localhost\D$`) üzerinden üç yönde (yerelden paylaşıma, paylaşımdan yerele, paylaşımdan paylaşıma) `--verify` ile denendi: hata yok, büyük dosyalar sistem motorundan geçti. Gerçek ağ (gecikme, kopmalar, başka sunucular) henüz denenmedi.

### Lisans
[MIT](LICENSE)
