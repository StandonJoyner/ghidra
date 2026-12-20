param(
    # Directory that holds <ProjectName>.gpr / .rep, as analyzeHeadless wants it.
    [Parameter(Mandatory)] [string]$SourceProject,
    [Parameter(Mandatory)] [string]$Program,
    [string]$ProjectName = 'ls8-m1',
    # Corpus tag (npp / node), used only for the evidence path and the report.
    [Parameter(Mandatory)] [string]$Tag,
    [Parameter(Mandatory)] [string]$Evidence,
    [string]$Dbdump = '',
    [string]$Headless = '',
    [string]$Dll = ''
)

# LS-8 M1 read-only pair (design §4.1 M1 / §4.3 evidence layout).
#
# Both legs open the SAME saved database read-only and differ only in the native
# switches:
#   java   -- every native switch off, the stock Java B+ trees
#   native -- nativeBufferMgr/nativeManaged/nativeTable/nativeL2IndexRow plus the
#             relocation classification switch on
#
# Per leg the script writes <Evidence>/<Tag>/<leg>/:
#   * read-trace.txt   -- RelocationReadTrace.java (five read entry points)
#   * rawkey-oracle.txt-- TableRawDigest.java storedkeys, index backing table
#   * verify.txt       -- dbdump --verify for the index oracle plus the main
#                         table digest (TableDigest.java) and its provenance
# Afterwards it diffs the two read traces and the two oracles. Pass/fail is
# decided by dbdump's exit code and by byte-identical traces, never by grepping
# prose; the script exits non-zero on any mismatch.

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..\..')).Path
$SourceProject = [IO.Path]::GetFullPath($SourceProject)
if (-not (Test-Path -LiteralPath $SourceProject)) { throw "project not found: $SourceProject" }
if (-not $Dbdump) { $Dbdump = Join-Path $repo 'native\ghidra-native\target\release\dbdump.exe' }
if (-not (Test-Path -LiteralPath $Dbdump)) {
    throw "dbdump not found: $Dbdump (cargo build --release --bin dbdump)"
}
if (-not $Headless) { $Headless = Join-Path $repo 'Ghidra\RuntimeScripts\support\analyzeHeadless.bat' }
if (-not (Test-Path -LiteralPath $Headless)) { throw "analyzeHeadless not found: $Headless" }
if (-not $Dll) { $Dll = Join-Path $repo 'Ghidra\Framework\DB\build\os\win_x86_64\ghidra_native.dll' }
if (-not (Test-Path -LiteralPath $Dll)) {
    throw "ghidra_native.dll not found: $Dll (run the native-table module build first)"
}
if (-not [IO.Path]::IsPathRooted($Evidence)) { $Evidence = Join-Path $repo $Evidence }
$Evidence = [IO.Path]::GetFullPath($Evidence)

$scriptPath = Join-Path $repo 'Ghidra\Framework\DB\ghidra_scripts'
$verifyIndex = Join-Path $repo 'docs\programdb\tools\verify-rawkey-read.ps1'
$tables = 'Relocations'
$indexTables = 'Relocations'   # every #N index of the named base table
$dbDir = Join-Path $SourceProject "$ProjectName.rep\idata\00\~00000000.db"
if (-not (Test-Path -LiteralPath $dbDir)) { throw "saved database directory missing: $dbDir" }
$database = (Get-ChildItem -LiteralPath $dbDir -Filter '*.gbf' |
    Sort-Object LastWriteTime | Select-Object -Last 1).FullName
if (-not $database) { throw "no .gbf under $dbDir" }
$dbSha = (Get-FileHash -LiteralPath $database -Algorithm SHA256).Hash
$dllSha = (Get-FileHash -LiteralPath $Dll -Algorithm SHA256).Hash.ToLowerInvariant()

function Quote([string]$v) {
    if ($v -match '\s' -and -not $v.StartsWith('"')) { return '"' + $v + '"' }
    return $v
}
function Write-Text([string]$Path, [string]$Text) {
    [IO.File]::WriteAllText($Path, $Text, (New-Object System.Text.UTF8Encoding($false)))
}
function Invoke-Process([string]$File, [string]$Arguments) {
    $pinfo = New-Object System.Diagnostics.ProcessStartInfo
    $pinfo.FileName = $File
    $pinfo.Arguments = $Arguments
    $pinfo.UseShellExecute = $false
    $pinfo.RedirectStandardOutput = $true
    $pinfo.RedirectStandardError = $true
    $proc = [System.Diagnostics.Process]::Start($pinfo)
    $so = $proc.StandardOutput.ReadToEndAsync()
    $se = $proc.StandardError.ReadToEndAsync()
    $proc.WaitForExit()
    return @{ Stdout = $so.Result; Stderr = $se.Result; ExitCode = $proc.ExitCode }
}
function Invoke-Headless([string[]]$ExtraArgs, [string]$LogName, [string]$LogDir) {
    $headlessArgs = @((Quote $SourceProject), $ProjectName, '-process', (Quote $Program),
        '-noanalysis', '-readOnly', '-scriptPath', (Quote $scriptPath)) + $ExtraArgs
    $result = Invoke-Process $Headless ($headlessArgs -join ' ')
    $log = Join-Path $LogDir ($LogName + '.log')
    Write-Text $log (($result.Stdout + $result.Stderr))
    $text = $result.Stdout + $result.Stderr
    if ($result.ExitCode -ne 0 -or $text -match 'REPORT SCRIPT ERROR|Open failed') {
        throw "headless failed exit=$($result.ExitCode) log=$log"
    }
    return $text
}
function Set-Leg([bool]$On) {
    $switches = "-Dghidra.db.nativeBufferMgr.enabled=$($On.ToString().ToLowerInvariant())" +
        " -Dghidra.db.nativeManaged.enabled=$($On.ToString().ToLowerInvariant())" +
        " -Dghidra.db.nativeTable.enabled=$($On.ToString().ToLowerInvariant())" +
        " -Dghidra.db.nativeL2IndexRow.enabled=$($On.ToString().ToLowerInvariant())" +
        " -Dghidra.db.nativeRelocationRowCodec.enabled=$($On.ToString().ToLowerInvariant())"
    $env:GHIDRA_JAVA_OPTIONS = "-Xmx6g --enable-native-access=ALL-UNNAMED" +
        " -Dghidra.db.nativeBufferMgr.dll=$Dll" +
        " -Dghidra.db.nativeManaged.dll=$Dll" +
        " -Dghidra.db.nativeTable.dll=$Dll" +
        " -Dghidra.db.native.buffers.dll=$Dll" +
        " " + $switches
    $env:GHIDRA_HEADLESS_MAXMEM = '6G'
}

function Run-Leg([string]$Leg, [bool]$Native, [string]$LegDir) {
    New-Item -ItemType Directory -Force -Path $LegDir | Out-Null
    Get-ChildItem -LiteralPath $LegDir -Filter '*.reloc-trace.txt' -ErrorAction SilentlyContinue |
        Remove-Item -Force
    Set-Leg $Native

    # 1) five read entry points, byte-identical across legs except the LEG line
    $traceLog = Invoke-Headless @('-postScript', 'RelocationReadTrace.java', (Quote $LegDir)) `
        ($Leg + '-trace') $LegDir
    $traceResult = @($traceLog -split "`r?`n" | Where-Object { $_ -match 'RESULT: (PASS|FAIL)' })
    if (-not ($traceResult -match 'RESULT: PASS')) {
        throw "RelocationReadTrace did not report RESULT: PASS on leg $Leg`n$traceLog"
    }
    foreach ($line in $traceResult) { Write-Host "$Leg trace: $line" }
    $traceFile = Get-ChildItem -LiteralPath $LegDir -Filter '*.reloc-trace.txt' |
        Select-Object -First 1
    if (-not $traceFile) { throw "leg $Leg produced no read-trace file" }
    Copy-Item -LiteralPath $traceFile.FullName -Destination (Join-Path $LegDir 'read-trace.txt') -Force

    # 2) index oracle + verify (TableRawDigest.java storedkeys -> dbdump --verify)
    $indexOut = & powershell -NoProfile -ExecutionPolicy Bypass -File $verifyIndex `
        -Database $database -Tables $indexTables -Project $SourceProject -ProjectName $ProjectName `
        -Program $Program -Evidence $LegDir -Dbdump $Dbdump -Headless $Headless -StoredKeys 2>&1 |
        Out-String
    $indexCode = $LASTEXITCODE
    Write-Text (Join-Path $LegDir 'verify-index.txt') $indexOut
    if ($indexCode -ne 0) { throw "index verify failed on leg $Leg (exit $indexCode); see verify-index.txt" }

    # 3) main table digest from the same JVM, then dbdump --verify against it
    $digestLog = Invoke-Headless @('-postScript', 'TableDigest.java', (Quote $tables)) `
        ($Leg + '-digest') $LegDir
    $digestLines = @($digestLog -split "`r?`n" | Where-Object { $_ -match 'DIGEST ' } |
        ForEach-Object { if ($_ -match '(DIGEST .+?)\s*\((?:[\w$]+\.java):\d+\)\s*$') { $Matches[1] } elseif ($_ -match '(DIGEST .+)$') { $Matches[1].Trim() } })
    $digestLines = @($digestLines | Where-Object { $_ })
    if (-not $digestLines) { throw "TableDigest.java produced no DIGEST line on leg $Leg`n$digestLog" }

    $identity = ((Invoke-Process $Dbdump ((Quote $database) + ' --identity')).Stdout).Trim()
    if ($identity -notmatch '^IDENTITY basename=(\S+) bytes=(\d+) fnv=([0-9a-f]{16})$') {
        throw "dbdump --identity did not report a fingerprint: '$identity'"
    }
    $dbBytes = $Matches[2]
    $oracle = Join-Path $LegDir 'main-oracle.txt'
    $provenance = ($identity -replace '^IDENTITY ', '# db ') + " sha256=$dbSha" +
        " produced=$([DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ'))" +
        " by=$([IO.Path]::GetFileName($PSCommandPath)) tag=$Tag leg=$Leg"
    Write-Text $oracle ($provenance + "`r`n" + ($digestLines -join "`r`n") + "`r`n")

    $main = Invoke-Process $Dbdump ((Quote $database) + ' --verify ' + (Quote $oracle))
    $report = @()
    $report += "tag: $Tag"
    $report += "leg: $Leg native=$Native"
    $report += "source-project: $SourceProject"
    $report += "database: $database"
    $report += "db-sha256: $dbSha"
    $report += "db-bytes: $dbBytes"
    $report += "corpus: $Tag"
    $report += "tables: $tables (+ $indexTables#N index)"
    $report += "dbdump: $Dbdump"
    $report += "dll-sha256: $dllSha"
    $report += "command: $($identity)"
    $report += "oracle digests: $($digestLines.Count) kept"
    $report += "exit: $($main.ExitCode)"
    $report += ''
    $report += '-- stdout --'
    $report += $main.Stdout.TrimEnd()
    $report += '-- stderr --'
    $report += $main.Stderr.TrimEnd()
    $report += '-- index leg --'
    $report += $indexOut.TrimEnd()
    Write-Text (Join-Path $LegDir 'verify.txt') (($report -join "`r`n") + "`r`n")

    Write-Host ($main.Stdout.TrimEnd())
    if ($main.ExitCode -ne 0) { throw "main table verify failed on leg $Leg (exit $($main.ExitCode))" }

    $legReport = @()
    $legReport += "tag: $Tag"
    $legReport += "leg: $Leg native=$Native"
    $legReport += "database: $database"
    $legReport += "db-sha256: $dbSha"
    $legReport += "dll-sha256: $dllSha"
    $legReport += "read-trace: RESULT PASS"
    $legReport += "main-verify-exit: $($main.ExitCode)"
    $legReport += "index-verify-exit: $indexCode"
    $legReport += "rawkey-oracle: rawkey-oracle.txt"
    $legReport += "read-trace-file: read-trace.txt"
    Write-Text (Join-Path $LegDir 'report.md') (($legReport -join "`r`n") + "`r`n")
    return $traceFile.FullName
}

$root = Join-Path $Evidence $Tag
$javaDir = Join-Path $root 'java'
$nativeDir = Join-Path $root 'native'
New-Item -ItemType Directory -Force -Path $javaDir, $nativeDir | Out-Null

try {
    $javaTrace = Run-Leg 'java' $false $javaDir
    $nativeTrace = Run-Leg 'native' $true $nativeDir

    # The legs must return the same sequence; line 1 is the only allowed delta.
    # Compare the text, not Compare-Object: the latter is set based and would
    # accept a pure reordering of the same rows.
    $javaBody = @((Get-Content -LiteralPath $javaTrace) | Select-Object -Skip 1)
    $nativeBody = @((Get-Content -LiteralPath $nativeTrace) | Select-Object -Skip 1)
    $sameTrace = (($javaBody -join "`n") -eq ($nativeBody -join "`n"))
    $diffFile = Join-Path $root 'read-trace-diff.txt'
    if ($sameTrace) {
        Write-Text $diffFile "read-trace: MATCH lines=$($javaBody.Count)`r`n"
    }
    else {
        $traceDiff = @(Compare-Object -ReferenceObject $javaBody -DifferenceObject $nativeBody)
        Write-Text $diffFile (($traceDiff |
            ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }) -join "`r`n")
    }

    # Provenance lines carry the leg name and a timestamp, so compare only the
    # DIGEST rows (still order-sensitive: join then compare).
    $javaOracle = Join-Path $javaDir 'rawkey-oracle.txt'
    $nativeOracle = Join-Path $nativeDir 'rawkey-oracle.txt'
    $javaDigest = @(Get-Content -LiteralPath $javaOracle | Where-Object { $_ -match '^DIGEST ' })
    $nativeDigest = @(Get-Content -LiteralPath $nativeOracle | Where-Object { $_ -match '^DIGEST ' })
    $sameOracle = (($javaDigest -join "`n") -eq ($nativeDigest -join "`n"))
    $oracleDiffFile = Join-Path $root 'oracle-diff.txt'
    if ($sameOracle) {
        Write-Text $oracleDiffFile "oracle: MATCH digests=$($javaDigest.Count)`r`n"
    }
    else {
        $oracleDiff = @(Compare-Object -ReferenceObject $javaDigest -DifferenceObject $nativeDigest)
        Write-Text $oracleDiffFile (($oracleDiff |
            ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }) -join "`r`n")
    }

    $sizes = "size java=$($javaBody.Count) native=$($nativeBody.Count)"
    if (-not $sameTrace) { throw "read traces differ; see $diffFile" }
    if (-not $sameOracle) { throw "rawkey oracles differ; see $oracleDiffFile" }

    $summary = @()
    $summary += "tag: $Tag"
    $summary += "database: $database"
    $summary += "db-sha256: $dbSha"
    $summary += "dll-sha256: $dllSha"
    $summary += "read-trace: MATCH ($sizes)"
    $summary += "rawkey-oracle: MATCH"
    $summary += 'RESULT: PASS'
    Write-Text (Join-Path $root 'report.md') (($summary -join "`r`n") + "`r`n")
    Write-Host ("LS-8 M1 pair PASS tag={0} {1}" -f $Tag, $sizes)
}
finally {
    Remove-Item Env:\GHIDRA_JAVA_OPTIONS -ErrorAction SilentlyContinue
    Remove-Item Env:\GHIDRA_HEADLESS_MAXMEM -ErrorAction SilentlyContinue
}
