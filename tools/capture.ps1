# Build with --features review first. One isolated app framebuffer per launch.
$ErrorActionPreference='Stop'
New-Item -ItemType Directory -Force .local,measurements/screenshots | Out-Null
foreach($size in "1280","1024"){
    $env:KITE_SMALL=if($size -eq "1024"){"1"}else{$null}
    $env:KITE_TALL=if($size -eq "1280"){"1"}else{$null}
    foreach($theme in "light","dark"){
        $env:KITE_DARK=if($theme -eq "dark"){"1"}else{$null}
        foreach($scale in "1","1.25","1.5"){
            $env:KITE_SCALE=$scale
            $modes=@("populated")
            if($scale -eq "1"){$modes+="launch"}
            if($scale -eq "1.25" -and $size -eq "1024"){$modes+="conflict"}
            foreach($mode in $modes){
                $env:KITE_PROBE=$mode
                $p=Start-Process .\target\release\packetkite.exe -WindowStyle Hidden -PassThru -RedirectStandardError .local/shot-error.txt
                if(!$p.WaitForExit(12000)){throw "Capture timed out"}
                if((Get-Item .local/capture.png).LastWriteTime -lt $p.StartTime){throw "Missing capture"}
                $name="$mode-$size-$theme-$scale.png"
                Copy-Item .local/capture.png ".local/$name" -Force
                if(($size -eq "1280" -and $theme -eq "light" -and $scale -eq "1") -or ($mode -eq "conflict" -and $theme -eq "dark")){
                    Copy-Item .local/capture.png "measurements/screenshots/$name" -Force
                }
                Write-Output $name
            }
        }
    }
}
Remove-Item Env:KITE_PROBE,Env:KITE_DARK,Env:KITE_SCALE,Env:KITE_SMALL,Env:KITE_TALL -ErrorAction SilentlyContinue
