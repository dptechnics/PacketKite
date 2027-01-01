# Run only on a fresh GitHub-hosted Windows VM, never on a developer machine.
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_ACTIONS -ne 'true') {
    throw 'Disposable hosted runner required'
}
$installer = New-Object -ComObject WindowsInstaller.Installer
$family = '{A7554687-BD83-42E8-A808-82656091CC00}'
$dir = Join-Path $env:ProgramFiles PacketKite
$old = Join-Path $env:RUNNER_TEMP beta2.msi
$new = (Get-Item 'target/dist/*.msi').FullName
$before = [Environment]::GetEnvironmentVariable('Path', 'Machine')
if ((Test-Path $dir) -or $before -match 'PacketKite' -or @($installer.RelatedProducts($family) | Where-Object { $_ }).Count) {
    throw 'Existing installation'
}
function Invoke-Package([string]$Action, [string]$Package) {
    $result = Start-Process msiexec.exe -ArgumentList "$Action ""$Package"" /qn /norestart" -WindowStyle Hidden -PassThru -Wait
    if ($result.ExitCode -ne 0) { throw "Windows Installer returned $($result.ExitCode)" }
}
function Confirm-Installation {
    $products = @($installer.RelatedProducts($family) | Where-Object { $_ })
    if ($products.Count -ne 1) { throw 'Expected one product registration' }
    $path = [Environment]::GetEnvironmentVariable('Path', 'Machine')
    if (@($path.Split(';') | Where-Object { $_.TrimEnd('\') -eq $dir }).Count -ne 1) {
        throw 'Expected one PATH entry'
    }
    foreach ($exe in 'packetkite.exe', 'kite.exe') {
        if ((Get-FileHash "$dir\$exe").Hash -ne (Get-FileHash "target/release/$exe").Hash) {
            throw "Unexpected installed file $exe"
        }
    }
}
Invoke-WebRequest -Uri 'https://github.com/dptechnics/PacketKite/releases/download/v0.1.0-beta.2/packetkite-0.1.0-beta.2-windows-x86_64.msi' -OutFile $old
if ((Get-FileHash $old).Hash -ne 'dcb97f9170e715fb7fad81ca859785c9f4566492df29ffc0e4374fcf5435dba0') {
    throw 'Unexpected beta.2 MSI'
}
try {
    Invoke-Package /i $old
    $original = @($installer.RelatedProducts($family) | Where-Object { $_ })
    if ($original.Count -ne 1) { throw 'Missing beta.2' }
    Invoke-Package /i $new
    Confirm-Installation
    if ($installer.ProductState($original[0]) -eq 5) { throw 'Old product still installed' }
    Invoke-Package /fa $new
    Confirm-Installation
} finally {
    foreach ($id in $installer.RelatedProducts($family)) { Invoke-Package /x $id }
}
if ((Test-Path $dir) -or @($installer.RelatedProducts($family) | Where-Object { $_ }).Count -or
    [Environment]::GetEnvironmentVariable('Path', 'Machine').TrimEnd(';') -cne $before.TrimEnd(';')) {
    throw 'Incomplete uninstall'
}
