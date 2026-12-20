<#
.SYNOPSIS
    Reopen gate for the structure-root write-back: import once, reopen twice.

.DESCRIPTION
    `gn_mem_struct_add_block` / `gn_mem_struct_commit_roots` now publish the root
    each memory row table was left on, and the shell writes it into the master
    TableRecord. This script proves the consequence on a real corpus:

      1. import a binary with every native switch ON (the leg that used to leave
         the sub-block table root behind) and record the row counts;
      2. reopen the saved program read-only with every switch ON;
      3. reopen it read-only with only `nativeL2IndexRow` and
         `nativeRelocationRowCodec` OFF (buffer manager, managed slice and table
         engine stay on, i.e. the user's repro shape).

    A leg passes when the program opens (the probe script runs to the end), no
    block row is missing its sub-block rows, and the block/sub counts equal the
    import-time counts. Before the root write-back, legs 2 and 3 died in
    `MemoryBlockDBBase.refresh` on `Collections.sort(null)`.

.EXAMPLE
    .\run-ls1-reopen-roots.ps1 -Corpus 'C:\Windows\System32\notepad.exe'

    Writes docs/programdb/evidence/ls1-reopen-roots/<stamp>/ with one log per leg
    and summary.txt, and exits non-zero when a leg fails.
#>
param(
    [string]$Repo = 'D:\prog\github\ghidra',
    [string]$Corpus = 'C:\Windows\System32\notepad.exe',
    [string]$ProgramName = '',
    [string]$Evidence = '',
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'

$repo = (Resolve-Path -LiteralPath $Repo).Path
$headless = Join-Path $repo 'Ghidra\RuntimeScripts\support\analyzeHeadless.bat'
$dll = Join-Path $repo 'Ghidra\Framework\DB\build\os\win_x86_64\ghidra_native.dll'
$scriptPath = Join-Path $repo 'Ghidra\Framework\DB\ghidra_scripts'
$probe = Join-Path $scriptPath 'MemRowCounts.java'
if (-not $ProgramName) {
    $ProgramName = (Get-Item -LiteralPath $Corpus).Name
}
if (-not $Evidence) {
    $stamp = Get-Date -Format 'yyyyMMdd-HHmm'
    $Evidence = Join-Path $repo "docs\programdb\evidence\ls1-reopen-roots\$stamp"
}
$projectDir = Join-Path $repo 'build\ls1-reopen-roots'
$projectName = 'reopen'
New-Item -ItemType Directory -Force -Path $Evidence, $projectDir | Out-Null

foreach ($required in @($headless, $dll, $Corpus, $probe)) {
    if (-not (Test-Path -LiteralPath $required)) { throw "missing: $required" }
}

if (-not $SkipBuild) {
    Write-Host '== build (:DB:jar :SoftwareModeling:jar)'
    $buildLog = Join-Path $Evidence 'build.txt'
    Push-Location $repo
    $null = cmd.exe /d /c "gradlew.bat :DB:jar :SoftwareModeling:jar --offline > `"$buildLog`" 2>&1"
    $buildExit = $LASTEXITCODE
    Pop-Location
    if ($buildExit -ne 0) { throw "build failed, see $buildLog" }
    Write-Host '   ok'
}

# The two switches that have no product caller in this batch stay off in the
# third leg only; everything else is the native import shape.
$common = "-Xmx4g -Dghidra.db.nativeBufferMgr.dll=$dll -Dghidra.native.kernel.dll=$dll " +
    '--enable-native-access=ALL-UNNAMED -Dghidra.db.nativeBufferMgr.enabled=true ' +
    '-Dghidra.db.nativeManaged.enabled=true -Dghidra.db.nativeTable.enabled=true'
$allOn = "$common -Dghidra.db.nativeL2IndexRow.enabled=true " +
    '-Dghidra.db.nativeRelocationRowCodec.enabled=true'
$twoOff = "$common -Dghidra.db.nativeL2IndexRow.enabled=false " +
    '-Dghidra.db.nativeRelocationRowCodec.enabled=false'

$oldOptions = $env:GHIDRA_JAVA_OPTIONS
$hadOptions = Test-Path Env:\GHIDRA_JAVA_OPTIONS
$results = [ordered]@{}

function Invoke-Leg {
    param(
        [string]$Name,
        [string]$Options,
        [string]$Arguments
    )
    $env:GHIDRA_JAVA_OPTIONS = $Options
    $log = Join-Path $Evidence "$Name.txt"
    Write-Host "== $Name"
    Push-Location $repo
    $null = cmd.exe /d /c "`"$headless`" $Arguments -scriptPath `"$scriptPath`" " +
        "-postScript MemRowCounts.java > `"$log`" 2>&1"
    $exit = $LASTEXITCODE
    Pop-Location
    $line = Select-String -LiteralPath $log -Pattern '^MEMROW blocks=(\d+) subs=(\d+)' |
        Select-Object -First 1
    if (-not $line) {
        throw "$Name did not report MEMROW (exit $exit); see $log"
    }
    $results[$Name] = @{
        exit   = $exit
        blocks = [int]$line.Matches[0].Groups[1].Value
        subs   = [int]$line.Matches[0].Groups[2].Value
        text   = $line.Line
    }
    Write-Host ('   ' + $line.Line)
}

try {
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue `
        (Join-Path $projectDir "$projectName.rep"), (Join-Path $projectDir "$projectName.gpr")

    Invoke-Leg -Name 'import' -Options $allOn -Arguments `
        "`"$projectDir`" $projectName -import `"$Corpus`" -noanalysis"
    Invoke-Leg -Name 'reopen-all-on' -Options $allOn -Arguments `
        "`"$projectDir`" $projectName -process $ProgramName -noanalysis -readOnly"
    Invoke-Leg -Name 'reopen-two-off' -Options $twoOff -Arguments `
        "`"$projectDir`" $projectName -process $ProgramName -noanalysis -readOnly"
}
finally {
    if ($hadOptions) { $env:GHIDRA_JAVA_OPTIONS = $oldOptions }
    else { Remove-Item Env:\GHIDRA_JAVA_OPTIONS -ErrorAction SilentlyContinue }
}

$expected = $results['import']
$summary = New-Object System.Collections.ArrayList
$null = $summary.Add("corpus=$Corpus")
$null = $summary.Add("program=$ProgramName")
foreach ($name in $results.Keys) {
    $r = $results[$name]
    $null = $summary.Add(("{0}: exit={1} blocks={2} subs={3} :: {4}" -f `
        $name, $r.exit, $r.blocks, $r.subs, $r.text))
}
$failures = @()
foreach ($name in @('reopen-all-on', 'reopen-two-off')) {
    $r = $results[$name]
    if ($r.exit -ne 0) { $failures += "$name exit=$($r.exit)" }
    if ($r.blocks -ne $expected.blocks) {
        $failures += "$name blocks $($r.blocks) != import $($expected.blocks)"
    }
    if ($r.subs -ne $expected.subs) {
        $failures += "$name subs $($r.subs) != import $($expected.subs)"
    }
}
if ($failures.Count -gt 0) {
    $null = $summary.Add('RESULT FAIL: ' + ($failures -join '; '))
}
else {
    $null = $summary.Add('RESULT PASS: both reopens opened and matched the import counts')
}
$summary | Set-Content -LiteralPath (Join-Path $Evidence 'summary.txt')
$summary | ForEach-Object { Write-Host $_ }
if ($failures.Count -gt 0) { exit 1 }
