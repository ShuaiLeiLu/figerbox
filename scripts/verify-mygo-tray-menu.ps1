param(
    [Parameter(Mandatory)][int]$ShellPid,
    [Parameter(Mandatory)][long]$TrayHost,
    [Parameter(Mandatory)][long]$MainWindow,
    [Parameter(Mandatory)][ValidateSet('显示主窗口','退出')][string]$Label
)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

namespace QA {
    public static class TrayMenu {
        public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

        [DllImport("user32.dll")]
        public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        public static extern int GetClassName(IntPtr hWnd, StringBuilder lpClassName, int nMaxCount);
        [DllImport("user32.dll")]
        public static extern bool IsWindowVisible(IntPtr hWnd);
        [DllImport("user32.dll")]
        public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
        [DllImport("user32.dll")]
        public static extern bool AllowSetForegroundWindow(int dwProcessId);
        [DllImport("user32.dll")]
        public static extern bool PostMessage(IntPtr h, uint msg, UIntPtr w, IntPtr l);
        [DllImport("user32.dll")]
        public static extern IntPtr SendMessageTimeout(IntPtr h, uint msg, UIntPtr w, IntPtr l, uint flags, uint timeout, out UIntPtr result);
        [DllImport("user32.dll")]
        public static extern int GetMenuItemCount(IntPtr hMenu);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        public static extern int GetMenuString(IntPtr hMenu, uint uIDItem, StringBuilder lpString, int nMaxCount, uint uFlag);
        [DllImport("user32.dll")]
        public static extern uint GetMenuItemID(IntPtr menu, int index);

        public static IntPtr FindPopupMenu(uint targetPid) {
            IntPtr found = IntPtr.Zero;
            EnumWindows((hWnd, lParam) => {
                uint pid = 0;
                GetWindowThreadProcessId(hWnd, out pid);
                if (pid != targetPid || !IsWindowVisible(hWnd)) return true;
                var cls = new StringBuilder(64);
                GetClassName(hWnd, cls, cls.Capacity);
                if (cls.ToString() == "#32768") {
                    found = hWnd;
                    return false;
                }
                return true;
            }, IntPtr.Zero);
            return found;
        }

        public static string[] ReadMenuLabels(IntPtr hMenu) {
            int count = GetMenuItemCount(hMenu);
            if (count < 0) return new string[0];
            var labels = new List<string>(count);
            for (int i = 0; i < count; i++) {
                var sb = new StringBuilder(256);
                GetMenuString(hMenu, (uint)i, sb, sb.Capacity, 0x00000400); // MF_BYPOSITION
                labels.Add(sb.ToString());
            }
            return labels.ToArray();
        }
    }
}
'@

$handle = [IntPtr]::new($TrayHost)
[uint32]$owner = 0
[void][QA.TrayMenu]::GetWindowThreadProcessId($handle, [ref]$owner)
if ($owner -ne $ShellPid) { throw 'Tray host does not belong to the test process' }
$window = [IntPtr]::new($MainWindow)
[void][QA.TrayMenu]::GetWindowThreadProcessId($window, [ref]$owner)
if ($owner -ne $ShellPid) { throw 'Window does not belong to the test process' }

# Ensure no lingering popup menu from a prior activation is still closing.
$closeDeadline = (Get-Date).AddSeconds(3)
while ([QA.TrayMenu]::FindPopupMenu([uint32]$ShellPid) -ne [IntPtr]::Zero -and (Get-Date) -lt $closeDeadline) {
    [void][QA.TrayMenu]::PostMessage($handle, 0x001F, [UIntPtr]::Zero, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 50
}

# Permit the hidden tray host process to take foreground focus so TrackPopupMenuEx stays open.
[void][QA.TrayMenu]::AllowSetForegroundWindow($ShellPid)

# MyGo v0.10.0 receives the shell notification area's right-button release
# through WM_APP+3. Only open the menu owned by the disposable client.
if (![QA.TrayMenu]::PostMessage($handle, 0x8003, [UIntPtr]::new([uint32]1), [IntPtr]::new(0x0205))) {
    throw 'Tray menu could not be opened'
}

$deadline = (Get-Date).AddSeconds(8)
do {
    $popup = [QA.TrayMenu]::FindPopupMenu([uint32]$ShellPid)
    if ($popup -ne [IntPtr]::Zero) {
        [UIntPtr]$nativeMenu = [UIntPtr]::Zero
        if ([QA.TrayMenu]::SendMessageTimeout($popup, 0x01E1, [UIntPtr]::Zero, [IntPtr]::Zero, 2, 3000, [ref]$nativeMenu).ToInt64() -and $nativeMenu -ne [UIntPtr]::Zero) {
            $hMenu = [IntPtr]::new([long]$nativeMenu.ToUInt64())
            $names = @([QA.TrayMenu]::ReadMenuLabels($hMenu))
            if ($names.Count -eq 2) {
                if (($names -join '|') -ne '显示主窗口|退出') { throw "Unexpected tray menu: $($names -join '|')" }
                $command = [QA.TrayMenu]::GetMenuItemID($hMenu, [Array]::IndexOf($names, $Label))
                if (!$command -or $command -eq [uint32]::MaxValue) { throw 'Menu item has no command' }
                [UIntPtr]$result = [UIntPtr]::Zero
                if (![QA.TrayMenu]::SendMessageTimeout($window, 0x0111, [UIntPtr]::new($command), [IntPtr]::Zero, 2, 5000, [ref]$result).ToInt64()) { throw 'Menu handler did not return' }
                # Dismiss the modal popup loop and wait for it to close before returning.
                [void][QA.TrayMenu]::PostMessage($popup, 0x001F, [UIntPtr]::Zero, [IntPtr]::Zero)
                [void][QA.TrayMenu]::PostMessage($handle, 0x001F, [UIntPtr]::Zero, [IntPtr]::Zero)
                $dismissDeadline = (Get-Date).AddSeconds(3)
                while ([QA.TrayMenu]::FindPopupMenu([uint32]$ShellPid) -ne [IntPtr]::Zero -and (Get-Date) -lt $dismissDeadline) {
                    Start-Sleep -Milliseconds 50
                }
                return
            }
        }
    }
    Start-Sleep -Milliseconds 100
} until ((Get-Date) -gt $deadline)
throw 'Timed out reading the test application tray menu'
