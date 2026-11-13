# Builds Burrow (release) into a single file: dist\Burrow.exe
# Needs: Rust (stable-x86_64-pc-windows-gnu) and WinLibs MinGW (for dlltool).
# (Not $ErrorActionPreference = 'Stop': cargo prints progress on stderr, which Windows PowerShell 5.1 treats as an error.)
Set-Location $PSScriptRoot

$mingw = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages" -Directory -Filter 'BrechtSanders.WinLibs*' |
    ForEach-Object { Join-Path $_.FullName 'mingw64\bin' } | Select-Object -First 1
if ($mingw) { $env:PATH = "$mingw;$env:PATH" }
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"

cargo build --release
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }

# WebView2Loader.dll is embedded in the exe (src\webview_loader.rs); make sure nothing imports it.
if ($mingw -and (& "$mingw\objdump.exe" -p target\release\burrow.exe | Select-String 'DLL Name: WebView2Loader')) {
    throw 'burrow.exe still imports WebView2Loader.dll'
}

New-Item -ItemType Directory -Force dist | Out-Null
Get-ChildItem dist | Remove-Item -Recurse -Force
Copy-Item target\release\burrow.exe dist\Burrow.exe
Get-Item dist\Burrow.exe | Select-Object Name, @{ n = 'KB'; e = { [math]::Round($_.Length / 1KB) } }
