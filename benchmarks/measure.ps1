# NEXUS Ω real benchmark harness (Phase 11 slice, Windows host).
# Measures actual nexus-exec subprocess latency. No invented numbers:
# every sample is a real process spawn + wait on this machine.
param([int]$Samples = 15, [string]$Out = "benchmarks\results.json")
$ErrorActionPreference = "Stop"

$root = Split-Path $PSScriptRoot -Parent
if (-not [System.IO.Path]::IsPathRooted($Out)) { $Out = Join-Path $root $Out }
$bin = Join-Path $root "target\debug\nexus-exec.exe"
if (-not (Test-Path $bin)) { throw "build first: cargo build -p nexus-exec (expected $bin)" }
$ciu = "$env:TEMP\nexus-bench.ciu.json"
$j = Get-Content (Join-Path $root "examples\minimal.ciu.json") -Raw
$j = $j -replace '/bin/true','cmd.exe' -replace '"args": \[\]','"args": ["/c", "exit /b 0"]' -replace '"limit": 67108864','"limit": null'
Set-Content $ciu $j

function Measure-Nexus([scriptblock]$Body) {
    $s = [System.Collections.Generic.List[double]]::new()
    foreach ($i in 1..$Samples) {
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        & $Body | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "sample $i failed exit=$LASTEXITCODE" }
        $sw.Stop(); $s.Add($sw.Elapsed.TotalMilliseconds)
    }
    $sorted = @($s | Sort-Object)
    $median = $sorted[[int]($sorted.Count/2)]
    $p95 = $sorted[[Math]::Min($sorted.Count-1, [int]($sorted.Count*0.95))]
    $obj = [pscustomobject]@{ samples=$s.Count; median_ms=[Math]::Round($median,3); p95_ms=[Math]::Round($p95,3);
                       min_ms=[Math]::Round($sorted[0],3); max_ms=[Math]::Round($sorted[-1],3); raw_ms=@($s | ForEach-Object { [Math]::Round($_,3) }) }
    Write-Output -NoEnumerate $obj
}

$capMeasure = Measure-Nexus { & $bin capabilities }
$runMeasure = Measure-Nexus { & $bin run $ciu }
$result = [ordered]@{
    host = $env:COMPUTERNAME
    os = (Get-CimInstance Win32_OperatingSystem).Caption
    cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
    samples_requested = $Samples
    measured_at = (Get-Date).ToUniversalTime().ToString("o")
    nexus_exec_capabilities = $capMeasure
    nexus_exec_run_cmd_exit0 = $runMeasure
}
$result | ConvertTo-Json -Depth 6 | Set-Content $Out
$result | ConvertTo-Json -Depth 6
Write-Host "WROTE $Out"

