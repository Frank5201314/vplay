param(
    [Parameter(Mandatory)]
    [string]$OutputDirectory
)

$ErrorActionPreference = 'Stop'
$vplayDesktopSource = Join-Path (Split-Path -Parent $PSScriptRoot) 'vplay/desktop'
$vplayDesktopOutput = (Resolve-Path -LiteralPath $OutputDirectory).ProviderPath
$vplayCompiler = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
if (-not (Test-Path -LiteralPath $vplayCompiler -PathType Leaf)) {
    throw 'V-Play 桌面包需要 Windows 自带的 .NET Framework C# 编译器（Framework64）。'
}

$vplaySdkVersion = '1.0.3405.78'
$vplaySdkHash = 'D035807B2AABA871E8C014759626F566E96934E6CE6F0587056EE81D5228C373'
$vplaySdkCache = Join-Path (Split-Path -Parent $PSScriptRoot) 'work/desktop-sdk'
$vplaySdkName = "microsoft.web.webview2.$vplaySdkVersion.nupkg"
$vplaySdkPackage = Join-Path $vplaySdkCache $vplaySdkName
if (-not (Test-Path -LiteralPath $vplaySdkPackage -PathType Leaf)) {
    New-Item -ItemType Directory -Path $vplaySdkCache -Force | Out-Null
    $vplaySdkDownload = Join-Path $vplaySdkCache ("webview2-{0}.download" -f [Guid]::NewGuid())
    try {
        $vplaySdkUrl = "https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/$vplaySdkVersion/$vplaySdkName"
        Invoke-WebRequest -Uri $vplaySdkUrl -OutFile $vplaySdkDownload -TimeoutSec 60
        if ((Get-FileHash -LiteralPath $vplaySdkDownload -Algorithm SHA256).Hash -ne $vplaySdkHash) {
            throw '下载的 Microsoft WebView2 SDK 与锁定版本不一致。'
        }
        Move-Item -LiteralPath $vplaySdkDownload -Destination $vplaySdkPackage
    } finally {
        if (Test-Path -LiteralPath $vplaySdkDownload -PathType Leaf) {
            Remove-Item -LiteralPath $vplaySdkDownload
        }
    }
}
if ((Get-FileHash -LiteralPath $vplaySdkPackage -Algorithm SHA256).Hash -ne $vplaySdkHash) {
    throw "本机 WebView2 SDK 缓存校验失败：$vplaySdkPackage"
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
$vplayRuntimeFiles = [ordered]@{
    'lib/net462/Microsoft.Web.WebView2.Core.dll' = 'Microsoft.Web.WebView2.Core.dll'
    'lib/net462/Microsoft.Web.WebView2.WinForms.dll' = 'Microsoft.Web.WebView2.WinForms.dll'
    'runtimes/win-x64/native/WebView2Loader.dll' = 'WebView2Loader.dll'
    'LICENSE.txt' = 'WebView2-LICENSE.txt'
    'NOTICE.txt' = 'WebView2-NOTICE.txt'
}
$vplaySdkZip = [IO.Compression.ZipFile]::OpenRead($vplaySdkPackage)
try {
    foreach ($vplayEntryName in $vplayRuntimeFiles.Keys) {
        $vplayEntry = $vplaySdkZip.GetEntry($vplayEntryName)
        if ($null -eq $vplayEntry) { throw "WebView2 SDK 缺少文件：$vplayEntryName" }
        $vplayDestination = Join-Path $vplayDesktopOutput $vplayRuntimeFiles[$vplayEntryName]
        [IO.Compression.ZipFileExtensions]::ExtractToFile($vplayEntry, $vplayDestination, $true)
    }
} finally {
    $vplaySdkZip.Dispose()
}

$vplayReferences = @(
    '/reference:System.dll',
    '/reference:System.Drawing.dll',
    '/reference:System.Windows.Forms.dll',
    ('/reference:' + (Join-Path $vplayDesktopOutput 'Microsoft.Web.WebView2.Core.dll')),
    ('/reference:' + (Join-Path $vplayDesktopOutput 'Microsoft.Web.WebView2.WinForms.dll'))
)
$vplayDesktopExe = Join-Path $vplayDesktopOutput 'V-Play.exe'
& $vplayCompiler /nologo /target:winexe /platform:x64 /optimize+ /warnaserror+ @vplayReferences "/out:$vplayDesktopExe" (Join-Path $vplayDesktopSource 'VPlayWindow.cs')
if ($LASTEXITCODE -ne 0) { throw "V-Play 桌面宿主编译失败（$LASTEXITCODE）。" }
Copy-Item -LiteralPath (Join-Path $vplayDesktopSource 'V-Play.exe.config') -Destination $vplayDesktopOutput
