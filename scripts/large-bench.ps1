<#
.SYNOPSIS
  Large-file benchmark in one command: makes the test sets, then compares
  Explorer, robocopy and Darter on the same disk and to a second disk.
  Buyuk dosya testi tek komutla: test setlerini yapar, sonra Gezgin, robocopy
  ve Darter'i ayni diskte ve ikinci diske karsilastirir.

.DESCRIPTION
  Sets (made on -Disk1 under darter-bench, kept for later runs):
    G  1 x 4 GB    fits in most SSD write caches
    F  10 x 1 GB
    M  mixed game-like folder, about 4.5 GB
    D  1 x 10 GB   only with -WithD
  With -Small: G, H (3 x 1 GB) and N (mixed, about 1.5 GB) instead.
  Needs about 29 GB free on Disk1 (39 GB with -WithD, 13 GB with -Small)
  plus 10 GB on Disk2 (5 GB with -Small).
  Tools: explorer (Windows Explorer's engine), robocopyJ (robocopy /J),
  darterSys (Darter with Windows' large-file engine), darter, and on the
  same disk also darterDirect (Darter reading past the Windows cache).
  Every copy is flushed to disk afterwards; OnDisk_s is copy + flush.
  With -Runs 3 it writes about 450 GB and takes roughly an hour.
  Every run waits -PauseSeconds first, so the SSD can empty its fast cache;
  otherwise the tool that runs later is punished for the one before it.
  Results: a table per test, and everything in darter-large-results.txt
  next to this script (send that file back).

.EXAMPLE
  .\large-bench.ps1                         (asks for the disks)
  .\large-bench.ps1 -Disk1 C: -Disk2 D:
  .\large-bench.ps1 -Disk1 C: -Disk2 D: -Runs 5 -PauseSeconds 60 -WithD
#>
param(
    [string]$Disk1,
    [string]$Disk2,
    [int]$Runs = 3,
    [int]$PauseSeconds = 20,
    [switch]$WithD,
    [switch]$Small,
    # Pick sets and tools yourself, or test only from Disk1 to Disk2.
    # (comma lists work from a .bat too: -Sets G,H -Tools explorer,darter)
    [string[]]$Sets,
    [string[]]$Tools,
    [switch]$SkipSameDisk,
    [string]$Darter = (Join-Path $PSScriptRoot 'darter.exe')
)
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
function Fix-Drive([string]$d) {
    $d = $d.Trim().TrimEnd('\')
    if ($d -match '^[A-Za-z]$') { $d += ':' }
    return $d.ToUpperInvariant()
}
function Test-Drive([string]$d) { return ($d -match '^[A-Z]:$') -and (Test-Path -LiteralPath "$d\") }
if (-not $Disk1) {
    $drives = @(Get-PSDrive -PSProvider FileSystem | Where-Object { $_.Free -gt 0 })
    Write-Host "Drives / Suruculer:"
    foreach ($d in $drives) { Write-Host ("  {0}:  {1:N1} GB free / bos" -f $d.Name, ($d.Free / 1GB)) }
    $def1 = if ($drives.Name -contains 'C') { 'C:' } else { "$($drives[0].Name):" }
    do {
        $in = Read-Host "First disk, test files are made here / Birinci disk, test dosyalari buraya [Enter = $def1]"
        $Disk1 = if ($in.Trim()) { Fix-Drive $in } else { $def1 }
        if (-not (Test-Drive $Disk1)) { Write-Host "  '$Disk1' not found / bulunamadi"; $Disk1 = $null }
    } until ($Disk1)
    $other = @($drives | Where-Object { "$($_.Name):" -ne $Disk1 } | Select-Object -First 1)
    $def2 = if ($other.Count) { "$($other[0].Name):" } else { '' }
    do {
        $in = Read-Host "Second disk for disk-to-disk copy, - to skip / Ikinci disk, atlamak icin - [Enter = $(if ($def2) { $def2 } else { 'skip/atla' })]"
        $in = $in.Trim()
        if ($in -eq '-') { $Disk2 = $null; break }
        $Disk2 = if ($in) { Fix-Drive $in } else { $def2 }
        if (-not $Disk2) { break }
        if (-not (Test-Drive $Disk2)) { Write-Host "  '$Disk2' not found / bulunamadi"; $Disk2 = $null; continue }
        break
    } while ($true)
}
$Disk1 = Fix-Drive $Disk1
if ($Disk2) { $Disk2 = Fix-Drive $Disk2 }
if (-not (Test-Drive $Disk1)) { throw "Drive '$Disk1' not found." }
if ($Disk2 -and -not (Test-Drive $Disk2)) { throw "Drive '$Disk2' not found." }
if ($Disk2 -eq $Disk1) { $Disk2 = $null }
Write-Host "Disk1: $Disk1   Disk2: $(if ($Disk2) { $Disk2 } else { '-' })"
if (-not (Test-Path -LiteralPath $Darter)) { throw "darter.exe not found at $Darter (use -Darter)." }

function Split-List($v) { return @($v | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ }) }
if ($Sets) {
    $Sets = Split-List $Sets
    foreach ($x in $Sets) { if (@('D', 'F', 'G', 'H', 'M', 'N') -notcontains $x) { throw "Unknown set '$x' (use D, F, G, H, M or N)." } }
}
if ($Tools) { $Tools = Split-List $Tools }
$setList = if ($Sets) { @($Sets) } elseif ($Small) { @('G', 'H', 'N') } else { @('G', 'F', 'M') }
if ($WithD -and $setList -notcontains 'D') { $setList += 'D' }
if ($SkipSameDisk -and -not $Disk2) { throw "-SkipSameDisk needs a second disk." }
$root = "$Disk1\darter-bench"
$log = Join-Path $here 'darter-large-results.txt'

function Free-GB([string]$Drive) {
    $d = Get-PSDrive -Name $Drive.TrimEnd(':') -ErrorAction SilentlyContinue
    if ($d) { return [Math]::Round($d.Free / 1GB, 1) } else { return -1 }
}
# Size of each set in GB. Disk1 holds the sets plus (same disk) a copy of
# the biggest one; Disk2 holds a copy of the biggest one.
$setGB = @{ D = 10; F = 10; G = 4; H = 3; M = 4.6; N = 1.7 }
$biggest = ($setList | ForEach-Object { $setGB[$_] } | Measure-Object -Maximum).Maximum
$need1 = ($setList | ForEach-Object { $setGB[$_] } | Measure-Object -Sum).Sum + 0.5
if (-not $SkipSameDisk) { $need1 += $biggest }
$need2 = $biggest + 0.5
# Sets that already exist need no new space.
$have = 0
foreach ($s in $setList) {
    $p = Join-Path $root $s
    if (Test-Path -LiteralPath $p) {
        $have += [Math]::Round(((Get-ChildItem -LiteralPath $p -Recurse -File | Measure-Object Length -Sum).Sum) / 1GB, 1)
    }
}
$free1 = Free-GB $Disk1
Write-Host ("{0} free: {1} GB (needs about {2} GB)" -f $Disk1, $free1, ($need1 - $have))
if ($free1 -lt ($need1 - $have)) { throw "Not enough free space on $Disk1. / $Disk1 uzerinde yeterli bos yer yok." }
if ($Disk2) {
    $free2 = Free-GB $Disk2
    Write-Host ("{0} free: {1} GB (needs about {2} GB)" -f $Disk2, $free2, $need2)
    if ($free2 -lt $need2) { throw "Not enough free space on $Disk2. / $Disk2 uzerinde yeterli bos yer yok." }
}

& (Join-Path $here 'gen-testsets.ps1') -Root $root -Sets $setList

"Darter large-file benchmark  $(Get-Date -Format 'yyyy-MM-dd HH:mm')" | Set-Content -LiteralPath $log
(& $Darter --version) | Add-Content -LiteralPath $log
try {
    $os = Get-CimInstance Win32_OperatingSystem
    $cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
    "PC: $cpu, $([Math]::Round($os.TotalVisibleMemorySize / 1MB, 1)) GB RAM, $($os.Caption) $($os.Version)" | Add-Content -LiteralPath $log
    foreach ($l in @($Disk1, $Disk2) | Where-Object { $_ }) {
        $disk = Get-Partition -DriveLetter $l.TrimEnd(':') | Get-Disk
        $pd = Get-PhysicalDisk | Where-Object { $_.DeviceId -eq "$($disk.Number)" }
        "Drive $l disk $($disk.Number) $($disk.FriendlyName), $($pd.MediaType), $($pd.BusType)" | Add-Content -LiteralPath $log
    }
} catch { "PC info: $($_.Exception.Message)" | Add-Content -LiteralPath $log }
"Runs: $Runs, pause before each run: $PauseSeconds s, sets: $($setList -join ',')" | Add-Content -LiteralPath $log
"Median_s = until the tool says done; OnDisk_s = plus flushing every copied file to disk. Test sets were just written, so they may still be in RAM." | Add-Content -LiteralPath $log

$targets = @()
if (-not $SkipSameDisk) { $targets += @{ Name = 'same disk'; Path = "$Disk1\darter-bench-out" } }
if ($Disk2) { $targets += @{ Name = "$Disk1 -> $Disk2"; Path = "$Disk2\darter-bench-out" } }

foreach ($t in $targets) {
    foreach ($s in $setList) {
        $title = "=== Set $s, $($t.Name) ==="
        Write-Host ""
        Write-Host $title
        $csv = Join-Path $here ("large-{0}-{1}.csv" -f $s, ($t.Name -replace '[^A-Za-z0-9]', ''))
        $toolList = if ($Tools) { @($Tools) } elseif ($t.Name -eq 'same disk') { @('explorer', 'robocopyJ', 'darterSys', 'darterDirect', 'darter') } else { @('explorer', 'robocopyJ', 'darterSys', 'darter') }
        & (Join-Path $here 'bench.ps1') -Source "$root\$s" -Target $t.Path -Runs $Runs `
            -Tools $toolList -OnlyTools:([bool]$Tools) -Flush `
            -PauseSeconds $PauseSeconds -Darter $Darter -Csv $csv
        "" | Add-Content -LiteralPath $log
        $title | Add-Content -LiteralPath $log
        Import-Csv -LiteralPath $csv | Format-Table -AutoSize | Out-String -Width 200 | Add-Content -LiteralPath $log
    }
}

Write-Host ""
Write-Host "All results: $log"
Write-Host "Test sets stay in $root for the next run (delete the folder to free the space)."
