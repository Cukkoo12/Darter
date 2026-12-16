# Adds or removes a folder in the current user's PATH (HKCU\Environment).
# Keeps %VARIABLES% in the other entries as they are.
param(
    [Parameter(Mandatory = $true)][ValidateSet('add', 'remove')][string]$Action,
    [Parameter(Mandatory = $true)][string]$Dir
)
$ErrorActionPreference = 'Stop'
$key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
try {
    $old = [string]$key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    $want = $Dir.TrimEnd('\')
    $keep = @($old -split ';' | Where-Object { $_ -ne '' -and $_.TrimEnd('\') -ine $want })
    if ($Action -eq 'add') { $keep += $want }
    $new = $keep -join ';'
    if ($new -ne $old) {
        if ($new -eq '') {
            $key.DeleteValue('Path', $false)
        } else {
            $key.SetValue('Path', $new, [Microsoft.Win32.RegistryValueKind]::ExpandString)
        }
    }
} finally {
    $key.Close()
}
