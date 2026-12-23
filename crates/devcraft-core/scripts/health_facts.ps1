# Read-only facts for devcraft_core::health, printed as one JSON object.
# Nothing here writes: no registry, environment, disk or event log change.
# A part that cannot be read lands in "errors"; the others still answer.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
$errors = @{}

function Read-PathValue($hive, $subKey) {
    $key = $hive.OpenSubKey($subKey)
    if ($null -eq $key) { throw "registry key not found: $subKey" }
    try {
        $raw = $key.GetValue('Path', $null, 'DoNotExpandEnvironmentNames')
        if ($null -eq $raw) { return @{ expanded = ''; expandable = $false } }
        $expandable = $key.GetValueKind('Path') -eq 'ExpandString'
        # Windows expands REG_EXPAND_SZ only; a %VAR% in a REG_SZ value stays as text.
        $expanded = if ($expandable) { [Environment]::ExpandEnvironmentVariables([string]$raw) } else { [string]$raw }
        return @{ expanded = $expanded; expandable = $expandable }
    } finally { $key.Close() }
}

$path = $null
try {
    $path = @{
        machine = Read-PathValue ([Microsoft.Win32.Registry]::LocalMachine) 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
        user    = Read-PathValue ([Microsoft.Win32.Registry]::CurrentUser) 'Environment'
    }
} catch { $errors.path = $_.Exception.Message }

# The environment Explorer would build on its next refresh. The second argument is
# FALSE, so Windows returns the block and does not apply it.
$explorerPath = $null
try {
    Add-Type -Namespace DevCraft -Name ExplorerEnv -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("shell32.dll")]
public static extern bool RegenerateUserEnvironment(out System.IntPtr block, bool setCurrent);
[System.Runtime.InteropServices.DllImport("userenv.dll")]
public static extern bool DestroyEnvironmentBlock(System.IntPtr block);
'@
    $block = [IntPtr]::Zero
    if (-not [DevCraft.ExplorerEnv]::RegenerateUserEnvironment([ref]$block, $false) -or $block -eq [IntPtr]::Zero) {
        throw 'RegenerateUserEnvironment returned nothing'
    }
    $at = $block
    while ($true) {
        $line = [System.Runtime.InteropServices.Marshal]::PtrToStringUni($at)
        if ([string]::IsNullOrEmpty($line)) { break }
        if ($line -like 'Path=*') { $explorerPath = $line.Substring(5) }
        $at = [IntPtr]($at.ToInt64() + 2 * ($line.Length + 1))
    }
    [void][DevCraft.ExplorerEnv]::DestroyEnvironmentBlock($block)
    if ($null -eq $explorerPath) { $explorerPath = '' }
} catch { $errors.explorer = $_.Exception.Message }

# Which letters have a partition behind them, and on which disk. Google Drive and subst
# letters have none and report the numbers of another drive.
$letters = @{}
$linked = $null
try {
    foreach ($link in Get-CimInstance Win32_LogicalDiskToPartition) {
        if ($link.Antecedent.DeviceID -match '#(\d+)') {
            $letters[$Matches[1]] = @($letters[$Matches[1]] | Where-Object { $_ }) + $link.Dependent.DeviceID.Substring(0, 1)
        }
    }
    $linked = @($letters.Values | ForEach-Object { $_ })
} catch { $errors.partitions = $_.Exception.Message }

$drives = $null
try {
    $drives = @([IO.DriveInfo]::GetDrives() | Where-Object { $_.DriveType -eq 'Fixed' -and $_.IsReady } | ForEach-Object {
        $letter = $_.Name.Substring(0, 1)
        @{
            letter = $letter; label = [string]$_.VolumeLabel; total = $_.TotalSize; free = $_.AvailableFreeSpace
            partition = if ($linked) { $linked -contains $letter } else { $null }
        }
    })
} catch { $errors.drives = $_.Exception.Message }

$memory = $null
try {
    $os = Get-CimInstance Win32_OperatingSystem
    $memory = @{
        total = [uint64]$os.TotalVisibleMemorySize * 1024
        available = [uint64]$os.FreePhysicalMemory * 1024
        commit_limit = [uint64]$os.TotalVirtualMemorySize * 1024
        commit_free = [uint64]$os.FreeVirtualMemory * 1024
    }
} catch { $errors.memory = $_.Exception.Message }

# 7 bad block, 11 controller error, 51 error during paging, 52 failure predicted,
# 153 IO retried, 154 hardware error.
$diskEvents = $null
try {
    $found = @()
    try {
        $found = @(Get-WinEvent -FilterHashtable @{ LogName = 'System'; ProviderName = 'disk'; Id = 7, 11, 51, 52, 153, 154; StartTime = (Get-Date).AddDays(-7) } -MaxEvents 1000)
    } catch { if ($_.FullyQualifiedErrorId -notlike 'NoMatchingEventsFound*') { throw } }
    $diskEvents = @($found | Group-Object { $number = if ("$($_.Properties[0].Value) $($_.Message)" -match '(?i)(?:harddisk|disk )(\d+)') { $Matches[1] } else { '' }; "$number|$($_.Id)" } | ForEach-Object {
        $number, $id = $_.Name -split '\|'
        @{
            disk = if ($number) { [int]$number } else { $null }
            id = [int]$id
            count = $_.Count
            last = ($_.Group | Sort-Object TimeCreated | Select-Object -Last 1).TimeCreated.ToString('yyyy-MM-dd HH:mm')
            letters = @($letters[$number] | Where-Object { $_ })
        }
    })
} catch { $errors.disk_events = $_.Exception.Message }

ConvertTo-Json -Compress -Depth 6 -InputObject @{
    path = $path; explorer_path = $explorerPath; drives = $drives; memory = $memory; disk_events = $diskEvents; errors = $errors
}
