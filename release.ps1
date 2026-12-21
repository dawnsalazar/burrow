# Builds, signs and publishes a Burrow release.
#   .\release.ps1 -Notes "What changed"            new release for the version in Cargo.toml
#   .\release.ps1 -Notes "..." -Prerelease         mark it as a beta
# Needs: gh (signed in), the signing key at %USERPROFILE%\.burrow-keys\release.key (never commit it).
param([Parameter(Mandatory)] [string]$Notes, [switch]$Prerelease)
Set-Location $PSScriptRoot
$key = "$env:USERPROFILE\.burrow-keys\release.key"
if (-not (Test-Path $key)) { throw "Signing key not found at $key" }
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value

.\build.ps1
& .\target\release\burrow-sign.exe sign $key $version dist\Burrow.exe
if ($LASTEXITCODE -ne 0) { throw 'signing failed' }
$hash = (Get-FileHash dist\Burrow.exe -Algorithm SHA256).Hash

$body = "$Notes`n`nSHA-256 of Burrow.exe: ``$hash``"
$ghArgs = @("v$version", 'dist\Burrow.exe', 'dist\Burrow.exe.sig', '--title', "Burrow $version", '--notes', $body)
if ($Prerelease) { $ghArgs += '--prerelease' }
gh release create @args
