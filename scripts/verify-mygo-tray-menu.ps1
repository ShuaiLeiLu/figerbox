param(
    [Parameter(Mandatory)][int]$ShellPid,
    [Parameter(Mandatory)][long]$TrayHost,
    [Parameter(Mandatory)][long]$MainWindow,
    [Parameter(Mandatory)][ValidateSet('显示主窗口','退出')][string]$Label
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -Name TrayMenu -Namespace QA -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern bool PostMessage(IntPtr h, uint msg, UIntPtr w, IntPtr l);
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern IntPtr SendMessageTimeout(IntPtr h, uint msg, UIntPtr w, IntPtr l, uint flags, uint timeout, out UIntPtr result);
[System.Runtime.InteropServices.DllImport("user32.dll")]
public static extern uint GetMenuItemID(IntPtr menu, int index);
'@
$handle = [IntPtr]::new($TrayHost)
[uint32]$owner = 0
[void][QA.TrayMenu]::GetWindowThreadProcessId($handle, [ref]$owner)
if ($owner -ne $ShellPid) { throw 'Tray host does not belong to the test process' }
$window = [IntPtr]::new($MainWindow)
[void][QA.TrayMenu]::GetWindowThreadProcessId($window, [ref]$owner)
if ($owner -ne $ShellPid) { throw 'Window does not belong to the test process' }
# MyGo v0.10.0 receives the shell notification area's right-button release
# through WM_APP+3. Only open the menu owned by the disposable client.
if (![QA.TrayMenu]::PostMessage($handle, 0x8003, [UIntPtr]::new([uint32]1), [IntPtr]::new(0x0205))) {
    throw 'Tray menu could not be opened'
}
$pidFilter = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ProcessIdProperty, $ShellPid)
$menuFilter = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ClassNameProperty, '#32768')
$menuOwner = [Windows.Automation.AndCondition]::new($pidFilter, $menuFilter)
$itemFilter = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::MenuItem)
$deadline = (Get-Date).AddSeconds(8)
do {
    $menu = [Windows.Automation.AutomationElement]::RootElement.FindFirst([Windows.Automation.TreeScope]::Children, $menuOwner)
    if ($menu) {
        $items = @($menu.FindAll([Windows.Automation.TreeScope]::Children, $itemFilter))
        if ($items.Count -eq 2) {
            $names = @($items | ForEach-Object { $_.Current.Name })
            if (($names -join '|') -ne '显示主窗口|退出') { throw "Unexpected tray menu: $names" }
            # Read the active HMENU via MN_GETHMENU. Dispatch its command to
            # the fixture window, without sending desktop-wide mouse or keys.
            $popup = [IntPtr]::new($menu.Current.NativeWindowHandle)
            [UIntPtr]$nativeMenu = [UIntPtr]::Zero
            if (![QA.TrayMenu]::SendMessageTimeout($popup, 0x01E1, [UIntPtr]::Zero, [IntPtr]::Zero, 2, 3000, [ref]$nativeMenu).ToInt64()) { throw 'Menu handle unavailable' }
            $command = [QA.TrayMenu]::GetMenuItemID([IntPtr]::new([long]$nativeMenu.ToUInt64()), $names.IndexOf($Label))
            if (!$command -or $command -eq [uint32]::MaxValue) { throw 'Menu item has no command' }
            [UIntPtr]$result = [UIntPtr]::Zero
            if (![QA.TrayMenu]::SendMessageTimeout($window, 0x0111, [UIntPtr]::new($command), [IntPtr]::Zero, 2, 5000, [ref]$result).ToInt64()) { throw 'Menu handler did not return' }
            [void][QA.TrayMenu]::PostMessage($handle, 0x001F, [UIntPtr]::Zero, [IntPtr]::Zero)
            return
        }
    }
    Start-Sleep -Milliseconds 100
} until ((Get-Date) -gt $deadline)
throw 'Timed out reading the test application tray menu'
