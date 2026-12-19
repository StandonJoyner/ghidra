param(
    # `-Db` is not usable: PowerShell already aliases `db` to `-Debug`.
    [Parameter(Mandatory)] [string]$Database,
    # Base table names, comma separated; every secondary index of each table is digested.
    [Parameter(Mandatory)] [string]$Tables,
    [string]$Evidence = '',
    [string]$Dbdump = '',
    # Directory that holds <ProjectName>.rep, as analyzeHeadless wants it.
    [string]$Project = '',
    [string]$ProjectName = 'p',
    [string]$Program = '',
    [string]$Headless = '',
    # PostScript that prints the DIGEST lines. TableRawDigest.java covers the index
    # backing tables; TableRawRowDigest.java covers non-long primary tables (the
    # byte/string-keyed ones, e.g. Calling Conventions and the 0x04 tables).
    [string]$TableScript = 'TableRawDigest.java',
    # Opt-in: serialize each index key with the production db.IndexField.write codec -- the
    # bytes the node stores (4-byte length prefix for a variable-length value, the value,
    # then the primary key; IndexField's 64-byte truncation included). Off by default so
    # LS-4/A12 oracles stay reproducible with the historical getBinaryData() composition.
    # Only TableRawDigest.java implements the `storedkeys` token.
    [switch]$StoredKeys,
    # Oracle file name written under -Evidence.
    [string]$OracleName = 'rawkey-oracle.txt'
)

# One command for the LS-4 M1 "raw keys read correctly" gate:
#   1. digest the tables with analyzeHeadless + $TableScript (TableRawDigest.java for
#      index backing tables, TableRawRowDigest.java for non-long primary tables);
#      `-StoredKeys` makes TableRawDigest use the production IndexField.write encoding
#      (the bytes the node stores) instead of the historical getBinaryData() composition;
#   2. drop zero-row digests - a table with no rows can not prove a reader;
#   3. run `dbdump <Db> --verify <oracle>` and keep its exit code;
#   4. write both inputs and the result under -Evidence.
#
# The comparison itself lives in Rust (dbdump --verify); this script only orchestrates and
# never decides pass/fail by matching text. The dbdump exit code is propagated verbatim.

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..\..')).Path
$Database = [IO.Path]::GetFullPath($Database)
if (-not (Test-Path -LiteralPath $Database)) { throw "database not found: $Database" }
if (-not $Dbdump) { $Dbdump = Join-Path $repo 'native\ghidra-native\target\release\dbdump.exe' }
if (-not (Test-Path -LiteralPath $Dbdump)) { throw "dbdump not found: $Dbdump (build it with cargo build --release)" }
if (-not $Project -or -not $Program) { throw "-Project and -Program are required to digest the Java oracle" }
$Project = [IO.Path]::GetFullPath($Project)
if (-not (Test-Path -LiteralPath $Project)) { throw "project directory not found: $Project" }
if (-not $Headless) { $Headless = Join-Path $repo 'Ghidra\RuntimeScripts\support\analyzeHeadless.bat' }
if (-not (Test-Path -LiteralPath $Headless)) { throw "analyzeHeadless not found: $Headless" }

function Quote([string]$v) {
    if ($v -match '\s' -and -not $v.StartsWith('"')) { return '"' + $v + '"' }
    return $v
}
function Write-Text([string]$Path, [string]$Text) {
    [IO.File]::WriteAllText($Path, $Text, (New-Object System.Text.UTF8Encoding($false)))
}

$scriptPath = Join-Path $repo 'Ghidra\Framework\DB\ghidra_scripts'
# The bare `storedkeys` token is the opt-in for the production IndexField.write encoding.
# It is appended as a separate script argument; when -StoredKeys is absent the argument
# string (and therefore every existing call site) is byte-for-byte what it was before.
$scriptArgs = @()
if ($StoredKeys) {
    if ($TableScript -ne 'TableRawDigest.java') {
        throw "-StoredKeys is only implemented by TableRawDigest.java (got $TableScript)"
    }
    $scriptArgs += 'storedkeys'
}
$scriptArgs += (Quote $Tables)
# -readOnly keeps the saved project from being rewritten; the digest below is only
# trustworthy if both sides read the same bytes, so the DB hash is checked afterwards.
$headlessArgs = @(
    (Quote $Project), $ProjectName, '-process', (Quote $Program), '-noanalysis', '-readOnly',
    '-scriptPath', (Quote $scriptPath), '-postScript', $TableScript
) + $scriptArgs
$dbBefore = (Get-FileHash -LiteralPath $Database -Algorithm SHA256).Hash
$pinfo = New-Object System.Diagnostics.ProcessStartInfo
$pinfo.FileName = $Headless
$pinfo.Arguments = ($headlessArgs -join ' ')
$pinfo.UseShellExecute = $false
$pinfo.RedirectStandardOutput = $true
$pinfo.RedirectStandardError = $true
$proc = [System.Diagnostics.Process]::Start($pinfo)
$so = $proc.StandardOutput.ReadToEndAsync()
$se = $proc.StandardError.ReadToEndAsync()
$proc.WaitForExit()
$headlessLog = $so.Result + $se.Result

if ($StoredKeys) {
    # analyzeHeadless can exit 0 even when a script threw, so the script's own verdict is the
    # gate: every requested table must have produced its digests (one column at a time), or
    # the run is a failure even if a few DIGEST lines were printed before the exception.
    $resultLines = @($headlessLog -split "`r?`n" | Where-Object { $_ -match 'RESULT: (PASS|FAIL)' })
    if (-not ($resultLines -match 'RESULT: PASS')) {
        throw ("TableRawDigest did not report RESULT: PASS (storedkeys must digest every " +
            "requested table and column); headless output:`n$headlessLog")
    }
}

$dbAfter = if (Test-Path -LiteralPath $Database) { (Get-FileHash -LiteralPath $Database -Algorithm SHA256).Hash } else { '' }
if ($dbAfter -ne $dbBefore) {
    throw ("the Java pass changed $Database (hash $dbBefore -> '$dbAfter'): a saved program rewrote the " +
        "database, so the two digests would describe different bytes. Run the oracle on a copy of the project.")
}

$digestLines = @($headlessLog -split "`r?`n" | Where-Object { $_ -match 'DIGEST ' } |
    ForEach-Object { if ($_ -match '(DIGEST .+?)\s*\((?:[\w$]+\.java):\d+\)\s*$') { $Matches[1] } elseif ($_ -match '(DIGEST .+)$') { $Matches[1].Trim() } })
$digestLines = @($digestLines | Where-Object { $_ })
if (-not $digestLines) { throw "$TableScript produced no DIGEST line; see headless output`n$headlessLog" }
$kept = @($digestLines | Where-Object { $_ -notmatch 'count=0 ' })
$dropped = @($digestLines | Where-Object { $_ -match 'count=0 ' })
if (-not $kept) { throw "every index digest has count=0, nothing to verify`n$headlessLog" }

$oracle = Join-Path ([IO.Path]::GetTempPath()) ("rawkey-oracle-" + [guid]::NewGuid().ToString('N') + '.txt')
# A digest is only comparable with the database file it was produced from: a fresh import
# of the same corpus is a different file, and some keys embed wall-clock values. Stamp the
# oracle so `dbdump --verify` refuses a foreign database instead of reporting reader
# failures that are really mixing.
$dbSha = (Get-FileHash -LiteralPath $Database -Algorithm SHA256).Hash
# bytes + FNV-1a of the whole file, taken from dbdump itself so there is one implementation.
$identity = (& $Dbdump $Database --identity 2>$null | Out-String).Trim()
if ($identity -notmatch '^IDENTITY basename=(\S+) bytes=(\d+) fnv=([0-9a-f]{16})$') {
    $message = "dbdump --identity did not report the database fingerprint: '$identity'. " +
        "Rebuild it with cargo build --release in native\ghidra-native."
    throw $message
}
$dbBytes = $Matches[2]
# `storedkeys=1` is an unknown provenance key to dbdump's parser (ignored), so it
# self-describes the oracle without breaking older readers.
$provenanceMode = if ($StoredKeys) { ' storedkeys=1' } else { '' }
$provenance = ($identity -replace '^IDENTITY ', '# db ') +
    " sha256=$dbSha produced=$([DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')) " +
    "by=$([IO.Path]::GetFileName($PSCommandPath))" + $provenanceMode
Write-Text $oracle ($provenance + "`r`n" + ($kept -join "`r`n") + "`r`n")

$pinfo = New-Object System.Diagnostics.ProcessStartInfo
$pinfo.FileName = $Dbdump
$pinfo.Arguments = ((Quote $Database) + ' --verify ' + (Quote $oracle))
$pinfo.UseShellExecute = $false
$pinfo.RedirectStandardOutput = $true
$pinfo.RedirectStandardError = $true
$proc = [System.Diagnostics.Process]::Start($pinfo)
$so = $proc.StandardOutput.ReadToEndAsync()
$se = $proc.StandardError.ReadToEndAsync()
$proc.WaitForExit()
$stdout = $so.Result
$stderr = $se.Result
$code = $proc.ExitCode

if ($dbSha -and $stdout -notmatch [regex]::Escape($dbSha)) {
    $message = "dbdump did not report the oracle's database sha256 ($dbSha), so its " +
        "provenance check did not run and a foreign database could be reported as a " +
        "failure. Rebuild it with cargo build --release in native\ghidra-native.`n$stdout"
    throw $message
}
if ($Evidence) {
    # A relative -Evidence is relative to the repository, not to whatever directory the
    # caller's shell happens to be in.
    if (-not [IO.Path]::IsPathRooted($Evidence)) { $Evidence = Join-Path $repo $Evidence }
    $Evidence = [IO.Path]::GetFullPath($Evidence)
    New-Item -ItemType Directory -Force -Path $Evidence | Out-Null
    Copy-Item -LiteralPath $oracle -Destination (Join-Path $Evidence $OracleName) -Force
    $report = @()
    $report += "db: $Database"
    $report += "db-sha256: $dbSha"
    $report += "db-bytes: $dbBytes"
    $report += "tables: $Tables"
    $report += "table-script: $TableScript"
    if ($StoredKeys) {
        # Only present in the opt-in mode, so an old call site's verify.txt stays unchanged.
        $report += "stored-keys: 1"
        $report += "headless: $($headlessArgs -join ' ')"
    }
    $report += "dbdump: $Dbdump"
    $report += "command: $($pinfo.Arguments)"
    $report += "oracle digests: $($kept.Count) kept, $($dropped.Count) dropped for count=0"
    foreach ($line in $dropped) { $report += "dropped: $line" }
    $report += "exit: $code"
    $report += ''
    $report += '-- stdout --'
    $report += $stdout.TrimEnd()
    $report += '-- stderr --'
    $report += $stderr.TrimEnd()
    $report += '-- headless --'
    $report += $headlessLog.TrimEnd()
    Write-Text (Join-Path $Evidence 'verify.txt') (($report -join "`r`n") + "`r`n")
}

Write-Host $stdout.TrimEnd()
if ($stderr) { [Console]::Error.WriteLine($stderr.TrimEnd()) }
if ($Evidence) { Write-Host "evidence: $Evidence" }
exit $code
