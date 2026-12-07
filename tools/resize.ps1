param([int]$W = 1440, [int]$H = 900)

Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class WinEnum {
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f);
  public struct RECT { public int Left, Top, Right, Bottom; }
}
"@

$script:found = [IntPtr]::Zero
$script:area = 0
$script:rect = ""

$cb = [WinEnum+EnumProc]{
  param([IntPtr]$h, [IntPtr]$l)
  if (-not [WinEnum]::IsWindowVisible($h)) { return $true }
  $sb = New-Object System.Text.StringBuilder 256
  [void][WinEnum]::GetWindowText($h, $sb, 256)
  if ($sb.ToString() -ne 'KURO') { return $true }
  $r = New-Object WinEnum+RECT
  [void][WinEnum]::GetWindowRect($h, [ref]$r)
  $a = ($r.Right - $r.Left) * ($r.Bottom - $r.Top)
  if ($a -gt $script:area) {
    $script:area = $a
    $script:found = $h
    $script:rect = "$($r.Right - $r.Left)x$($r.Bottom - $r.Top)"
  }
  return $true
}

[void][WinEnum]::EnumWindows($cb, [IntPtr]::Zero)
if ($script:found -eq [IntPtr]::Zero) { Write-Output "no KURO window"; exit 1 }

Write-Output "before: $($script:rect)"
# SWP_NOZORDER | SWP_NOACTIVATE
[void][WinEnum]::SetWindowPos($script:found, [IntPtr]::Zero, 30, 30, $W, $H, 0x0014)
Start-Sleep -Milliseconds 400
$r2 = New-Object WinEnum+RECT
[void][WinEnum]::GetWindowRect($script:found, [ref]$r2)
Write-Output "after: $($r2.Right - $r2.Left)x$($r2.Bottom - $r2.Top)"
