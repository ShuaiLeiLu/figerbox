# Run on an interactive Windows desktop. Both fixtures live under a new temp
# directory. The no-webview build exercises MyGo's unavailable-runtime result
# without changing the machine's installed WebView2 Runtime.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -Name StartupDlg -Namespace QA -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern bool PostMessage(System.IntPtr hWnd, uint msg, System.UIntPtr wParam, System.IntPtr lParam);
'@
$name = 'fingerbox-startup-' + [guid]::NewGuid().ToString('N')
$temp = [IO.Path]::GetTempPath()
$root = [IO.Directory]::CreateDirectory((Join-Path $temp $name)).FullName
try {
    foreach ($scenario in 'runtime','config') {
        $exe = Join-Path $root "$scenario.exe"
        $options = if ($scenario -eq 'runtime') { @('-tags','mygo_nowebview') } else { @() }
        go build @options '-ldflags=-H=windowsgui' -o $exe ./desktop
        if ($LASTEXITCODE) { throw "Failed to compile $scenario fixture" }
        $start = [Diagnostics.ProcessStartInfo]::new($exe)
        $start.UseShellExecute = $false
        $start.CreateNoWindow = $true
        $start.WorkingDirectory = $root
        $start.Environment['APPDATA'] = $root
        $start.Environment['LOCALAPPDATA'] = $root
        $start.Environment['WEBVIEW2_USER_DATA_FOLDER'] = Join-Path $root 'webview'
        $app = [Diagnostics.Process]::Start($start)
        try {
            $pidFilter = [Windows.Automation.PropertyCondition]::new(
                [Windows.Automation.AutomationElement]::ProcessIdProperty, $app.Id)
            $buttonFilter = [Windows.Automation.PropertyCondition]::new(
                [Windows.Automation.AutomationElement]::ControlTypeProperty,
                [Windows.Automation.ControlType]::Button)
            $deadline = (Get-Date).AddSeconds(15)
            $expected = if ($scenario -eq 'runtime') { 'Microsoft Edge WebView2 Runtime' } else { '重新安装完整的客户端' }
            $confirmed = $false
            do {
                $windows = [Windows.Automation.AutomationElement]::RootElement.FindAll(
                    [Windows.Automation.TreeScope]::Children, $pidFilter)
                foreach ($window in $windows) {
                    $controls = $window.FindAll([Windows.Automation.TreeScope]::Descendants,
                        [Windows.Automation.Condition]::TrueCondition)
                    if (!($controls | Where-Object { $_.Current.Name -like "*$expected*" })) { continue }
                    $button = $window.FindFirst([Windows.Automation.TreeScope]::Descendants, $buttonFilter)
                    if (!$button) {
                        $button = $controls | Where-Object { $_.Current.Name -in @('OK', '确定') } | Select-Object -First 1
                    }
                    $pattern = $null
                    if ($button -and $button.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$pattern) -and $pattern) {
                        $pattern.Invoke()
                        $confirmed = $true
                        break
                    }
                    $hwnd = [IntPtr]::new($window.Current.NativeWindowHandle)
                    if ($hwnd -ne [IntPtr]::Zero) {
                        # WM_COMMAND IDOK (1) then WM_CLOSE (0x0010) to dismiss verified TaskDialog/MessageBox
                        [void][QA.StartupDlg]::PostMessage($hwnd, 0x0111, [UIntPtr]::new([uint32]1), [IntPtr]::Zero)
                        [void][QA.StartupDlg]::PostMessage($hwnd, 0x0010, [UIntPtr]::Zero, [IntPtr]::Zero)
                        $confirmed = $true
                        break
                    }
                }
                if (!$confirmed) { Start-Sleep -Milliseconds 150 }
            } until ($confirmed -or $app.HasExited -or (Get-Date) -gt $deadline)
            if (!$confirmed -or !$app.WaitForExit(5000) -or $app.ExitCode -ne 0) {
                $names = @($controls | ForEach-Object { $_.Current.Name }) -join ' | '
                throw "$scenario recovery failed (confirmed=$confirmed, exited=$($app.HasExited)). Controls: $names"
            }
            Write-Output "PASS: $scenario startup recovery"
        } finally {
            if (!$app.HasExited) { $app.Kill(); $app.WaitForExit() }
            $app.Dispose()
        }
    }
} finally {
    if ((Resolve-Path -LiteralPath $root).Path -eq (Join-Path $temp $name)) {
        Remove-Item -LiteralPath $root -Recurse -Force
    }
}
