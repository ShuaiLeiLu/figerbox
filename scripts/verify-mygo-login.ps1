# Use a freshly built backend image, e.g. docker build -t fingerbox-refactor-qa:local ./backend
param([string]$Image = 'fingerbox-refactor-qa:local', [switch]$DeleteCompatibilityOnly, [switch]$ServiceOnly, [switch]$ArrangementOnly, [switch]$NativeWindows)
$ErrorActionPreference = 'Stop'
$id = 'fingerbox-login-' + [Guid]::NewGuid().ToString('N')
$tempRoot = [IO.Path]::GetTempPath()
$output = [IO.Directory]::CreateDirectory((Join-Path $tempRoot $id)).FullName
$db = "$id-db"
$server = "$id-api"
$created = @()
$previousUrl = $env:BIT_BACKEND_URL
$previousOutput = $env:FINGERBOX_PACKAGE_OUT
$previousQa = $env:FINGERBOX_QA_BACKEND
try {
    docker network create $id | Out-Null
    if ($LASTEXITCODE) { throw 'QA network creation failed' }
    $created += 'network'
    docker run -d --name $db --network $id --network-alias db --tmpfs /var/lib/postgresql/data -e POSTGRES_USER=fingerbox -e POSTGRES_PASSWORD=ci-only -e POSTGRES_DB=fingerbox postgres:16-alpine | Out-Null
    if ($LASTEXITCODE) { throw 'QA database startup failed' }
    $created += 'db'
    $deadline = (Get-Date).AddSeconds(45)
    do {
        Start-Sleep -Milliseconds 300
        docker exec $db pg_isready -h 127.0.0.1 -U fingerbox -d fingerbox | Out-Null
        $ready = $LASTEXITCODE -eq 0
    } until ($ready -or (Get-Date) -gt $deadline)
    if (!$ready) { throw 'QA database was not ready' }
    $mode = if ($ArrangementOnly) { 'development' } else { 'production' }
    $nativeOptions = @()
    if (!$NativeWindows) { $nativeOptions = @('-e', 'BIT_NATIVE_WINDOW_PREVIEW=0') }
    docker run -d --name $server --network $id -p '127.0.0.1::54545' -e "BIT_ENV=$mode" @nativeOptions -e 'BIT_DATABASE_URL=postgresql://fingerbox:ci-only@db:5432/fingerbox?sslmode=disable' $Image | Out-Null
    if ($LASTEXITCODE) { throw 'QA API startup failed' }
    $created += 'api'
    $address = docker port $server '54545/tcp'
    if ($address -notmatch '^127\.0\.0\.1:\d+$') { throw 'Expected a private loopback port' }
    $env:BIT_BACKEND_URL = "http://$address"
    $env:FINGERBOX_QA_BACKEND = $env:BIT_BACKEND_URL
    $env:FINGERBOX_PACKAGE_OUT = $output
    $deadline = (Get-Date).AddSeconds(45)
    do {
        try { $ready = (Invoke-RestMethod "$env:BIT_BACKEND_URL/health" -TimeoutSec 2).data.service -eq 'bitbrowser-lite-rust' }
        catch { $ready = $false }
        if (!$ready) { Start-Sleep -Milliseconds 300 }
    } until ($ready -or (Get-Date) -gt $deadline)
    if (!$ready) { throw 'QA API was not ready' }
    if ($ArrangementOnly) {
        node scripts/verify-window-arrangement.mjs $db
        if ($LASTEXITCODE) { throw 'Window arrangement regression failed' }
        return
    }
    node --test scripts/verify-delete-compat.mjs
    if ($LASTEXITCODE) { throw 'Desktop deletion compatibility failed' }
    if ($DeleteCompatibilityOnly) { return }
    node --test scripts/verify-window-close.cjs
    if ($LASTEXITCODE) { throw 'Window close compatibility regression failed' }
    node scripts/verify-extended-settings.mjs $db
    if ($LASTEXITCODE) { throw 'Extended settings regression failed' }
    node scripts/verify-saved-cookie-cleanup.mjs $db
    if ($LASTEXITCODE) { throw 'Saved profile cleanup regression failed' }
    if ($ServiceOnly) { return }
    $validationArgs = @()
    if ($NativeWindows) { $validationArgs += '--validate-windows' }
    npm.cmd run dist:win:mygo
    if ($LASTEXITCODE) { throw 'QA desktop build failed' }
    node scripts/verify-mygo-windows.mjs (Join-Path $output 'windows-amd64') --verify-built-host @validationArgs
    if ($LASTEXITCODE) { throw 'Packaged desktop QA failed' }
} finally {
    $env:BIT_BACKEND_URL = $previousUrl
    $env:FINGERBOX_PACKAGE_OUT = $previousOutput
    $env:FINGERBOX_QA_BACKEND = $previousQa
    if ($created -contains 'api') { docker rm -fv $server | Out-Null }
    if ($created -contains 'db') { docker rm -fv $db | Out-Null }
    if ($created -contains 'network') { docker network rm $id | Out-Null }
    if ((Resolve-Path -LiteralPath $output).Path -eq (Join-Path $tempRoot $id)) {
        Remove-Item -LiteralPath $output -Force -Recurse
    }
}
