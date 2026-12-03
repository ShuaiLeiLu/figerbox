$ErrorActionPreference = "Stop"
$ProjectRoot = Split-Path -Parent $PSScriptRoot
Set-Location $ProjectRoot

Write-Host "[1/3] Checking Docker Rust backend container..." -ForegroundColor Cyan
docker compose up -d --build
if ($LASTEXITCODE -ne 0) {
    Write-Error "Failed to start the Docker backend. Check Docker Desktop and the PostgreSQL connection settings."
    exit 1
}

Write-Host "[2/3] Waiting for Docker backend health (http://127.0.0.1:54545/health)..." -ForegroundColor Cyan
$ready = $false
for ($i = 0; $i -lt 30; $i++) {
    try {
        $resp = Invoke-RestMethod -Uri "http://127.0.0.1:54545/health" -TimeoutSec 2
        if ($resp.success -and $resp.data.service -eq "bitbrowser-lite-rust") {
            $ready = $true
            break
        }
    } catch {}
    Start-Sleep -Seconds 1
}
if (-not $ready) {
    Write-Error "Docker backend did not become healthy in time. Check 'docker compose logs backend'."
    exit 1
}

Write-Host "[3/3] Launching Electron Desktop App (connected to Docker backend)..." -ForegroundColor Green
if (-not (Test-Path "$ProjectRoot\dist-renderer\index.html")) {
    npm run build:renderer
}
npx electron .
