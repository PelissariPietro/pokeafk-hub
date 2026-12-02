# Teste isolado: roda uma cópia do Hub com pasta de dados própria (não toca no uso real, que
# pode estar aberto ao mesmo tempo), executa um roteiro CDP na INTERFACE do Hub, fecha e apaga
# a pasta.
#
# Use o executável de DEBUG (`npm run build:debug`): só ele aceita POKEAFK_HUB_DEVTOOLS_PORT.
# O roteiro mexe só na interface do Hub; das páginas do jogo ele lê apenas o título e a URL.
param(
  [Parameter(Mandatory = $true)][string]$Exe,
  [Parameter(Mandatory = $true)][string]$Driver,
  [Parameter(Mandatory = $true)][string]$OutDir,
  [string]$Extra = "",
  [int]$Port = 9351
)
$profileDir = Join-Path $OutDir 'profile'
New-Item -ItemType Directory -Force $OutDir, $profileDir | Out-Null

$env:POKEAFK_HUB_DEBUG = '1'
$env:POKEAFK_HUB_DEVTOOLS_PORT = "$Port"
$env:POKEAFK_HUB_PROFILE_DIR = $profileDir
$p = Start-Process -FilePath $Exe -PassThru
node $Driver $Port $OutDir $profileDir $p.Id $Extra 2>&1 | Out-File -Encoding utf8 (Join-Path $OutDir 'driver.log')

# Fecha a janela principal desta cópia pelo processo, não pelo título (o Hub do usuário pode
# estar aberto ao mesmo tempo).
$null = $p.Refresh()
Add-Type -Namespace PAH -Name U -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
public delegate bool EnumProc(IntPtr h, IntPtr l);
'@
$targetPid = [uint32]$p.Id
$script:mainHwnd = [IntPtr]::Zero
$cb = [PAH.U+EnumProc]{ param($h, $l)
  $wp = 0; [void][PAH.U]::GetWindowThreadProcessId($h, [ref]$wp)
  if ($wp -eq $targetPid) { $sb = New-Object System.Text.StringBuilder 256; [void][PAH.U]::GetWindowText($h, $sb, 256); if ($sb.ToString() -eq 'PokeAFK Hub') { $script:mainHwnd = $h } }
  return $true }
[void][PAH.U]::EnumWindows($cb, [IntPtr]::Zero)
"janela_principal_encontrada=" + ($script:mainHwnd -ne [IntPtr]::Zero)
[void][PAH.U]::PostMessage($script:mainHwnd, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
$closed = $p.WaitForExit(15000)
Start-Sleep -Seconds 6
$escaped = [regex]::Escape($profileDir)
$left = @(Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Where-Object { $_.CommandLine -match $escaped })
Copy-Item (Join-Path $profileDir 'debug.log') (Join-Path $OutDir 'debug.log') -ErrorAction SilentlyContinue
Copy-Item (Join-Path $profileDir 'settings.json') (Join-Path $OutDir 'settings.json') -ErrorAction SilentlyContinue
"fechou_normal=$closed processos_restantes=$($left.Count)"
foreach ($proc in $left) { try { Stop-Process -Id $proc.ProcessId -Force -ErrorAction Stop } catch {} }
if (-not $closed) { try { Stop-Process -Id $p.Id -Force -ErrorAction Stop } catch {} }
for ($i = 0; $i -lt 10 -and (Test-Path $profileDir); $i++) {
  Start-Sleep -Seconds 2
  try { Remove-Item $profileDir -Recurse -Force -Confirm:$false -ErrorAction Stop } catch {}
}
"perfil_de_teste_removido=" + (-not (Test-Path $profileDir))
