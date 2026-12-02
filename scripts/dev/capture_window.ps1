# Captura a janela "PokeAFK Hub" de um processo (interface + quadros do jogo, como aparece na
# tela), mesmo que esteja coberta por outra janela. Uso: capture_window.ps1 -ProcessId <pid> -Out <png>
param(
  [Parameter(Mandatory = $true)][int]$ProcessId,
  [Parameter(Mandatory = $true)][string]$Out
)
Add-Type -AssemblyName System.Drawing
Add-Type -Namespace PAHCap -Name W -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
[DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
public delegate bool EnumProc(IntPtr h, IntPtr l);
[StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
'@
[void][PAHCap.W]::SetProcessDPIAware()
$script:hwnd = [IntPtr]::Zero
$cb = [PAHCap.W+EnumProc]{ param($h, $l)
  $wp = 0; [void][PAHCap.W]::GetWindowThreadProcessId($h, [ref]$wp)
  if ($wp -eq $ProcessId) { $sb = New-Object System.Text.StringBuilder 256; [void][PAHCap.W]::GetWindowText($h, $sb, 256); if ($sb.ToString() -eq 'PokeAFK Hub') { $script:hwnd = $h } }
  return $true }
[void][PAHCap.W]::EnumWindows($cb, [IntPtr]::Zero)
if ($script:hwnd -eq [IntPtr]::Zero) { "janela não encontrada"; exit 1 }
$r = New-Object PAHCap.W+RECT
[void][PAHCap.W]::GetWindowRect($script:hwnd, [ref]$r)
$w = $r.Right - $r.Left; $h = $r.Bottom - $r.Top
$bmp = New-Object System.Drawing.Bitmap $w, $h
$g = [System.Drawing.Graphics]::FromImage($bmp)
$hdc = $g.GetHdc()
# PW_RENDERFULLCONTENT (2): inclui o conteúdo do WebView2 (DirectComposition).
$ok = [PAHCap.W]::PrintWindow($script:hwnd, $hdc, 2)
$g.ReleaseHdc($hdc); $g.Dispose()
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
"capturado=$ok ${w}x${h} $Out"
