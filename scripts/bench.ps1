<#
.SYNOPSIS
  Darter benchmark: copies the same source with several tools and prints a table.
  Darter benchmark: ayni kaynagi birkac aracla kopyalar ve tablo basar.

.DESCRIPTION
  Tools (each copies SOURCE into an empty folder under TARGET):
    explorer    Windows Explorer's own copy engine (IFileOperation, no dialog)
    robocopy8   robocopy /E /MT:8
    robocopy32  robocopy /E /MT:32
    robocopyJ   robocopy /E /J (unbuffered; added automatically if a file >= 256 MB exists)
    darterSys   darter.exe --large-engine system: Darter, but large files go through
                Windows' own engine (added automatically if a file >= 256 MB exists)
    fastcopy    FastCopy, if installed (or -FastCopyPath)
    teracopy    TeraCopy, if installed (or -TeraCopyPath). Close TeraCopy before you start.
    darterDirect  darter.exe --large-read direct: large files read past the Windows
                cache even on one disk (how 0.6.0 did it)
    darterPar   darter.exe --large-parallel on: several large files at once (default on SSDs)
    darterSerial darter.exe --large-parallel off: one large file at a time (how 0.6.2 did it)
    darter      darter.exe (next to this script, or -Darter)
  Rounds are interleaved (all tools once, then again), the target is deleted
  before every run, and every result is checked (file count and bytes; with
  -Verify also content via darter --check). Times do not include deleting.
  With -Flush, after each copy every copied file is flushed to the disk and
  that time is shown too (OnDisk_s = copy + flush): a tool that leaves data
  in RAM looks done sooner, OnDisk_s shows when the data was really on disk.

  TARGET is deleted again and again. The script only uses a TARGET folder
  that is new or that it made before (it has a .darter-bench file).

.EXAMPLE
  .\bench.ps1 -Source D:\darter-bench\A -Target D:\bench-out
  .\bench.ps1 -Source D:\darter-bench\A -Target E:\bench-out -Runs 5 -Verify
  .\bench.ps1 -Source D:\darter-bench\D -Target D:\bench-out -Tools robocopyJ,darter
  .\bench.ps1 -Source C:\darter-bench\G -Target D:\bench-out -Tools explorer,robocopyJ,darterSys,darter -PauseSeconds 30
  .\bench.ps1 -Source D:\darter-bench\A -Target D:\bench-out -RamMapPath C:\Tools\RAMMap64.exe   # cold cache, run as admin
#>
param(
    [Parameter(Mandatory = $true)][string]$Source,
    [Parameter(Mandatory = $true)][string]$Target,
    [int]$Runs = 3,
    [string]$Darter = (Join-Path $PSScriptRoot 'darter.exe'),
    [string[]]$Tools = @('explorer', 'robocopy8', 'robocopy32', 'fastcopy', 'teracopy', 'darter'),
    [string]$FastCopyPath,
    [string]$TeraCopyPath,
    [string]$RamMapPath,
    [switch]$Verify,
    # Seconds to wait before each run, so an SSD can empty its fast write cache.
    [int]$PauseSeconds = 0,
    [switch]$Flush,
    # Use exactly -Tools (do not add robocopyJ/darterSys for large files).
    [switch]$OnlyTools,
    [string]$Csv
)
$ErrorActionPreference = 'Stop'

# ---------- checks ----------
$Source = (Resolve-Path -LiteralPath $Source).ProviderPath.TrimEnd('\')
$Target = [System.IO.Path]::GetFullPath($Target).TrimEnd('\')
$srcL = $Source.ToLowerInvariant() + '\'
$tgtL = $Target.ToLowerInvariant() + '\'
if ($tgtL.StartsWith($srcL) -or $srcL.StartsWith($tgtL)) { throw "Source and Target must not be inside each other." }

$marker = Join-Path $Target '.darter-bench'
if (Test-Path -LiteralPath $Target) {
    $hasFiles = @(Get-ChildItem -LiteralPath $Target -Force | Select-Object -First 1).Count -gt 0
    if ($hasFiles -and -not (Test-Path -LiteralPath $marker)) {
        throw "Target '$Target' is not empty and was not made by this script. Pick a new folder."
    }
}
New-Item -ItemType Directory -Path $Target -Force | Out-Null
Set-Content -LiteralPath $marker -Value 'Darter benchmark output folder. Safe to delete.'
$runDir = Join-Path $Target 'run'

function Find-Exe([string]$Given, [string[]]$Candidates, [string]$Command) {
    if ($Given) { if (Test-Path -LiteralPath $Given) { return $Given } else { throw "Not found: $Given" } }
    foreach ($c in $Candidates) { if ($c -and (Test-Path -LiteralPath $c)) { return $c } }
    $cmd = Get-Command $Command -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    return $null
}

$pf = $env:ProgramFiles
$pf86 = ${env:ProgramFiles(x86)}
$fastCopy = Find-Exe $FastCopyPath @("$pf\FastCopy\FastCopy.exe", "$pf86\FastCopy\FastCopy.exe", "$env:LOCALAPPDATA\FastCopy\FastCopy.exe", "$env:LOCALAPPDATA\Programs\FastCopy\FastCopy.exe") 'FastCopy.exe'
$teraCopy = Find-Exe $TeraCopyPath @("$pf\TeraCopy\TeraCopy.exe", "$pf86\TeraCopy\TeraCopy.exe") 'TeraCopy.exe'
if ($Tools -contains 'darter' -and -not (Test-Path -LiteralPath $Darter)) { throw "darter.exe not found at $Darter (use -Darter)." }

# ---------- source size ----------
Write-Host "Counting source files..."
$srcFiles = 0L; $srcBytes = 0L; $maxFile = 0L
foreach ($f in [System.IO.Directory]::EnumerateFiles($Source, '*', [System.IO.SearchOption]::AllDirectories)) {
    $len = (New-Object System.IO.FileInfo $f).Length
    $srcFiles++; $srcBytes += $len
    if ($len -gt $maxFile) { $maxFile = $len }
}
if (-not $OnlyTools) {
    if ($maxFile -ge 256MB -and $Tools -notcontains 'robocopyJ') { $Tools += 'robocopyJ' }
    if ($maxFile -ge 256MB -and $Tools -contains 'darter' -and $Tools -notcontains 'darterSys') { $Tools += 'darterSys' }
}

$active = @()
foreach ($t in $Tools) {
    switch ($t) {
        'fastcopy' { if ($fastCopy) { $active += $t } else { Write-Host "FastCopy not found, skipping (use -FastCopyPath)." } }
        'teracopy' { if ($teraCopy) { $active += $t } else { Write-Host "TeraCopy not found, skipping (use -TeraCopyPath)." } }
        default { $active += $t }
    }
}

# ---------- explorer engine (IFileOperation) ----------
if ($active -contains 'explorer') {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

[ComImport, Guid("43826d1e-e718-42ee-bc55-a1e261c37bfe"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IShellItem {
    void BindToHandler(IntPtr pbc, [MarshalAs(UnmanagedType.LPStruct)] Guid bhid, [MarshalAs(UnmanagedType.LPStruct)] Guid riid, out IntPtr ppv);
    void GetParent(out IShellItem ppsi);
    void GetDisplayName(uint sigdnName, out IntPtr ppszName);
    void GetAttributes(uint sfgaoMask, out uint psfgaoAttribs);
    void Compare(IShellItem psi, uint hint, out int piOrder);
}

[ComImport, Guid("947aab5f-0a5c-4c13-b4d6-4bf7836fc9f8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IFileOperation {
    uint Advise(IntPtr pfops);
    void Unadvise(uint dwCookie);
    void SetOperationFlags(uint dwOperationFlags);
    void SetProgressMessage([MarshalAs(UnmanagedType.LPWStr)] string pszMessage);
    void SetProgressDialog(IntPtr popd);
    void SetProperties(IntPtr pproparray);
    void SetOwnerWindow(IntPtr hwndOwner);
    void ApplyPropertiesToItem(IShellItem psiItem);
    void ApplyPropertiesToItems([MarshalAs(UnmanagedType.IUnknown)] object punkItems);
    void RenameItem(IShellItem psiItem, [MarshalAs(UnmanagedType.LPWStr)] string pszNewName, IntPtr pfopsItem);
    void RenameItems([MarshalAs(UnmanagedType.IUnknown)] object pUnkItems, [MarshalAs(UnmanagedType.LPWStr)] string pszNewName);
    void MoveItem(IShellItem psiItem, IShellItem psiDestinationFolder, [MarshalAs(UnmanagedType.LPWStr)] string pszNewName, IntPtr pfopsItem);
    void MoveItems([MarshalAs(UnmanagedType.IUnknown)] object punkItems, IShellItem psiDestinationFolder);
    void CopyItem(IShellItem psiItem, IShellItem psiDestinationFolder, [MarshalAs(UnmanagedType.LPWStr)] string pszCopyName, IntPtr pfopsItem);
    void CopyItems([MarshalAs(UnmanagedType.IUnknown)] object punkItems, IShellItem psiDestinationFolder);
    void DeleteItem(IShellItem psiItem, IntPtr pfopsItem);
    void DeleteItems([MarshalAs(UnmanagedType.IUnknown)] object punkItems);
    void NewItem(IShellItem psiDestinationFolder, uint dwFileAttributes, [MarshalAs(UnmanagedType.LPWStr)] string pszName, [MarshalAs(UnmanagedType.LPWStr)] string pszTemplateName, IntPtr pfopsItem);
    void PerformOperations();
    [return: MarshalAs(UnmanagedType.Bool)] bool GetAnyOperationsAborted();
}

public static class DarterShellCopy {
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    static extern void SHCreateItemFromParsingName(string pszPath, IntPtr pbc, [MarshalAs(UnmanagedType.LPStruct)] Guid riid, out IShellItem ppv);

    static IShellItem Item(string path) {
        IShellItem item;
        SHCreateItemFromParsingName(path, IntPtr.Zero, typeof(IShellItem).GUID, out item);
        return item;
    }

    // Copies the contents of src into dst with Explorer's engine, no dialogs.
    public static void CopyContents(string src, string dst) {
        Type t = Type.GetTypeFromCLSID(new Guid("3ad05575-8857-4850-9277-11b85bdb8e09"));
        IFileOperation op = (IFileOperation)Activator.CreateInstance(t);
        try {
            // FOF_SILENT | FOF_NOCONFIRMATION | FOF_NOCONFIRMMKDIR | FOF_NOERRORUI
            op.SetOperationFlags(0x0614);
            IShellItem dest = Item(dst);
            foreach (string e in System.IO.Directory.EnumerateFileSystemEntries(src)) {
                op.CopyItem(Item(e), dest, null, IntPtr.Zero);
            }
            op.PerformOperations();
            if (op.GetAnyOperationsAborted()) throw new Exception("Explorer copy was aborted");
        } finally {
            Marshal.ReleaseComObject(op);
        }
    }
}
'@
}

# ---------- flush (FlushFileBuffers on every copied file) ----------
if ($Flush) {
    Add-Type -TypeDefinition @'
public static class DarterFlush {
    public static void Tree(string dir) {
        foreach (string f in System.IO.Directory.EnumerateFiles(dir, "*", System.IO.SearchOption.AllDirectories)) {
            using (var fs = new System.IO.FileStream(f, System.IO.FileMode.Open, System.IO.FileAccess.Write, System.IO.FileShare.ReadWrite)) {
                fs.Flush(true);
            }
        }
    }
}
'@
}

# ---------- one run ----------
function Clear-Run {
    if (Test-Path -LiteralPath $runDir) {
        cmd /c "rd /s /q `"\\?\$runDir`"" | Out-Null
        if (Test-Path -LiteralPath $runDir) { throw "Could not delete $runDir" }
    }
    New-Item -ItemType Directory -Path $runDir -Force | Out-Null
}

function Wait-Process-Gone([string]$Name) {
    while (Get-Process -Name $Name -ErrorAction SilentlyContinue) { Start-Sleep -Milliseconds 50 }
}

# Runs one tool; returns the folder where the copy ended up.
function Invoke-Tool([string]$Tool) {
    $name = Split-Path $Source -Leaf
    switch ($Tool) {
        'explorer' {
            [DarterShellCopy]::CopyContents($Source, $runDir)
            return $runDir
        }
        'robocopy8' { robocopy $Source $runDir /E /MT:8 /NFL /NDL /NP /NJH /NJS /R:0 /W:0 | Out-Null }
        'robocopy32' { robocopy $Source $runDir /E /MT:32 /NFL /NDL /NP /NJH /NJS /R:0 /W:0 | Out-Null }
        'robocopyJ' { robocopy $Source $runDir /E /J /NFL /NDL /NP /NJH /NJS /R:0 /W:0 | Out-Null }
        'fastcopy' {
            $a = "/cmd=force_copy /speed=full /auto_close /force_close /no_ui /error_stop=FALSE `"$Source`" /to=`"$runDir\`""
            Start-Process -FilePath $fastCopy -ArgumentList $a -Wait
            Wait-Process-Gone 'FastCopy'
            return (Join-Path $runDir $name)
        }
        'teracopy' {
            $a = "Copy `"$Source`" `"$runDir\`" /OverwriteAll /Close"
            Start-Process -FilePath $teraCopy -ArgumentList $a -Wait
            Wait-Process-Gone 'TeraCopy'
            return (Join-Path $runDir $name)
        }
        'darter' {
            $j = & $Darter $Source $runDir --json -q | Out-String
            if ($LASTEXITCODE -ne 0) { throw "darter exit code $LASTEXITCODE" }
            try {
                $o = $j | ConvertFrom-Json
                if ($o.large_system -gt 0) { $script:toolNote = "$($o.large_system) large files on system engine" }
            } catch { }
            return $runDir
        }
        'darterDirect' {
            & $Darter $Source $runDir --json -q --large-read direct | Out-Null
            if ($LASTEXITCODE -ne 0) { throw "darter exit code $LASTEXITCODE" }
            return $runDir
        }
        'darterPar' {
            & $Darter $Source $runDir --json -q --large-parallel=on | Out-Null
            if ($LASTEXITCODE -ne 0) { throw "darter exit code $LASTEXITCODE" }
            return $runDir
        }
        'darterSerial' {
            & $Darter $Source $runDir --json -q --large-parallel=off | Out-Null
            if ($LASTEXITCODE -ne 0) { throw "darter exit code $LASTEXITCODE" }
            return $runDir
        }
        'darterSys' {
            & $Darter $Source $runDir --json -q --large-engine system | Out-Null
            if ($LASTEXITCODE -ne 0) { throw "darter exit code $LASTEXITCODE" }
            return $runDir
        }
        default { throw "Unknown tool: $Tool" }
    }
    if ($LASTEXITCODE -ge 8) { throw "robocopy exit code $LASTEXITCODE" }
    return $runDir
}

function Test-Copy([string]$Out) {
    if (-not (Test-Path -LiteralPath $Out)) { return "missing output" }
    $n = 0L; $b = 0L
    foreach ($f in [System.IO.Directory]::EnumerateFiles($Out, '*', [System.IO.SearchOption]::AllDirectories)) {
        $n++; $b += (New-Object System.IO.FileInfo $f).Length
    }
    if ($n -ne $srcFiles -or $b -ne $srcBytes) { return "got $n files / $b bytes" }
    if ($Verify -and (Test-Path -LiteralPath $Darter)) {
        & $Darter $Source $Out --check --json -q | Out-Null
        if ($LASTEXITCODE -ne 0) { return "content differs (darter --check)" }
    }
    return "OK"
}

# ---------- header ----------
$os = Get-CimInstance Win32_OperatingSystem
$cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
$ram = [Math]::Round($os.TotalVisibleMemorySize / 1MB, 1)
Write-Host ""
Write-Host "Darter benchmark  $(Get-Date -Format 'yyyy-MM-dd HH:mm')"
Write-Host "PC      : $cpu, $ram GB RAM, $($os.Caption) $($os.Version)"
try {
    Get-PhysicalDisk | ForEach-Object { Write-Host ("Disk    : {0} ({1}, {2})" -f $_.FriendlyName, $_.MediaType, $_.BusType) }
} catch { }
Write-Host ("Source  : {0}  ({1:N0} files, {2:N1} MB)" -f $Source, $srcFiles, ($srcBytes / 1e6))
Write-Host "Target  : $Target"
Write-Host ("Cache   : {0}" -f $(if ($RamMapPath) { 'cold (RAMMap -Et before each run)' } else { 'warm (no cache flush)' }))
Write-Host "Tools   : $($active -join ', ')   Runs: $Runs   Pause: $PauseSeconds s   Flush: $(if ($Flush) { 'yes' } else { 'no' })"
Write-Host ""

# ---------- run ----------
$times = @{}
$flushes = @{}
$status = @{}
foreach ($t in $active) {
    $times[$t] = New-Object System.Collections.Generic.List[double]
    $flushes[$t] = New-Object System.Collections.Generic.List[double]
    $status[$t] = 'OK'
}

for ($r = 1; $r -le $Runs; $r++) {
    foreach ($t in $active) {
        Clear-Run
        if ($RamMapPath) { & $RamMapPath -accepteula -Et | Out-Null; Start-Sleep -Milliseconds 500 }
        if ($PauseSeconds -gt 0) { Start-Sleep -Seconds $PauseSeconds }
        $script:toolNote = $null
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $fsec = 0.0
        try {
            $out = Invoke-Tool $t
            $sw.Stop()
            if ($Flush -and (Test-Path -LiteralPath $out)) {
                $fw = [System.Diagnostics.Stopwatch]::StartNew()
                [DarterFlush]::Tree($out)
                $fw.Stop()
                $fsec = $fw.Elapsed.TotalSeconds
            }
            $check = Test-Copy $out
        } catch {
            $sw.Stop()
            $check = "error: $($_.Exception.Message)"
        }
        $sec = $sw.Elapsed.TotalSeconds
        $times[$t].Add($sec)
        $flushes[$t].Add($fsec)
        if ($check -eq 'OK' -and $script:toolNote) { $check = "OK ($($script:toolNote))" }
        if ($check -ne 'OK') { $status[$t] = $check }
        $fnote = if ($Flush) { " + flush {0:N2} s" -f $fsec } else { "" }
        Write-Host ("Run {0}/{1}  {2,-12} {3,8:N2} s{4}  {5}" -f $r, $Runs, $t, $sec, $fnote, $check)
    }
}
Clear-Run

# ---------- table ----------
function Get-Median([double[]]$v) {
    $s = $v | Sort-Object
    $m = [int][Math]::Floor($s.Count / 2)
    if ($s.Count % 2) { return $s[$m] } else { return ($s[$m - 1] + $s[$m]) / 2 }
}

$rows = foreach ($t in $active) {
    $v = $times[$t].ToArray()
    $med = Get-Median $v
    $row = [ordered]@{ Tool = $t }
    for ($i = 0; $i -lt $v.Count; $i++) { $row["Run$($i + 1)"] = [Math]::Round($v[$i], 2) }
    $row['Median_s'] = [Math]::Round($med, 2)
    if ($Flush) {
        $fl = $flushes[$t].ToArray()
        $sum = for ($i = 0; $i -lt $v.Count; $i++) { $v[$i] + $fl[$i] }
        $row['Flush_s'] = [Math]::Round((Get-Median $fl), 2)
        $row['OnDisk_s'] = [Math]::Round((Get-Median $sum), 2)
    }
    $row['MB_per_s'] = if ($med -gt 0) { [Math]::Round($srcBytes / 1e6 / $med, 1) } else { 0 }
    $row['Files_per_s'] = if ($med -gt 0) { [Math]::Round($srcFiles / $med, 0) } else { 0 }
    $row['Check'] = $status[$t]
    [pscustomobject]$row
}
$rows = $rows | Sort-Object Median_s
$rows | Format-Table -AutoSize

if (-not $Csv) { $Csv = Join-Path $PSScriptRoot ("bench-{0}-{1}.csv" -f (Split-Path $Source -Leaf), (Get-Date -Format 'yyyyMMdd-HHmm')) }
$rows | Export-Csv -LiteralPath $Csv -NoTypeInformation
Write-Host "Saved: $Csv"
