param([Parameter(Mandatory)][string]$Label,[switch]$Resume)
$ErrorActionPreference='Stop'
$exe=(Resolve-Path "./target/release/packetkite.exe").Path
$dir="measurements/$Label"
New-Item -ItemType Directory -Force $dir | Out-Null
Get-FileHash $exe | Select-Object Algorithm,Hash,@{Name='Path';Expression={'target/release/packetkite.exe'}} | Format-List | Out-File "$dir/build.txt" -Encoding utf8
Get-ChildItem src -Recurse -Filter *.rs | Get-FileHash | ForEach-Object {"$($_.Hash) $($_.Path.Substring($PWD.Path.Length+1))"} | Add-Content "$dir/build.txt" -Encoding utf8
if(!$Resume) {
"mode,focus_us,second_us,scale" | Set-Content "$dir/launch.csv" -Encoding ascii
$modes=@("once")*21 + @("empty","label","idle")
} else {$modes=@("label","idle")}
foreach($mode in $modes){
    $env:KITE_PROBE=$mode
    $p=Start-Process $exe -PassThru -RedirectStandardOutput "$dir/frame.tmp" -WindowStyle Hidden
    for($i=0;$i -lt 250 -and !(Get-Content "$dir/frame.tmp");$i++){Start-Sleep -Milliseconds 20}
    $line=Get-Content "$dir/frame.tmp"
    if(!$line){throw "No timing from probe $mode"}
    "$mode,$line" | Add-Content "$dir/launch.csv" -Encoding ascii
    if($mode -ne "once"){
        Start-Sleep -Seconds 10
        $p.Refresh()
        $cpu=$p.TotalProcessorTime.TotalSeconds
        $watch=[Diagnostics.Stopwatch]::StartNew()
        $mem=Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($p.Id)"
        "$mode privateWS=$($mem.WorkingSetPrivate) totalWS=$($mem.WorkingSet) commit=$($mem.PrivateBytes) cpu_s=$cpu" | Add-Content "$dir/memory.txt" -Encoding ascii
        if($mode -eq "idle"){
            Start-Sleep -Milliseconds ([math]::Max(1,60000-[int]$watch.ElapsedMilliseconds))
            $p.Refresh()
            "end_cpu_s=$($p.TotalProcessorTime.TotalSeconds) interval_s=$($watch.Elapsed.TotalSeconds)" | Add-Content "$dir/memory.txt" -Encoding ascii
        }
    }
    if($mode -ne "once" -and !$p.HasExited){$p.Kill()}
    if(!$p.WaitForExit(25000)){throw "Probe timed out"}
}
Remove-Item Env:KITE_PROBE
