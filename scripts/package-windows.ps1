#requires -Version 7.0
[CmdletBinding()]
param(
    [string]$WixBin = (Join-Path $PSScriptRoot '..\target\package-tools\wix'),
    [switch]$SkipBuild,
    [switch]$SignUpdates
)

$ErrorActionPreference = 'Stop'
$WixBin = (Resolve-Path -LiteralPath $WixBin).Path
$root = (Resolve-Path -LiteralPath "$PSScriptRoot\..").Path
Push-Location -LiteralPath $root
try {
    $stage = Join-Path $root 'target\windows-pack'
    $dist = Join-Path $root 'target\dist'
    $license = 'desktop\assets\LicenseRef-Slint-Royalty-free-2.0.md'
    $version = (Select-String -LiteralPath Cargo.toml -Pattern '^version = "([^"]+)"').Matches[0].Groups[1].Value
    $number = ($version -split '-')[0]
    $base = "CirroPort-$version-windows-x64"
    $zip = Join-Path $dist "$base-portable.zip"
    $msi = Join-Path $dist "$base-setup.msi"
    if ($SignUpdates -or !$SkipBuild) {
        $hostTriple = ((rustc -vV | Select-String '^host: ').Line -split ' ')[1]
    }
    $encoder = [Text.UTF8Encoding]::new($true)
    $newline = [Environment]::NewLine
    $guide = Get-Content -LiteralPath desktop\packaging\guide.txt -Encoding utf8 -Raw
    [void](New-Item -Path $dist -ItemType Directory -Force)
    foreach ($flavor in @('portable', 'installed')) {
        $isPortable = $flavor -eq 'portable'
        $dir = Join-Path $stage $flavor
        [void](New-Item -Path $dir -ItemType Directory -Force)
        $exe = Join-Path $dir 'CirroPort.exe'
        if (!$SkipBuild) {
            $buildArgs = @('build', '--release', '--locked', '-p', 'cirroport')
            if ($isPortable) { $buildArgs += @('--features', 'portable') }
            if ($hostTriple -eq 'x86_64-pc-windows-gnu') {
                & .\scripts\cargo-windows.cmd @buildArgs
            } elseif ($hostTriple -eq 'x86_64-pc-windows-msvc') {
                cargo @buildArgs --target-dir target\windows
            } else { throw "Expected Windows x64 toolchain, found $hostTriple" }
            if ($LASTEXITCODE -ne 0) { throw "Build failed for $flavor" }
            Copy-Item -LiteralPath 'target\windows\release\cirroport.exe' -Destination $exe
        }
        $image = [IO.File]::ReadAllBytes($exe)
        $machine = [BitConverter]::ToUInt16($image, [BitConverter]::ToInt32($image, 60) + 4)
        if ($machine -ne 0x8664 -or (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion -ne $version -or
            [Text.Encoding]::UTF8.GetString($image).Contains(' · 便携版') -ne $isPortable) {
            throw "Unexpected build in $exe"
        }
        $intro = if ($isPortable) {
            @(
                "CirroPort $version · Windows x64 便携版",
                '先将整个文件夹解压到可写位置。双击 CirroPort.exe 启动，无需安装。',
                '设置、加密登录信息和续传记录保存在程序旁的 Data 目录，独立于安装版。升级时请保留 Data。',
                '登录信息由当前 Windows 用户加密，换电脑或换用户需重新登录。请勿转发自己的 Data 目录。',
                '下载文件仍保存到你选择的位置。移动程序不会自动移动已下载或未完成的文件。'
            )
        } else {
            @(
                "CirroPort $version · Windows x64 安装版",
                '通过开始菜单启动。设置、登录信息和续传记录沿用当前用户已有的 CirroPort 桌面资料。',
                '卸载可在 Windows 设置的「已安装的应用」中完成。卸载保留个人资料和下载文件。'
            )
        }
        [IO.File]::WriteAllText("$dir\使用说明.txt", ($intro -join $newline) + $newline + $newline + $guide, $encoder)
    }

    # Use an explicit list, even if somebody has already run the staged portable build.
    $portable = Join-Path $stage 'portable'
    [IO.File]::WriteAllText("$portable\离线体验.cmd", '@echo off' + $newline +
        'start "" "%~dp0CirroPort.exe" --demo' + $newline, [Text.Encoding]::ASCII)
    $stream = [IO.File]::Create("$zip.tmp")
    try {
        $archive = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach ($path in @("$portable\CirroPort.exe", "$portable\使用说明.txt", "$portable\离线体验.cmd",
                                'LICENSE', 'NOTICE', $license)) {
                $file = Get-Item -LiteralPath $path
                [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $file.FullName,
                    "$base-portable/$($file.Name)", [IO.Compression.CompressionLevel]::Optimal)
            }
        } finally { $archive.Dispose() }
    } finally { $stream.Dispose() }
    # Do not leave stale detached signatures next to rebuilt packages.
    [IO.File]::Delete("$zip.sig")
    [IO.File]::Move("$zip.tmp", $zip, $true)

    # Show the full project license in the installer and install the original files.
    $rtf = (Get-Content -LiteralPath LICENSE -Raw -Encoding utf8).Replace('\','\\').Replace('{','\{').Replace('}','\}')
    $rtf = $rtf -replace '\r?\n', '\par '
    [IO.File]::WriteAllText("$stage\license.rtf", '{\rtf1\ansi\fs18 ' + $rtf + '}', [Text.Encoding]::ASCII)
    & "$WixBin\candle.exe" -nologo "-dStage=$stage" "-dVersion=$number" -out "$stage\client.wixobj" desktop\packaging\windows.wxs
    if ($LASTEXITCODE -ne 0) { throw 'WiX compilation failed' }
    # ICE91 flags per-user file locations in machine-wide packages. This MSI is per-user only.
    [IO.File]::Delete("$msi.sig")
    & "$WixBin\light.exe" -nologo -sice:ICE91 -ext "$WixBin\WixUIExtension.dll" -cultures:zh-cn -spdb -out $msi "$stage\client.wixobj"
    if ($LASTEXITCODE -ne 0) { throw 'MSI link failed' }
    if ($SignUpdates) {
        $signArgs = @('run', '--locked', '-p', 'cirroport', '--example', 'sign_update', '--', 'sign', $msi, $zip)
        if ($hostTriple -eq 'x86_64-pc-windows-gnu') {
            & .\scripts\cargo-windows.cmd @signArgs
        } else {
            cargo @signArgs
        }
        if ($LASTEXITCODE -ne 0) { throw 'Signing failed. Do not publish the unsigned packages.' }
    }
    Get-FileHash -LiteralPath $msi, $zip -Algorithm SHA256
} finally {
    Pop-Location
}
