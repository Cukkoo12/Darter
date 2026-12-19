<#
.SYNOPSIS
  Alternating benchmark of Darter against robocopy and FastCopy (fcp.exe), same data,
  same machine. Each round runs every tool once; the starting tool rotates every round
  so no tool always goes first. Prints median / minimum / mean per tool, appends every
  run to a CSV file, and checks each tool's copy with `darter --check` (xxh3) on the
  first and the last round.

.EXAMPLE
  .\scripts\compare.ps1 -Src D:\bench\large -Dst E:\bench-out -Label 'large D to E' `
      -Darter .\target\release\darter.exe -FastCopy D:\tools\FastCopy\fcp.exe -Rounds 9 -Pause 10

  -Flush (for big files) flushes every copied file to the disk and counts that time, so a
  tool that leaves data in the Windows cache is not finished early; it also adds robocopy /J.
  Leave out -FastCopy to skip it. TeraCopy has no console version that waits for the
  copy to end, so it is not driven from here.
#>
param(
    [Parameter(Mandatory)][string]$Src,
    [Parameter(Mandatory)][string]$Dst,
    [Parameter(Mandatory)][string]$Darter,
    [string]$FastCopy,
    [string]$Label = (Split-Path $Src -Leaf),
    [string]$Csv,
    [int]$Rounds = 9,
    [int]$Pause = 0,
    [switch]$Flush
)
$ErrorActionPreference = 'Stop'

# Keep the computer awake while this runs (ends with the process).
Add-Type -Namespace Win -Name Power -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint f);'
[void][Win.Power]::SetThreadExecutionState([uint32]2147483649)   # ES_CONTINUOUS | ES_SYSTEM_REQUIRED

if ($Flush) {
    Add-Type -TypeDefinition @'
public static class CompareFlush {
    public static void Tree(string dir) {
        foreach (string f in System.IO.Directory.EnumerateFiles(dir, "*", System.IO.SearchOption.AllDirectories)) {
            using (var fs = new System.IO.FileStream(f, System.IO.FileMode.Open, System.IO.FileAccess.Write, System.IO.FileShare.ReadWrite)) { fs.Flush(true); }
        }
    }
}
'@
}

$Src = (Resolve-Path $Src).Path.TrimEnd('\')
$tools = [ordered]@{}
$tools['darter'] = { & $Darter $Src $Dst -q | Out-Null; $LASTEXITCODE -eq 0 }
$tools['robocopy /MT:8'] = { & robocopy $Src $Dst /E /MT:8 /NFL /NDL /NJH /NJS /NP | Out-Null; $LASTEXITCODE -lt 8 }
$tools['robocopy /MT:32'] = { & robocopy $Src $Dst /E /MT:32 /NFL /NDL /NJH /NJS /NP | Out-Null; $LASTEXITCODE -lt 8 }
if ($Flush) {
    $tools['robocopy /J'] = { & robocopy $Src $Dst /E /J /NFL /NDL /NJH /NJS /NP | Out-Null; $LASTEXITCODE -lt 8 }
}
if ($FastCopy) {
    $tools['FastCopy'] = { & $FastCopy /cmd=Diff /force_close "/to=$Dst\" "$Src\*" | Out-Null; $LASTEXITCODE -eq 0 }
}
$names = @($tools.Keys)
$times = @{}; foreach ($n in $names) { $times[$n] = New-Object System.Collections.Generic.List[double] }
$srcFiles = (Get-ChildItem $Src -Recurse -File | Measure-Object Length -Sum)
$mb = $srcFiles.Sum / 1MB
if ($Csv -and -not (Test-Path $Csv)) { 'label,round,tool,seconds,ok' | Set-Content $Csv }

for ($r = 1; $r -le $Rounds; $r++) {
    for ($k = 0; $k -lt $names.Count; $k++) {
        $n = $names[($k + $r - 1) % $names.Count]       # rotate the starting tool
        Remove-Item -Recurse -Force $Dst -ErrorAction SilentlyContinue
        if ($Pause -gt 0) { Start-Sleep -Seconds $Pause }
        $ok = $false
        $t = Measure-Command {
            $ok = [bool](& $tools[$n])
            if ($ok -and $Flush) { [CompareFlush]::Tree($Dst) }
        }
        if ($ok -and ($r -eq 1 -or $r -eq $Rounds)) {
            & $Darter $Src $Dst --check -q | Out-Null
            $ok = ($LASTEXITCODE -eq 0) -and ((Get-ChildItem $Dst -Recurse -File | Measure-Object).Count -eq $srcFiles.Count)
        }
        $s = [math]::Round($t.TotalSeconds, 2)
        if ($Csv) { '"{0}",{1},"{2}",{3},{4}' -f $Label, $r, $n, $s.ToString([cultureinfo]::InvariantCulture), $ok | Add-Content $Csv }
        if (-not $ok) { Write-Warning "round $r $n FAILED or differs from the source" }
        else { $times[$n].Add($s) }
    }
    Write-Host ("round {0}/{1} done" -f $r, $Rounds)
}
Remove-Item -Recurse -Force $Dst -ErrorAction SilentlyContinue

"{0}: {1:N0} files, {2:N0} MB, {3} rounds, alternating (start tool rotates){4}" -f $Label, $srcFiles.Count, $mb, $Rounds, $(if ($Flush) { ', times include flushing to disk' })
foreach ($n in $names) {
    $v = @($times[$n] | Sort-Object)
    if ($v.Count -eq 0) { '{0,-16} no valid runs' -f $n; continue }
    $median = if ($v.Count % 2) { $v[($v.Count - 1) / 2] } else { ($v[$v.Count / 2 - 1] + $v[$v.Count / 2]) / 2 }
    $mean = ($v | Measure-Object -Average).Average
    '{0,-16} median {1,8:N2} s  min {2,8:N2} s  mean {3,8:N2} s  {4,7:N0} MB/s  {5,6:N0} files/s  ({6} ok runs)' -f `
        $n, $median, $v[0], $mean, ($mb / $median), ($srcFiles.Count / $median), $v.Count
}
