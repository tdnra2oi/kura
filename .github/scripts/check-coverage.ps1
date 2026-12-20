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

$excludedFiles = @(
    'crates/kura/src/main.rs'
    'crates/kura/src/ui/test_helpers.rs'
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

        $isExcluded = $false
        foreach ($excluded in $excludedFiles) {
            if ([string]::Equals($relPath, $excluded, [System.StringComparison]::OrdinalIgnoreCase)) {
                $isExcluded = $true
                break
            }
        }
        if ($isExcluded) {
            continue
        }

        $lineSummary = $file.summary.lines
        $lineCount = [long]$lineSummary.count
        $lineCovered = [long]$lineSummary.covered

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
                    Write-Output "::warning file=$relPath,title=Coverage below layer threshold::$relPath line coverage is $pctStr% ($lineCovered/$lineCount lines), below the $($rule.Layer) threshold of $thresholdStr%."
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
$excludedDisplay = ($excludedFiles | ForEach-Object { "``$_``" }) -join ', '

Write-Output "Overall line coverage (excluding $($excludedFiles -join ', ')): $overallPctStr% ($coveredLines/$totalLines lines) - $statusLabel (threshold: >= $overallMinStr%)"
Write-Output "Layer soft checks (crates/kura-core/ >= $coreMinStr%, crates/kura/src/ui/ >= $uiMinStr%): $($sortedWarnings.Count) warning(s)"

$summaryLines = [System.Collections.Generic.List[string]]::new()
$summaryLines.Add('')
$summaryLines.Add('### Coverage Gate & Layer Checks')
$summaryLines.Add('')
$summaryLines.Add("- **Overall line coverage** (excluding $excludedDisplay): **$overallPctStr%** ($coveredLines / $totalLines lines) — $statusIcon $statusLabel (threshold: >= $overallMinStr%)")
$summaryLines.Add("- **Layer soft checks** (``crates/kura-core/`` >= $coreMinStr%, ``crates/kura/src/ui/`` >= $uiMinStr%): **$($sortedWarnings.Count) warning(s)**")

if ($sortedWarnings.Count -gt 0) {
    $summaryLines.Add('')
    $summaryLines.Add('| File | Layer | Lines | Coverage | Threshold |')
    $summaryLines.Add('| --- | --- | ---: | ---: | ---: |')
    foreach ($w in $sortedWarnings) {
        $wPctStr = Format-Percent $w.Percent
        $wThresholdStr = Format-Threshold $w.Threshold
        $summaryLines.Add("| ``$($w.File)`` | ``$($w.Layer)`` | $($w.Covered) / $($w.Count) | $wPctStr% | $wThresholdStr% |")
    }
}

if (-not [string]::IsNullOrWhiteSpace($SummaryPath)) {
    $summaryLines | Out-File -FilePath $SummaryPath -Append -Encoding utf8
}

if (-not $overallPassed) {
    Write-Output "::error title=Coverage below overall threshold::Workspace line coverage is $overallPctStr% ($coveredLines/$totalLines lines), below the minimum threshold of $overallMinStr%."
    exit 1
}

exit 0
