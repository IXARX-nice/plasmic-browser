# Echantillonne la memoire de l'arbre de process Plasma Web (app + WebView2).
#
# Usage :
#   .\measure.ps1
#   .\measure.ps1 -Samples 5 -IntervalSeconds 2
#   .\measure.ps1 -Name plasma-web
#
# Working set = memoire residente. "Private" = octets prives valides.

param(
    [string]$Name = "plasma-web-spike",
    [int]$Samples = 1,
    [int]$IntervalSeconds = 2
)

$ErrorActionPreference = "Stop"

function Get-ProcessTree {
    param([int[]]$RootIds)

    $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name
    $byParent = @{}
    foreach ($p in $all) {
        if (-not $byParent.ContainsKey([int]$p.ParentProcessId)) {
            $byParent[[int]$p.ParentProcessId] = New-Object System.Collections.Generic.List[object]
        }
        $byParent[[int]$p.ParentProcessId].Add($p)
    }

    $result = New-Object System.Collections.Generic.List[object]
    $queue = New-Object System.Collections.Generic.Queue[int]
    foreach ($id in $RootIds) { $queue.Enqueue($id) }
    $seen = @{}

    while ($queue.Count -gt 0) {
        $id = $queue.Dequeue()
        if ($seen.ContainsKey($id)) { continue }
        $seen[$id] = $true
        if ($byParent.ContainsKey($id)) {
            foreach ($child in $byParent[$id]) {
                $result.Add($child)
                $queue.Enqueue([int]$child.ProcessId)
            }
        }
    }
    return $result
}

for ($i = 1; $i -le $Samples; $i++) {
    $roots = @(Get-Process -Name $Name -ErrorAction SilentlyContinue)
    if ($roots.Count -eq 0) {
        Write-Host "Processus '$Name' introuvable." -ForegroundColor Yellow
        exit 1
    }

    $tree = Get-ProcessTree -RootIds ($roots | ForEach-Object { $_.Id })
    $ids = @($roots | ForEach-Object { $_.Id }) + @($tree | ForEach-Object { [int]$_.ProcessId })

    $procs = @()
    foreach ($id in ($ids | Select-Object -Unique)) {
        $p = Get-Process -Id $id -ErrorAction SilentlyContinue
        if ($null -eq $p) { continue }
        $procs += [pscustomobject]@{
            Name       = $p.ProcessName
            Id         = $p.Id
            WorkingSet = [double]$p.WorkingSet64
            Private    = if ($p.PSObject.Properties.Name -contains "PrivateMemorySize64") { [double]$p.PrivateMemorySize64 } else { 0 }
        }
    }

    $ws = ($procs | Measure-Object -Property WorkingSet -Sum).Sum
    $priv = ($procs | Measure-Object -Property Private -Sum).Sum

    Write-Host ""
    Write-Host ("=== Echantillon {0}/{1} - {2} ===" -f $i, $Samples, (Get-Date -Format "HH:mm:ss")) -ForegroundColor Cyan
    $procs |
        Sort-Object WorkingSet -Descending |
        Select-Object Name, Id,
            @{ n = "WorkingSetMB"; e = { [math]::Round($_.WorkingSet / 1MB, 1) } },
            @{ n = "PrivateMB"; e = { [math]::Round($_.Private / 1MB, 1) } } |
        Format-Table -AutoSize | Out-String | Write-Host

    Write-Host ("TOTAL working set : {0:N1} Mo   |   private : {1:N1} Mo   |   process : {2}" -f `
        ($ws / 1MB), ($priv / 1MB), $procs.Count) -ForegroundColor Green

    if ($i -lt $Samples) { Start-Sleep -Seconds $IntervalSeconds }
}
