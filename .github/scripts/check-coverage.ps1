[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$JsonPath,

    [string]$RepoRoot = $(if ($env:GITHUB_WORKSPACE) { $env:GITHUB_WORKSPACE } else { (Get-Location).Path }),

    [string]$SummaryPath = $env:GITHUB_STEP_SUMMARY,

    [double]$OverallMinPercent = 85.0,
    [double]$CoreMinPercent = 90.0,
    [double]$UiMinPercent = 80.0
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$invariant = [System.Globalization.CultureInfo]::InvariantCulture

# Explicit exclusion list for entrypoints, test-only helpers, and thin OS / Win32 FFI adapters.
# Keep pure logic in monitored parent modules so every excluded file stays a thin OS boundary.
$excludedEntries = @(
    [pscustomobject]@{
        Path     = 'crates/kura/src/main.rs'
        Category = 'Entrypoint'
        Reason   = 'Application binary entrypoint'
        Found    = $false
        Covered  = [long]0
        Count    = [long]0
    }
    [pscustomobject]@{
        Path     = 'crates/kura/src/ui/test_helpers.rs'
        Category = 'Test harness'
        Reason   = 'Test-only UI fixture helpers'
        Found    = $false
        Covered  = [long]0
        Count    = [long]0
    }
    [pscustomobject]@{
        Path     = 'crates/kura-core/src/clipboard/win32.rs'
        Category = 'Win32 FFI'
        Reason   = 'Thin Win32 clipboard adapter (pure DROPFILES logic lives in clipboard.rs)'
        Found    = $false
        Covered  = [long]0
        Count    = [long]0
    }
    [pscustomobject]@{
        Path     = 'crates/kura-core/src/file_icon/win32.rs'
        Category = 'Win32 FFI'
        Reason   = 'Thin Win32 Shell/GDI icon adapter (pure pixel logic lives in file_icon.rs)'
        Found    = $false
        Covered  = [long]0
        Count    = [long]0
    }
    [pscustomobject]@{
        Path     = 'crates/kura-core/src/fs/recycle_bin.rs'
        Category = 'COM/Shell'
        Reason   = 'Thin Windows COM IFileOperation Recycle Bin adapter'
        Found    = $false
        Covered  = [long]0
        Count    = [long]0
    }
    [pscustomobject]@{
        Path     = 'crates/kura/src/ui/drive_watcher/win32.rs'
        Category = 'Win32 FFI'
        Reason   = 'Thin Win32 WM_DEVICECHANGE message-loop adapter (debounce logic lives in drive_watcher.rs)'
        Found    = $false
        Covered  = [long]0
        Count    = [long]0
    }
)

$layerRules = @(
    @{ Prefix = 'crates/kura-core/'; Layer = 'kura-core'; MinPercent = $CoreMinPercent }
    @{ Prefix = 'crates/kura/src/ui/'; Layer = 'ui'; MinPercent = $UiMinPercent }
)

function Format-Percent([double]$Value) {
    return $Value.ToString('0.00', $invariant)
}

function Format-Threshold([double]$Value) {
    return $Value.ToString('0.##', $invariant)
}

function ConvertTo-RepoRelativePath([string]$FilePath, [string]$NormalizedRoot) {
    if ([string]::IsNullOrWhiteSpace($FilePath)) {
        return $null
    }

    $normalized = $FilePath.Replace('\', '/')

    if (-not [string]::IsNullOrWhiteSpace($NormalizedRoot)) {
        $rootPrefix = "$NormalizedRoot/"
        if ($normalized.StartsWith($rootPrefix, [System.StringComparison]::OrdinalIgnoreCase)) {
            $normalized = $normalized.Substring($rootPrefix.Length)
        }
    }

    while ($normalized.StartsWith('./', [System.StringComparison]::Ordinal)) {
        $normalized = $normalized.Substring(2)
    }

    # Skip files outside the repository root (still absolute after stripping RepoRoot).
    if ($normalized -match '^[A-Za-z]:/' -or $normalized.StartsWith('/', [System.StringComparison]::Ordinal)) {
        return $null
    }

    return $normalized
}

if (-not (Test-Path -LiteralPath $JsonPath)) {
    Write-Output "::error title=Coverage report missing::Coverage JSON file not found: $JsonPath"
    exit 1
}

try {
    $report = Get-Content -LiteralPath $JsonPath -Raw -Encoding utf8 | ConvertFrom-Json
}
catch {
    Write-Output "::error title=Invalid coverage JSON::Failed to parse coverage JSON ($JsonPath): $($_.Exception.Message)"
    exit 1
}

if ($null -eq $report -or $null -eq $report.PSObject.Properties['data'] -or @($report.data).Count -eq 0) {
    Write-Output '::error title=Coverage data empty::Coverage JSON contains no data entries.'
    exit 1
}

$normalizedRoot = if ([string]::IsNullOrWhiteSpace($RepoRoot)) {
    ''
}
else {
    $RepoRoot.Replace('\', '/').TrimEnd('/')
}

$totalLines = [long]0
$coveredLines = [long]0
$warnings = [System.Collections.Generic.List[object]]::new()

foreach ($entry in @($report.data)) {
    if ($null -eq $entry -or $null -eq $entry.PSObject.Properties['files']) {
        continue
    }

    foreach ($file in @($entry.files)) {
        $relPath = ConvertTo-RepoRelativePath -FilePath ([string]$file.filename) -NormalizedRoot $normalizedRoot
        if ($null -eq $relPath) {
            continue
        }

        $lineSummary = $file.summary.lines
        $lineCount = [long]$lineSummary.count
        $lineCovered = [long]$lineSummary.covered

        $matchedExclusion = $null
        foreach ($excluded in $excludedEntries) {
            if ([string]::Equals($relPath, $excluded.Path, [System.StringComparison]::OrdinalIgnoreCase)) {
                $matchedExclusion = $excluded
                break
            }
        }
        if ($null -ne $matchedExclusion) {
            $matchedExclusion.Found = $true
            $matchedExclusion.Covered += $lineCovered
            $matchedExclusion.Count += $lineCount
            continue
        }

        $totalLines += $lineCount
        $coveredLines += $lineCovered

        if ($lineCount -le 0) {
            continue
        }

        $filePercent = ($lineCovered / [double]$lineCount) * 100.0

        foreach ($rule in $layerRules) {
            if ($relPath.StartsWith($rule.Prefix, [System.StringComparison]::OrdinalIgnoreCase)) {
                if ($filePercent -lt $rule.MinPercent) {
                    $pctStr = Format-Percent $filePercent
                    $thresholdStr = Format-Threshold $rule.MinPercent
                    Write-Output "::warning file=$relPath,title=Coverage below layer advisory threshold::$relPath line coverage is $pctStr% ($lineCovered/$lineCount lines), below the $($rule.Layer) advisory threshold of $thresholdStr% (review spec coverage or OS/FFI boundaries; do not add padding tests)."
                    $warnings.Add([pscustomobject]@{
                        File      = $relPath
                        Layer     = $rule.Layer
                        Covered   = $lineCovered
                        Count     = $lineCount
                        Percent   = $filePercent
                        Threshold = $rule.MinPercent
                    })
                }
                break
            }
        }
    }
}

if ($totalLines -le 0) {
    Write-Output '::error title=Coverage data empty::No instrumented lines found in coverage report after exclusions.'
    exit 1
}

$overallPercent = ($coveredLines / [double]$totalLines) * 100.0
$overallPassed = $overallPercent -ge $OverallMinPercent
$overallPctStr = Format-Percent $overallPercent
$overallMinStr = Format-Threshold $OverallMinPercent
$coreMinStr = Format-Threshold $CoreMinPercent
$uiMinStr = Format-Threshold $UiMinPercent
$sortedWarnings = @($warnings | Sort-Object -Property Percent, File)

$statusLabel = if ($overallPassed) { 'Passed' } else { 'Failed' }
$statusIcon = if ($overallPassed) { '✅' } else { '❌' }

Write-Output "Overall line coverage (monitored files; $($excludedEntries.Count) excluded): $overallPctStr% ($coveredLines/$totalLines lines) - $statusLabel (threshold: >= $overallMinStr%)"
Write-Output "Layer advisory checks (crates/kura-core/ >= $coreMinStr%, crates/kura/src/ui/ >= $uiMinStr%): $($sortedWarnings.Count) warning(s)"

$summaryLines = [System.Collections.Generic.List[string]]::new()
$summaryLines.Add('')
$summaryLines.Add('### Coverage Gate & Layer Checks')
$summaryLines.Add('')
$summaryLines.Add("- **Overall line coverage** (monitored files; $($excludedEntries.Count) excluded): **$overallPctStr%** ($coveredLines / $totalLines lines) — $statusIcon $statusLabel (threshold: >= $overallMinStr%)")
$summaryLines.Add("- **Layer advisory checks** (``crates/kura-core/`` >= $coreMinStr%, ``crates/kura/src/ui/`` >= $uiMinStr%): **$($sortedWarnings.Count) warning(s)** — advisory signal to review specification coverage or OS/FFI boundaries (not a target for padding tests)")

if ($sortedWarnings.Count -gt 0) {
    $summaryLines.Add('')
    $summaryLines.Add('| File | Layer | Lines | Coverage | Advisory Threshold |')
    $summaryLines.Add('| --- | --- | ---: | ---: | ---: |')
    foreach ($w in $sortedWarnings) {
        $wPctStr = Format-Percent $w.Percent
        $wThresholdStr = Format-Threshold $w.Threshold
        $summaryLines.Add("| ``$($w.File)`` | ``$($w.Layer)`` | $($w.Covered) / $($w.Count) | $wPctStr% | $wThresholdStr% |")
    }
}

$summaryLines.Add('')
$summaryLines.Add('<details>')
$summaryLines.Add("<summary>Excluded files ($($excludedEntries.Count))</summary>")
$summaryLines.Add('')
$summaryLines.Add('| File | Category | Lines | Coverage | Reason |')
$summaryLines.Add('| --- | --- | ---: | ---: | --- |')
foreach ($ex in $excludedEntries) {
    if ($ex.Found -and $ex.Count -gt 0) {
        $exPctStr = "$(Format-Percent (($ex.Covered / [double]$ex.Count) * 100.0))%"
        $exLinesStr = "$($ex.Covered) / $($ex.Count)"
    }
    elseif ($ex.Found) {
        $exPctStr = '-'
        $exLinesStr = '0 / 0'
    }
    else {
        $exPctStr = 'N/A'
        $exLinesStr = '-'
    }
    $summaryLines.Add("| ``$($ex.Path)`` | $($ex.Category) | $exLinesStr | $exPctStr | $($ex.Reason) |")
}
$summaryLines.Add('')
$summaryLines.Add('</details>')

if (-not [string]::IsNullOrWhiteSpace($SummaryPath)) {
    $summaryLines | Out-File -FilePath $SummaryPath -Append -Encoding utf8
}

if (-not $overallPassed) {
    Write-Output "::error title=Coverage below overall threshold::Workspace line coverage is $overallPctStr% ($coveredLines/$totalLines lines), below the minimum threshold of $overallMinStr%."
    exit 1
}

exit 0
