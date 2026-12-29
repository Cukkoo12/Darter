# Changelog

## Unreleased

### English

- **Shut down when done:** tick "Shut down the PC when done" in the copy window, or use `--shutdown` on the command line. After a copy without errors a 60-second countdown starts, which can be cancelled. If something could not be copied, the PC stays on. It waits for other Darter copies that are still going on, and does not close programs by force.

### Türkçe

- **Bitince kapat:** kopya penceresinde "Bitince bilgisayarı kapat" kutusunu işaretleyin ya da komut satırında `--shutdown` kullanın. Hatasız biten kopyadan sonra 60 saniyelik, iptal edilebilen bir geri sayım başlıyor. Kopyalanamayan bir şey varsa bilgisayar açık kalıyor. Süren başka Darter kopyalarını bekliyor ve programları zorla kapatmıyor.

## 0.8.0

### English

- **Faster with many folders:** on SSDs the workers now copy into different folders at the same time instead of all into one. In a test with 8,000 small files in 100 folders this took about 40% less time on one disk and about a quarter less between two disks. Files in a single folder take as long as before.
- **Big files that change while they wait** are copied with their current size and times. A file that had grown since it was listed could be cut off before.
- **Too little free space** is reported as soon as the source is counted, not when the disk is full. Only for a new destination on a local NTFS, exFAT or FAT volume.
- **The PC stays awake** while something is copied. The screen can still turn off.
- **No extra files needed:** Darter now also starts on a PC without the Microsoft Visual C++ runtime (`vcruntime140.dll`).

### Türkçe

- **Çok klasörde daha hızlı:** SSD'lerde işçiler artık hepsi aynı klasöre değil, aynı anda farklı klasörlere kopyalıyor. 100 klasörde 8.000 küçük dosyalı bir denemede aynı diskte yaklaşık %40, iki disk arasında yaklaşık dörtte bir daha kısa sürdü. Tek klasördeki dosyaların süresi değişmedi.
- **Beklerken değişen büyük dosyalar** o anki boyutu ve zamanlarıyla kopyalanıyor. Listelendikten sonra büyüyen bir dosyanın sonu önceden eksik kalabiliyordu.
- **Yetersiz boş alan**, disk dolunca değil, kaynak sayılır sayılmaz bildiriliyor. Yalnızca yerel bir NTFS, exFAT ya da FAT sürücüsündeki yeni hedefler için.
- **Bilgisayar kopya sürerken uykuya geçmiyor.** Ekran yine kapanabilir.
- **Ek dosya gerekmiyor:** Darter artık Microsoft Visual C++ çalışma dosyası (`vcruntime140.dll`) olmayan bilgisayarda da açılıyor.

## 0.7.2

### English

- **Right-click menu only where pasting works:** "Paste into this folder with Darter" no longer shows on zip or rar files, the Recycle Bin, This PC or libraries. It still shows on folders and drives. It is also meant to stay on folders on a phone, but that was not tried with a phone in this version.

### Türkçe

- **Sağ tık menüsü yalnızca yapıştırılabilen yerlerde:** "Darter ile bu klasöre yapıştır" artık zip ya da rar dosyalarında, Geri Dönüşüm Kutusu'nda, Bu bilgisayar'da ve kitaplıklarda görünmüyor. Klasörlerde ve sürücülerde görünmeye devam ediyor. Telefondaki klasörlerde de kalacak şekilde ayarlandı, ama bu sürümde bir telefonla denenmedi.

## 0.7.1

### English

- **Faster with many small files:** on SSDs the default number of workers is now 16 (was 8). On 100,000 files of 4 KB this was 13% faster.

### Türkçe

- **Çok sayıda küçük dosyada daha hızlı:** SSD'lerde varsayılan işçi sayısı artık 16 (önceden 8). 100.000 adet 4 KB dosyada %13 daha hızlı.

## 0.7.0

### English

New options (all off by default except folder times):

- **Folder times:** destination folders now get the created, modified and accessed times of the source folders. This is always on. It runs as the last step of a copy, because writing files into a folder changes its time.
- **`--links skip|follow|copy`:** what to do with symbolic links and junctions. `skip` (default) is the old behaviour: counted, not copied. `follow` copies what they point to and cuts loops. `copy` makes the same link in the destination; this needs Developer Mode or administrator rights, and junctions are made as folder links.
- **`--mirror`:** after copying, deletes files and folders in the destination that are not in the source. Nothing is deleted if the source could not be listed completely or is empty, and links in the destination are removed, never followed. With `--dry-run` it only lists what it would delete (`delete: ...`). **Try it on a test folder first.**
- **`--acl`:** also copies permissions (ACL) and, when Windows allows it, owner and group. Files skipped by `--update` do not get their permissions refreshed.
- **`--resume`:** a large file that Darter's own engine could not finish (Ctrl+C, an error) keeps its temp file and a note next to it, and the next run continues from about 8 MB before where it stopped, if the source is unchanged. A killed process or a power cut leaves no note and starts over. Small and mid files are copied again from the start.

Other changes:

- The copy window's source (`darterw`) is split into modules; no change in behaviour.
- `scripts/ab.ps1`: an alternating A/B benchmark that prints the median and minimum of many rounds.
- Tested over the local admin share (`\\localhost\D$`) in all three directions with `--verify`; a real network is not tested.

Speed is the same as 0.6.4 in A/B runs on the same machine (100k files x 4 KB: 23.4 s and 23.7 s; 20k files x 32 KB: 4.95 s and 4.90 s). This release does not claim to be faster.

### Türkçe

Yeni seçenekler (klasör zamanları dışında hepsi varsayılan olarak kapalı):

- **Klasör zamanları:** hedef klasörler artık kaynak klasörlerin oluşturma, değiştirme ve erişim zamanını alır. Her zaman açıktır; bir kopyanın son adımı olarak çalışır, çünkü klasöre dosya yazmak onun zamanını değiştirir.
- **`--links skip|follow|copy`:** sembolik bağlantılar ve junction'lar. `skip` (varsayılan) eski davranıştır: sayılır, kopyalanmaz. `follow` işaret ettikleri yeri kopyalar, döngüleri keser. `copy` aynı bağlantıyı hedefte yapar; Geliştirici Modu ya da yönetici hakkı gerekir, junction'lar klasör bağlantısı olarak yapılır.
- **`--mirror`:** kopyadan sonra hedefte olup kaynakta olmayan dosya ve klasörleri siler. Kaynak tam listelenemediyse ya da boşsa hiçbir şey silinmez; hedefteki bağlantılar izlenmeden kaldırılır. `--dry-run` ile yalnızca silineceklerin listesini verir (`delete: ...`). **Önce bir deneme klasöründe deneyin.**
- **`--acl`:** izinleri (ACL) ve Windows izin verirse sahip ile grubu da kopyalar. `--update` ile atlanan dosyaların izinleri yenilenmez.
- **`--resume`:** Darter'ın kendi motorunun bitiremediği büyük dosya (Ctrl+C, hata) geçici dosyasını ve yanında bir not bırakır; kaynak değişmediyse sonraki çalıştırma durduğu yerden yaklaşık 8 MB geriden devam eder. İşlem öldürülürse ya da elektrik giderse not kalmaz, baştan başlar. Küçük ve orta dosyalar baştan kopyalanır.

Diğer değişiklikler:

- Kopyalama penceresinin kodu (`darterw`) modüllere bölündü; davranış değişmedi.
- `scripts/ab.ps1`: birçok turun medyanını ve en iyisini veren, sırayla çalışan A/B ölçümü.
- Yerel yönetici paylaşımı (`\\localhost\D$`) üzerinden üç yönde `--verify` ile denendi; gerçek ağ denenmedi.

Hız, aynı makinedeki A/B ölçümlerinde 0.6.4 ile aynı (100 bin × 4 KB: 23,4 sn ve 23,7 sn; 20 bin × 32 KB: 4,95 sn ve 4,90 sn). Bu sürüm daha hızlı olduğunu iddia etmez.
