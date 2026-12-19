<#
.SYNOPSIS
  Alternating A/B benchmark for darter: every round runs every config once, in
  the same order, so drifts (SSD write cache, antivirus, thermal) hit all configs alike.
  Prints the median, the minimum and every run for each config.

.EXAMPLE
  .\scripts\ab.ps1 -Tree D:\bench\A -Out E:\bench-out -Rounds 9 -Configs @(
      'old|C:\old\darter.exe|',
      'new|C:\new\darter.exe|',
      'new j16|C:\new\darter.exe|-j 16')

  A config is  label|path to darter.exe|extra arguments  (arguments may be empty).
  -Pause waits that many seconds before each run (lets an SSD empty its write cache).
  -Verify also compares the result with `darter --check` after the first round.
#>
param(
    [Parameter(Mandatory)][string]$Tree,
    [Parameter(Mandatory)][string]$Out,
    [Parameter(Mandatory)][string[]]$Configs,
    [int]$Rounds = 9,
    [int]$Pause = 0,
    [switch]$Verify
)
$ErrorActionPreference = 'Stop'
# Keep the computer awake while this runs (ends with the process).
Add-Type -Namespace Win -Name Power -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint f);'
[void][Win.Power]::SetThreadExecutionState([uint32]2147483649)   # ES_CONTINUOUS | ES_SYSTEM_REQUIRED
$bytes = (Get-ChildItem $Tree -Recurse -File | Measure-Object Length -Sum).Sum
$list = foreach ($c in $Configs) {
    $p = $c -split '\|', 3
    [pscustomobject]@{ Label = $p[0]; Exe = $p[1]; Args = @(($p[2] -split '\s+') | Where-Object { $_ }) ; Times = @() }
}
for ($r = 1; $r -le $Rounds; $r++) {
    foreach ($c in $list) {
        Remove-Item -Recurse -Force $Out -ErrorAction SilentlyContinue
        if ($Pause -gt 0) { Start-Sleep -Seconds $Pause }
        $t = Measure-Command { & $c.Exe $Tree $Out @($c.Args) --json -q | Out-Null }
        if ($LASTEXITCODE -ne 0) { throw "$($c.Label) exited with $LASTEXITCODE" }
        if ($Verify -and $r -eq 1) {
            & $c.Exe $Tree $Out --check --json -q | Out-Null
            if ($LASTEXITCODE -ne 0) { throw "$($c.Label): result differs from the source" }
        }
        $c.Times += [math]::Round($t.TotalSeconds, 2)
    }
}
Remove-Item -Recurse -Force $Out -ErrorAction SilentlyContinue
'{0} ({1:N0} MB), {2} rounds, alternating' -f (Split-Path $Tree -Leaf), ($bytes / 1MB), $Rounds
$base = $null
foreach ($c in $list) {
    $v = $c.Times | Sort-Object
    $median = if ($v.Count % 2) { $v[($v.Count - 1) / 2] } else { ($v[$v.Count / 2 - 1] + $v[$v.Count / 2]) / 2 }
    if ($null -eq $base) { $base = $median }
    '{0,-22} median {1,7:N2} s  min {2,7:N2} s  {3,6:N0} MB/s  {4,6:P0} faster than first   runs: {5}' -f `
        $c.Label, $median, $v[0], ($bytes / 1MB / $median), (($base - $median) / $base), ($c.Times -join ' ')
}
