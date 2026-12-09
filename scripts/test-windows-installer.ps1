# Check the packaged installer on a disposable Windows runner with no Falcon installation.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$output = Join-Path $root 'target/windows'
$setup = Join-Path $output 'Falcon-x86_64-setup.exe'
$zip = Join-Path $output 'Falcon-x86_64-portable.zip'
$stage = Join-Path $output 'Falcon'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Falcon'
$defaultInstall = Join-Path $env:LOCALAPPDATA 'Programs/Falcon'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Falcon.lnk'

if ((Test-Path -LiteralPath $key) -or (Test-Path -LiteralPath $defaultInstall) -or
    (Test-Path -LiteralPath $shortcut)) {
    throw 'This check requires a Windows account without a Falcon installation.'
}

$manifest = Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw
$version = [regex]::Match($manifest, '(?m)^version = "([^"]+)"').Groups[1].Value
$base = ($version -split '\+', 2)[0]
$build = $env:FALCON_BUILD_NUMBER
if (-not $version -or ($build -and $version -cne "$base+build.$build")) {
    throw "Workspace version '$version' does not match the expected build."
}
$peBuild = if ($build) { $build } else { '0' }
$setupVersion = [Diagnostics.FileVersionInfo]::GetVersionInfo($setup)
$peVersion = '{0}.{1}.{2}.{3}' -f $setupVersion.FileMajorPart, $setupVersion.FileMinorPart,
    $setupVersion.FileBuildPart, $setupVersion.FilePrivatePart
if ($peVersion -cne "$base.$peBuild") {
    throw "Expected installer PE version $base.$peBuild, found $peVersion."
}

$required = @(
    'falcon-app.exe'
    'falcon-ifc-worker.exe'
    'libdav1d.dll'
    'avutil-59.dll'
    'swresample-5.dll'
    'avfilter-10.dll'
    'avcodec-61.dll'
    'avformat-61.dll'
    'swscale-8.dll'
    'LICENSE-MIT'
    'LICENSE-APACHE'
    'web-ifc/SOURCES.txt'
)
foreach ($file in $required) {
    if (-not (Test-Path -LiteralPath (Join-Path $stage $file) -PathType Leaf)) {
        throw "Missing staged installer file $file."
    }
}

$scratch = Join-Path ([IO.Path]::GetTempPath()) "Falcon installer test $([guid]::NewGuid())"
$install = Join-Path $scratch 'Falcon'
$portable = Join-Path $scratch 'portable'
$marker = Join-Path $install 'test-library-marker.txt'
$uninstall = Join-Path $install 'Uninstall Falcon.exe'
$uninstallCopy = Join-Path $scratch 'Uninstall Falcon.exe'
$files = Get-ChildItem -LiteralPath $stage -Recurse -File -Force | ForEach-Object {
    @{
        Path = [IO.Path]::GetRelativePath($stage, $_.FullName)
        Hash = (Get-FileHash -LiteralPath $_.FullName).Hash
    }
}

function Invoke-Installer([string] $Executable, [string] $Arguments) {
    $process = Start-Process -FilePath $Executable -ArgumentList $Arguments -PassThru
    try {
        if (-not $process.WaitForExit(180000)) {
            $process.Kill($true)
            throw "$Executable timed out."
        }
        if ($process.ExitCode -ne 0) {
            throw "$Executable exited with status $($process.ExitCode)."
        }
    } finally {
        $process.Dispose()
    }
}

function Test-Installation {
    $entry = Get-ItemProperty -LiteralPath $key
    if ($entry.DisplayVersion -cne $version -or $entry.InstallLocation -ne $install) {
        throw "Expected Falcon $version at '$install', found '$($entry.DisplayVersion)' at '$($entry.InstallLocation)'."
    }
    if (-not (Test-Path -LiteralPath $uninstall -PathType Leaf) -or
        -not (Test-Path -LiteralPath $shortcut -PathType Leaf)) {
        throw 'Missing Falcon uninstaller or Start menu shortcut.'
    }
    foreach ($file in $files) {
        $path = Join-Path $install $file.Path
        if ((Get-FileHash -LiteralPath $path).Hash -cne $file.Hash) {
            throw "Installed file '$($file.Path)' differs from the staged file."
        }
    }
}

function Test-Marker {
    if ((Get-Content -LiteralPath $marker -Raw).TrimEnd() -cne 'Keep this file') {
        throw 'The installer changed the unrelated file.'
    }
}

function Test-Portable {
    Expand-Archive -LiteralPath $zip -DestinationPath $portable
    $tree = Join-Path $portable 'Falcon'
    $extracted = @(Get-ChildItem -LiteralPath $portable -Recurse -File -Force)
    if ($extracted.Count -ne $files.Count) {
        throw "Expected $($files.Count) files in the portable ZIP, found $($extracted.Count)."
    }
    foreach ($file in $files) {
        $relativePath = $file.Path
        if ($relativePath -like '*.dll') {
            $relativePath = Join-Path 'lib' $relativePath
        }
        $path = Join-Path $tree $relativePath
        if ((Get-FileHash -LiteralPath $path).Hash -cne $file.Hash) {
            throw "Portable file '$relativePath' differs from the staged file."
        }
    }
}

function Uninstall-Falcon {
    Copy-Item -LiteralPath $uninstall -Destination $uninstallCopy -Force
    # NSIS requires _?= last and unquoted. The private copy lets NSIS remove the installed copy.
    Invoke-Installer $uninstallCopy "/S _?=$install"
}

New-Item -ItemType Directory -Path $scratch | Out-Null
try {
    Test-Portable
    # NSIS also requires /D= last and unquoted, including paths with spaces.
    Invoke-Installer $setup "/S /D=$install"
    Test-Installation
    Set-Content -LiteralPath $marker -Value 'Keep this file'

    Invoke-Installer $setup "/S /D=$install"
    Test-Installation
    Test-Marker

    Uninstall-Falcon
    Test-Marker
    if ((Test-Path -LiteralPath $key) -or (Test-Path -LiteralPath $shortcut)) {
        throw 'Falcon remains registered after uninstall.'
    }
    $remaining = @(Get-ChildItem -LiteralPath $install -Force)
    if ($remaining.Count -ne 1 -or $remaining[0].FullName -ne $marker) {
        throw 'The uninstaller left files other than the marker.'
    }
} finally {
    if (Test-Path -LiteralPath $uninstall -PathType Leaf) {
        Uninstall-Falcon
    }
    Remove-Item -LiteralPath $scratch -Recurse -Force
}
Write-Host "Falcon $version installer checks passed"
