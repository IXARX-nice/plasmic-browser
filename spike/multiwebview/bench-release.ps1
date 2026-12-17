# Mesure du spike en release : demarrage, creation d'onglet, memoire.
# Usage : .\bench-release.ps1 -Counts 0,1,3,10
param(
    [string]$Counts = "0,1,3,10",
    [string]$Url = "https://example.com/",
    [int]$SettleSeconds = 25
)

$CountList = $Counts -split "[,\s]+" | Where-Object { $_ -ne "" } | ForEach-Object { [int]$_ }

$ErrorActionPreference = "Stop"
$exe = Join-Path $PSScriptRoot "target\release\plasma-web-spike.exe"
if (-not (Test-Path $exe)) { throw "binaire release absent : $exe" }

Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public class Bench {
  [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr parent, EnumProc cb, IntPtr lp);
  public delegate bool EnumProc(IntPtr h, IntPtr lp);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
}
"@

function Get-ChromeStats {
    param([IntPtr]$Main)
    $script:found = $null
    $cb = [Bench+EnumProc]{
        param($h, $lp)
        $sb = New-Object System.Text.StringBuilder 512
        [Bench]::GetWindowText($h, $sb, 512) | Out-Null
        if ($sb.ToString().StartsWith("PW|")) { $script:found = $sb.ToString() }
        return $true
    }
    [Bench]::EnumChildWindows($Main, $cb, [IntPtr]::Zero) | Out-Null
    return $script:found
}

foreach ($n in $CountList) {
    Get-Process -Name plasma-web-spike -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Get-Process -Name msedgewebview2 -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 3

    $env:PW_SPIKE_TABS = "$n"
    $env:PW_SPIKE_URL = $Url
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $proc = Start-Process -FilePath $exe -PassThru
    $title = $null
    $deadline = (Get-Date).AddSeconds($SettleSeconds)
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 250
        $proc.Refresh()
        if ($proc.HasExited) { break }
        $title = Get-ChromeStats -Main $proc.MainWindowHandle
        if ($title) { break }
    }
    $readyMs = $sw.ElapsedMilliseconds
    Start-Sleep -Seconds 6  # laisser les pages se stabiliser
    $title = Get-ChromeStats -Main $proc.MainWindowHandle

    $rows = powershell -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "measure.ps1") -Samples 1 -Name plasma-web-spike
    $total = ($rows | Select-String -Pattern "TOTAL" | Select-Object -First 1).ToString()

    Write-Host ("onglets={0} | chrome pret={1} ms | {2} | {3}" -f $n, $readyMs, $title, ($total -replace "TOTAL ", "").Trim())
    Get-Process -Name plasma-web-spike -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 3
}

Remove-Item Env:PW_SPIKE_TABS -ErrorAction SilentlyContinue
Remove-Item Env:PW_SPIKE_URL -ErrorAction SilentlyContinue
