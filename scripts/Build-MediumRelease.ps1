$ErrorActionPreference = 'Stop'

$tokenGroups = & whoami.exe /groups /fo csv /nh
if ($LASTEXITCODE -ne 0 -or -not ($tokenGroups -match '"S-1-16-8192"')) {
    throw 'Run this script from a regular Medium integrity PowerShell session.'
}

$project = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $project
try {
    Get-Command rc.exe -ErrorAction Stop | Out-Null
    & cargo build --locked --release --target-dir target
    if ($LASTEXITCODE -ne 0) {
        throw "Cargo build failed with exit code $LASTEXITCODE."
    }

    $source = Join-Path $project 'target/release/AppLauncher.exe'
    $builds = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'TinyAppLauncher-Builds'
    $build = Join-Path $builds ([Guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($build)
    $exe = Join-Path $build 'AppLauncher.exe'
    # Create a new file under the normal user token, without copying security metadata.
    $file = [IO.File]::Open($exe, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
    try {
        $bytes = [IO.File]::ReadAllBytes($source)
        $file.Write($bytes, 0, $bytes.Length)
    } finally {
        $file.Dispose()
    }
    if ((Get-FileHash -LiteralPath $exe).Hash -ne (Get-FileHash -LiteralPath $source).Hash) {
        throw 'Published executable does not match the Cargo output.'
    }
    & icacls.exe $exe
    if ($LASTEXITCODE -ne 0) {
        throw 'Could not inspect the published executable.'
    }
    Write-Output $exe
} finally {
    Pop-Location
}
