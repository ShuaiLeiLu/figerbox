param(
    [Parameter(Mandatory)][int]$ShellPid,
    [Parameter(Mandatory)][ValidateSet('Accept','Cancel')][string]$Action
)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class TestFileDialog {
    delegate bool Callback(IntPtr hwnd, IntPtr context);
    [DllImport("user32.dll")] static extern bool EnumWindows(Callback cb, IntPtr context);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd, StringBuilder text, int length);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr hwnd, uint cmd);
    [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr hwnd, int id);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr wParam, IntPtr lParam);

    public static bool Press(uint pid, int buttonId) {
        bool sent = false;
        EnumWindows(delegate(IntPtr hwnd, IntPtr unused) {
            uint windowPid, ownerPid;
            GetWindowThreadProcessId(hwnd, out windowPid);
            if (windowPid != pid || !IsWindowVisible(hwnd)) return true;
            GetWindowThreadProcessId(GetWindow(hwnd, 4), out ownerPid);
            if (ownerPid != pid) return true;
            var name = new StringBuilder(64);
            GetClassName(hwnd, name, name.Capacity);
            if (name.ToString() != "#32770") return true;
            var button = GetDlgItem(hwnd, buttonId);
            if (button == IntPtr.Zero || !IsWindowEnabled(button)) return true;
            sent = PostMessage(hwnd, 0x0111, new IntPtr(buttonId), button);
            return !sent;
        }, IntPtr.Zero);
        return sent;
    }
}
'@
$button = if ($Action -eq 'Accept') { 1 } else { 2 }
$until = (Get-Date).AddSeconds(12)
do {
    if ([TestFileDialog]::Press($ShellPid, $button)) { return }
    Start-Sleep -Milliseconds 100
} until ((Get-Date) -ge $until)
throw 'The isolated shell did not present an owned file dialog'
