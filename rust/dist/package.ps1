# Builds release binaries, optionally Authenticode-signs them when -CertThumbprint
# (or $env:ARCO_CERT_THUMBPRINT) is supplied, builds bundled single-EXE installer
# arcobocconotto-setup.exe, and packages the portable ZIP + SHA256SUMS.txt.
param(
    [switch]$Deploy,
    [string]$CertThumbprint = $env:ARCO_CERT_THUMBPRINT
)

$ErrorActionPreference = "Stop"
$rustRoot = Split-Path -Parent $PSScriptRoot
$assetsDir = Join-Path $rustRoot "crates\arco-setup\assets"
$distDir = $PSScriptRoot

function Sign-Binary {
    param([string]$Path, $Cert)
    Unblock-File -Path $Path -ErrorAction SilentlyContinue
    Remove-Item -Path "$Path`:Zone.Identifier" -Force -ErrorAction SilentlyContinue
    if (-not $Cert) {
        Write-Host ("[Unsigned] {0}" -f (Split-Path -Leaf $Path))
        return
    }
    $sig = $null
    try {
        $sig = Set-AuthenticodeSignature -FilePath $Path -Certificate $Cert -HashAlgorithm SHA256 -IncludeChain All -TimestampServer "http://timestamp.digicert.com"
    } catch {
        $sig = $null
    }
    if (-not $sig -or $sig.Status -ne "Valid") {
        $sig = Set-AuthenticodeSignature -FilePath $Path -Certificate $Cert -HashAlgorithm SHA256 -IncludeChain All
    }
    if ($sig.Status -ne "Valid") {
        throw ("Authenticode verification failed for {0}: {1} ({2})" -f $Path, $sig.Status, $sig.StatusMessage)
    }
    Write-Host ("[Signed] {0} -> {1}" -f (Split-Path -Leaf $Path), $sig.Status)
}

$cert = $null
if (-not [string]::IsNullOrWhiteSpace($CertThumbprint)) {
    $cert = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert |
        Where-Object { $_.Thumbprint -eq $CertThumbprint } |
        Select-Object -First 1
    if (-not $cert) {
        throw "Code signing certificate $CertThumbprint not found in Cert:\CurrentUser\My"
    }
    Write-Host ("[Cert] {0} (Thumbprint: {1})" -f $cert.Subject, $cert.Thumbprint)
} else {
    Write-Host "[Cert] None specified (set -CertThumbprint or ARCO_CERT_THUMBPRINT to sign); building unsigned."
}

Set-Location $rustRoot
$metaJson = cargo metadata --no-deps --format-version 1
if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed" }
$meta = $metaJson | ConvertFrom-Json
$targetDir = Join-Path $meta.target_directory "release"

Write-Host "`n=== Pass 1: Build Release Core Binaries ==="
cargo build --release --workspace --exclude arco-setup
if ($LASTEXITCODE -ne 0) { throw "cargo build --release (Pass 1) failed" }

$coreBins = @("arcobocconotto.exe", "rgb-tray.exe", "rgbctl.exe", "redragon-bridge.exe")
New-Item -ItemType Directory -Path $assetsDir -Force | Out-Null
New-Item -ItemType Directory -Path $distDir -Force | Out-Null

$zipStage = Join-Path $distDir "_portable_stage"
Remove-Item $zipStage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Path $zipStage -Force | Out-Null

Write-Host "`n=== Pass 2: Stage Core Binaries ==="
foreach ($bin in $coreBins) {
    $built = Join-Path $targetDir $bin
    if (-not (Test-Path $built)) { throw "Missing release binary: $built" }
    Sign-Binary -Path $built -Cert $cert
    Copy-Item $built (Join-Path $assetsDir $bin) -Force
    Copy-Item $built (Join-Path $zipStage $bin) -Force
    if ($cert) {
        $sAsset = Get-AuthenticodeSignature (Join-Path $assetsDir $bin)
        if ($sAsset.Status -ne "Valid") { throw "Signature invalid on staged $bin" }
    }
}
$icoSrc = Join-Path (Split-Path -Parent $rustRoot) "pkg\tray\icon.ico"
if (Test-Path $icoSrc) {
    Copy-Item $icoSrc (Join-Path $zipStage "arcobocconotto.ico") -Force
}

$zipOut = Join-Path $distDir "arcobocconotto-win64-portable.zip"
Remove-Item $zipOut -Force -ErrorAction SilentlyContinue
Compress-Archive -Path (Join-Path $zipStage "*") -DestinationPath $zipOut -CompressionLevel Optimal
Remove-Item $zipStage -Recurse -Force -ErrorAction SilentlyContinue
Write-Host "[Packaged] $zipOut"

Write-Host "`n=== Pass 3: Build Single-EXE Installer (arcobocconotto-setup.exe) ==="
cargo build --release -p arco-setup
if ($LASTEXITCODE -ne 0) { throw "cargo build --release -p arco-setup failed" }

$setupBuilt = Join-Path $targetDir "arcobocconotto-setup.exe"
Sign-Binary -Path $setupBuilt -Cert $cert
$setupDist = Join-Path $distDir "arcobocconotto-setup.exe"
Copy-Item $setupBuilt $setupDist -Force
if ($cert) {
    $sSetup = Get-AuthenticodeSignature $setupDist
    if ($sSetup.Status -ne "Valid") { throw "Signature invalid on $setupDist" }
}

$hashLines = @()
foreach ($file in @($coreBins | ForEach-Object { Join-Path $assetsDir $_ }) + @($setupDist, $zipOut)) {
    $h = (Get-FileHash -Path $file -Algorithm SHA256).Hash.ToLowerInvariant()
    $hashLines += "$h  $(Split-Path -Leaf $file)"
}
Set-Content -Path (Join-Path $distDir "SHA256SUMS.txt") -Value $hashLines -Encoding ASCII
Write-Host "[Checksums] $(Join-Path $distDir 'SHA256SUMS.txt')"

if ($Deploy) {
    Write-Host "`n=== Deploying Release ==="
    & $setupDist install --quiet
    if ($LASTEXITCODE -ne 0) { throw "arcobocconotto-setup install failed" }
}
