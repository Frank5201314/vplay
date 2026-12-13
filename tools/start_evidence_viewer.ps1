param(
    [string]$EvidenceDir='',
    [string]$OutputPath='',
    [string]$PythonPath='',
    [switch]$NoOpen
)
$ErrorActionPreference='Stop'
$projectRoot=Split-Path -Parent $PSScriptRoot
function Resolve-ProjectPath([string]$Value,[string]$Default) {
    if (-not $Value) { return [IO.Path]::GetFullPath((Join-Path $projectRoot $Default)) }
    if ([IO.Path]::IsPathRooted($Value)) { return [IO.Path]::GetFullPath($Value) }
    return [IO.Path]::GetFullPath((Join-Path $projectRoot $Value))
}
try {
    $reviewPath=Resolve-ProjectPath $EvidenceDir 'outputs/round3a-104'
    $htmlPath=Resolve-ProjectPath $OutputPath 'outputs/evidence-viewer/index.html'
    if ($PythonPath) {
        if (-not (Test-Path -LiteralPath $PythonPath -PathType Leaf)) { throw 'PythonPath does not exist.' }
        $pythonExe=$PythonPath
    } else {
        $cachedPython=Join-Path $env:USERPROFILE '.cache/codex-runtimes/codex-primary-runtime/dependencies/python/python.exe'
        $pythonCommand=Get-Command python -ErrorAction SilentlyContinue
        if (Test-Path -LiteralPath $cachedPython -PathType Leaf) { $pythonExe=$cachedPython }
        elseif ($pythonCommand -and $pythonCommand.Source -notlike '*WindowsApps*') { $pythonExe=$pythonCommand.Source }
        else { throw 'Python 3.10+ required. Pass -PythonPath to an installed Python; no downloads are performed.' }
    }
    & $pythonExe (Join-Path $projectRoot 'debug_viewer/build.py') --root $projectRoot --evidence-dir $reviewPath --output $htmlPath
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    Write-Output ('Local viewer: '+$htmlPath)
    if (-not $NoOpen) { Start-Process -FilePath $htmlPath }
    exit 0
} catch {
    Write-Error $_.Exception.Message
    exit 1
}
