<#
.SYNOPSIS
  Creates the Darter benchmark test sets. / Darter benchmark test setlerini olusturur.

.DESCRIPTION
  A  : 100,000 files x 4 KB in 100 folders (pure per-file cost)
  B  : a real folder you choose (node_modules, Minecraft modpack...), copied in with -SetB
  C  : 1,000 files x 1 MB
  D  : 1 file x 10 GB (needs 10 GB free)
  E  : 5,000 files x 3-8 MB (about 27 GB; use -PhotoCount for fewer)
  F  : 10 files x 1 GB (needs 10 GB free)
  G  : 1 file x 4 GB (small enough for most SSD write caches)
  H  : 3 files x 1 GB (small version of F)
  M  : mixed, like a game folder: 2 x 1 GB, 20 x 100 MB, 300 x 1-8 MB, 5,000 x 4-64 KB (about 4.5 GB)
  N  : small version of M: 1 x 512 MB, 10 x 50 MB, 100 x 1-8 MB, 2,000 x 4-64 KB (about 1.5 GB)
  Content is random bytes with a fixed seed, so everyone gets the same sets.

.EXAMPLE
  .\gen-testsets.ps1 -Root D:\darter-bench
  .\gen-testsets.ps1 -Root D:\darter-bench -Sets A,C,D
  .\gen-testsets.ps1 -Root D:\darter-bench -Sets G,F,M
  .\gen-testsets.ps1 -Root D:\darter-bench -Sets B -SetB C:\code\myapp\node_modules
#>
param(
    [Parameter(Mandatory = $true)][string]$Root,
    [ValidateSet('A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'M', 'N')][string[]]$Sets = @('A', 'C'),
    [string]$SetB,
    [int]$PhotoCount = 5000
)
$ErrorActionPreference = 'Stop'
$rng = New-Object System.Random 42

function Write-RandomFile([string]$Path, [long]$Size, [byte[]]$Buf) {
    $fs = New-Object System.IO.FileStream($Path, [System.IO.FileMode]::Create, [System.IO.FileAccess]::Write, [System.IO.FileShare]::None, 1048576)
    try {
        $left = $Size
        $block = 0L
        while ($left -gt 0) {
            # Change the first 8 bytes of every block so blocks differ.
            [System.BitConverter]::GetBytes($block).CopyTo($Buf, 0)
            $n = [int][Math]::Min($left, [long]$Buf.Length)
            $fs.Write($Buf, 0, $n)
            $left -= $n
            $block++
        }
    }
    finally { $fs.Dispose() }
}

function Start-Set([string]$Name) {
    $dir = Join-Path $Root $Name
    if (Test-Path $dir) {
        Write-Host "Set $Name already exists at $dir, skipping (delete it to make it again)."
        return $null
    }
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    Write-Host "Making set $Name in $dir ..."
    return $dir
}

New-Item -ItemType Directory -Path $Root -Force | Out-Null
$sw = [System.Diagnostics.Stopwatch]::StartNew()

if ($Sets -contains 'A') {
    $dir = Start-Set 'A'
    if ($dir) {
        $buf = New-Object byte[] 4096
        for ($d = 0; $d -lt 100; $d++) {
            $sub = Join-Path $dir ('dir{0:D3}' -f $d)
            New-Item -ItemType Directory -Path $sub -Force | Out-Null
            for ($i = 0; $i -lt 1000; $i++) {
                $rng.NextBytes($buf)
                [System.IO.File]::WriteAllBytes((Join-Path $sub ('file{0:D4}.bin' -f $i)), $buf)
            }
            if (($d + 1) % 10 -eq 0) { Write-Host "  A: $(($d + 1) * 1000) / 100000 files" }
        }
    }
}

if ($Sets -contains 'B') {
    if (-not $SetB) {
        Write-Host "Set B needs -SetB <folder>: a real node_modules or modpack folder to copy in."
    }
    else {
        $dir = Start-Set 'B'
        if ($dir) {
            robocopy $SetB $dir /E /NFL /NDL /NJH /NJS /NP /R:0 /W:0 | Out-Null
            if ($LASTEXITCODE -ge 8) { throw "robocopy failed while making set B (code $LASTEXITCODE)" }
        }
    }
}

if ($Sets -contains 'C') {
    $dir = Start-Set 'C'
    if ($dir) {
        $buf = New-Object byte[] 1048576
        for ($i = 0; $i -lt 1000; $i++) {
            $rng.NextBytes($buf)
            [System.IO.File]::WriteAllBytes((Join-Path $dir ('file{0:D4}.bin' -f $i)), $buf)
        }
    }
}

if ($Sets -contains 'D') {
    $dir = Start-Set 'D'
    if ($dir) {
        $buf = New-Object byte[] (4MB)
        $rng.NextBytes($buf)
        Write-RandomFile (Join-Path $dir 'big-10GB.bin') (10GB) $buf
    }
}

if ($Sets -contains 'E') {
    $dir = Start-Set 'E'
    if ($dir) {
        $buf = New-Object byte[] (1MB)
        for ($i = 0; $i -lt $PhotoCount; $i++) {
            $rng.NextBytes($buf)
            $size = [long]$rng.Next(3MB, 8MB + 1)
            Write-RandomFile (Join-Path $dir ('IMG_{0:D5}.jpg' -f $i)) $size $buf
            if (($i + 1) % 500 -eq 0) { Write-Host "  E: $($i + 1) / $PhotoCount files" }
        }
    }
}

if ($Sets -contains 'F') {
    $dir = Start-Set 'F'
    if ($dir) {
        $buf = New-Object byte[] (4MB)
        $rng.NextBytes($buf)
        for ($i = 0; $i -lt 10; $i++) {
            Write-RandomFile (Join-Path $dir ('big-{0:D2}.bin' -f $i)) (1GB) $buf
            Write-Host "  F: $($i + 1) / 10 files"
        }
    }
}

if ($Sets -contains 'H') {
    $dir = Start-Set 'H'
    if ($dir) {
        $buf = New-Object byte[] (4MB)
        $rng.NextBytes($buf)
        for ($i = 0; $i -lt 3; $i++) {
            Write-RandomFile (Join-Path $dir ('big-{0:D2}.bin' -f $i)) (1GB) $buf
            Write-Host "  H: $($i + 1) / 3 files"
        }
    }
}

if ($Sets -contains 'G') {
    $dir = Start-Set 'G'
    if ($dir) {
        $buf = New-Object byte[] (4MB)
        $rng.NextBytes($buf)
        Write-RandomFile (Join-Path $dir 'big-4GB.bin') (4GB) $buf
    }
}

function New-MixedSet([string]$Name, [int]$Paks, [long]$PakSize, [int]$Videos, [long]$VideoSize, [int]$TexDirs, [int]$ScriptDirs) {
    $dir = Start-Set $Name
    if (-not $dir) { return }
    $buf = New-Object byte[] (4MB)
    $rng.NextBytes($buf)
    $big = Join-Path $dir 'archive'
    $mid = Join-Path $dir 'videos'
    New-Item -ItemType Directory -Path $big, $mid -Force | Out-Null
    for ($i = 0; $i -lt $Paks; $i++) { Write-RandomFile (Join-Path $big ('pak{0}.bin' -f $i)) $PakSize $buf }
    for ($i = 0; $i -lt $Videos; $i++) { Write-RandomFile (Join-Path $mid ('movie{0:D2}.bin' -f $i)) $VideoSize $buf }
    for ($d = 0; $d -lt $TexDirs; $d++) {
        $sub = Join-Path $dir ('textures\t{0}' -f $d)
        New-Item -ItemType Directory -Path $sub -Force | Out-Null
        for ($i = 0; $i -lt 30; $i++) {
            $size = [long]$rng.Next(1MB, 8MB + 1)
            Write-RandomFile (Join-Path $sub ('tex{0:D2}.bin' -f $i)) $size $buf
        }
    }
    $small = New-Object byte[] (64KB)
    for ($d = 0; $d -lt $ScriptDirs; $d++) {
        $sub = Join-Path $dir ('scripts\s{0:D2}' -f $d)
        New-Item -ItemType Directory -Path $sub -Force | Out-Null
        for ($i = 0; $i -lt 100; $i++) {
            $rng.NextBytes($small)
            $n = $rng.Next(4KB, 64KB + 1)
            $fs = [System.IO.File]::Create((Join-Path $sub ('f{0:D3}.lua' -f $i)))
            try { $fs.Write($small, 0, $n) } finally { $fs.Dispose() }
        }
    }
    Write-Host "  ${Name}: done"
}

if ($Sets -contains 'M') { New-MixedSet 'M' 2 (1GB) 20 (100MB) 10 50 }
if ($Sets -contains 'N') { New-MixedSet 'N' 1 (512MB) 10 (50MB) 4 20 }

Write-Host ("Done in {0:N1} s." -f $sw.Elapsed.TotalSeconds)
