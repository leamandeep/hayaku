$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$dir = Join-Path $env:LOCALAPPDATA 'hayaku'
$zip = Join-Path $env:TEMP 'hayaku.zip'
$url = 'https://github.com/leamandeep/hayaku/releases/latest/download/hayaku-x86_64-pc-windows-msvc.zip'

Write-Host 'Downloading Hayaku...'
Invoke-WebRequest $url -OutFile $zip
New-Item -ItemType Directory -Force $dir | Out-Null
Expand-Archive $zip -DestinationPath $dir -Force
Remove-Item $zip

$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
if ($userPath -notlike "*$dir*") {
    [Environment]::SetEnvironmentVariable('Path', "$userPath;$dir", 'User')
    Write-Host "Added $dir to your PATH (open a new terminal to use 'hayaku')."
}

$exe = Join-Path $dir 'hayaku.exe'
Write-Host "Installed to $exe"
& $exe @args
