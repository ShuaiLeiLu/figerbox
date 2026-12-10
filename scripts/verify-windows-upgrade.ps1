param([Parameter(Mandatory)][string]$MakeNsis)
$ErrorActionPreference = 'Stop'
$compiler = (Resolve-Path -LiteralPath $MakeNsis).Path
$id = 'FingerBox-Upgrade-QA-' + [guid]::NewGuid().ToString('N')
$root = [IO.Directory]::CreateDirectory((Join-Path ([IO.Path]::GetTempPath()) $id)).FullName
$install = Join-Path $root 'app'
$registry = "Registry::HKEY_CURRENT_USER\Software\$id"
$macroFile = Resolve-Path (Join-Path $PSScriptRoot '../build/preserve-kernel.nsh')
$kernel = Join-Path $install 'resources/runtime/chrome-bin/148'
$payload = Join-Path $kernel 'Chromium 148/locales/en US.pak'
function Invoke-Installer([string]$name, [int]$expected = 0) {
    $process = Start-Process -FilePath (Join-Path $root "$name.exe") -ArgumentList '/S' -WindowStyle Hidden -PassThru
    if (!$process.WaitForExit(60000)) { $process.Kill(); throw "$name timed out" }
    if ($process.ExitCode -ne $expected) { throw "$name returned $($process.ExitCode), expected $expected" }
}
function Assert-Version([string]$version) {
    if ((Get-Content -LiteralPath (Join-Path $install 'version.txt') -Raw) -ne $version) { throw "Expected $version" }
}
try {
    Copy-Item -LiteralPath $macroFile.Path -Destination $root
    @'
Unicode true
RequestExecutionLevel user
SilentInstall silent
Name "FingerBox isolated installer test"
OutFile "${QA_NAME}.exe"
!include LogicLib.nsh
!define INSTALL_REGISTRY_KEY "Software\${QA_KEY}"
!ifndef OFFLINE
  !include "preserve-kernel.nsh"
  !insertmacro customHeader
!endif
Function .onInit
  SetShellVarContext current
  SetRegView 64
  StrCpy $INSTDIR "$EXEDIR\app"
FunctionEnd
Section
  RMDir /r "$EXEDIR\app"
  SetOutPath "$INSTDIR"
  FileOpen $0 "$INSTDIR\version.txt" w
  FileWrite $0 "${QA_NAME}"
  FileClose $0
  !ifdef OFFLINE
    SetOutPath "$INSTDIR\resources\runtime\chrome-bin\148\Chromium 148\locales"
    File "en US.pak"
  !else
    !insertmacro customInstall
  !endif
  WriteRegStr HKCU "${INSTALL_REGISTRY_KEY}" "InstallLocation" "$INSTDIR"
SectionEnd
'@ | Set-Content -LiteralPath (Join-Path $root 'test.nsi') -Encoding UTF8
    [IO.File]::WriteAllBytes((Join-Path $root 'en US.pak'), [byte[]](0,1,255,128))
    Push-Location -LiteralPath $root
    try {
        foreach ($name in 'offline','online1','online2') {
            $options = @('/V2', "/DQA_NAME=$name", "/DQA_KEY=$id")
            if ($name -eq 'offline') { $options += '/DOFFLINE' }
            & $compiler @options 'test.nsi'
            if ($LASTEXITCODE) { throw "Failed to compile $name" }
        }
    } finally { Pop-Location }
    Invoke-Installer 'online1'
    Assert-Version 'online1'
    if (Test-Path -LiteralPath $kernel) { throw 'Clean online install contains kernel' }
    Invoke-Installer 'offline'
    $expected = (Get-FileHash -LiteralPath $payload).Hash
    foreach ($version in 'online2','online1') {
        Invoke-Installer $version
        Assert-Version $version
        if ((Get-FileHash -LiteralPath $payload).Hash -ne $expected) { throw "Kernel changed on $version" }
    }
    $lock = [IO.File]::Open($payload,'Open','ReadWrite','None')
    try { Invoke-Installer 'online2' 2 } finally { $lock.Dispose() }
    Assert-Version 'online1'
    [IO.File]::WriteAllText($payload, 'damaged fixture')
    Invoke-Installer 'offline'
    Assert-Version 'offline'
    if ((Get-FileHash -LiteralPath $payload).Hash -ne $expected) { throw 'Offline repair failed' }
    Write-Output 'PASS: clean install, upgrade, rollback, locked file, offline repair'
} finally {
    if ((Resolve-Path -LiteralPath $root).Path -eq (Join-Path ([IO.Path]::GetTempPath()) $id)) {
        Remove-Item -LiteralPath $root -Recurse -Force
    }
    if (Test-Path -LiteralPath $registry) { Remove-Item -LiteralPath $registry -Force }
}
