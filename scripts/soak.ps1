# LowMonitor soak ölçümü (spek §12 Performans). Yönetici hakkı istemez; yeniden başlatmaya dayanıklıdır:
# sürekli çalışan bir süreç yoktur, zamanlanmış görev her aralıkta tek örnek alıp çıkar.
#   Başlat : pwsh -File scripts\soak.ps1 -Install -Name v1.7.1 [-Hours 24] [-IntervalMin 5]
#   Rapor  : pwsh -File scripts\soak.ps1 -Report -Name v1.7.1
#   Durdur : pwsh -File scripts\soak.ps1 -Uninstall -Name v1.7.1
#   Sınama : pwsh -File scripts\soak.ps1 -SelfTest
# Veri docs\olcumler\soak\<ad>\ altında. Süre "ölçülen süre"dir: kapalı / uykuda geçen zaman sayılmaz,
# yeniden başlatma yalnız bir aralık kaybettirir. Bilgisayar ölçüm sürerken kullanılabilir: klavye / fareye
# dokunulmayan aralıklar raporda "Boşta" sütununda ayrıca verilir. Hedef süre dolunca görev kendini kaldırır.
param(
    [switch]$Install, [switch]$Sample, [switch]$Report, [switch]$Uninstall, [switch]$SelfTest,
    [string]$Name,
    [string]$Dir,
    [double]$Hours = 24,
    [int]$IntervalMin = 5
)
$ErrorActionPreference = 'Stop'

# Ardışık iki örnek arası en çok 1,5 aralık ve aynı açılış ise ölçülmüş sayılır
function Get-Summary($rows, [int]$intervalSec) {
    $valid = 0.0
    $times = @($rows | Group-Object ts | Sort-Object Name | ForEach-Object { $_.Group[0] })
    for ($i = 1; $i -lt $times.Count; $i++) {
        $dt = ([datetime]$times[$i].ts - [datetime]$times[$i - 1].ts).TotalSeconds
        if ($dt -gt 0 -and $dt -le 1.5 * $intervalSec -and $times[$i].boot -eq $times[$i - 1].boot) { $valid += $dt }
    }
    $procs = foreach ($g in @($rows | Where-Object name | Group-Object { "$($_.name)|$($_.path)" })) {
        $list = @($g.Group | Sort-Object ts)
        $cpu = 0.0; $sec = 0.0; $idleCpu = 0.0; $idleSec = 0.0
        $prev = @{}
        foreach ($r in $list) {
            $key = "$($r.pid)|$($r.start)"
            $p = $prev[$key]
            if ($p) {
                $dt = ([datetime]$r.ts - [datetime]$p.ts).TotalSeconds
                if ($dt -gt 0 -and $dt -le 1.5 * $intervalSec) {
                    $used = [long]$r.cpu_ms - [long]$p.cpu_ms
                    $cpu += $used; $sec += $dt
                    # Aralık boyunca hiç giriş yok. shortcut: arka plandaki derleme / ajan boşta sayılır, gerekirse sistem CPU'su da yazılır
                    if ([long]$r.idle_s -ge $dt) { $idleCpu += $used; $idleSec += $dt }
                }
            }
            $prev[$key] = $r
        }
        $m = $list | ForEach-Object { [long]$_.private_kb / 1024 } | Measure-Object -Average -Maximum
        [pscustomobject]@{
            name = $list[0].name; path = $list[0].path; samples = $list.Count; pids = $prev.Count
            cpu_ms_s = if ($sec) { [math]::Round($cpu / $sec, 2) } else { $null }
            idle_ms_s = if ($idleSec) { [math]::Round($idleCpu / $idleSec, 2) } else { $null }; idle_h = [math]::Round($idleSec / 3600, 1)
            private_mb_avg = [math]::Round($m.Average, 1); private_mb_max = [math]::Round($m.Maximum, 1)
            private_ws_kb_last = $list[-1].private_ws_kb
            handles_first = $list[0].handles; handles_last = $list[-1].handles
        }
    }
    [pscustomobject]@{ valid_sec = $valid; procs = @($procs) }
}

function Write-Report([string]$d) {
    $cfg = Get-Content -LiteralPath "$d\config.json" -Raw | ConvertFrom-Json
    $s = Get-Summary (Import-Csv -LiteralPath "$d\samples.csv") ($cfg.interval_min * 60)
    $cores = [Environment]::ProcessorCount
    $md = @("# Soak: $(Split-Path -Leaf $d)", '',
        "Ölçülen süre: $([math]::Round($s.valid_sec / 3600, 2)) / $($cfg.hours) sa · aralık $($cfg.interval_min) dk · $cores mantıksal çekirdek", '',
        '| Süreç | Yol | Örnek | Yeniden açılış | CPU ms/s | Boşta CPU ms/s (süre) | Toplam CPU % | Private MB ort / en çok | Private WS KB (son) | Handle ilk → son |',
        '|---|---|---|---|---|---|---|---|---|---|')
    foreach ($p in $s.procs) {
        $pct = if ($null -ne $p.cpu_ms_s) { [math]::Round($p.cpu_ms_s / 10 / $cores, 4) }
        $md += "| $($p.name) | $($p.path) | $($p.samples) | $($p.pids - 1) | $($p.cpu_ms_s) | $($p.idle_ms_s) ($($p.idle_h) sa) | $pct | $($p.private_mb_avg) / $($p.private_mb_max) | $($p.private_ws_kb_last) | $($p.handles_first) → $($p.handles_last) |"
    }
    $md | Set-Content -LiteralPath "$d\report.md" -Encoding UTF8
    $s
}

if ($SelfTest) {
    function Row($ts, $boot, $procId, $cpu, $idle) {
        [pscustomobject]@{ ts = $ts; boot = $boot; name = 't'; path = 'x'; pid = $procId; start = $procId; cpu_ms = $cpu; idle_s = $idle; private_kb = 1024; private_ws_kb = 1; handles = 1 }
    }
    # iki ölçülen aralık (ilki kullanımda 3 ms/s, ikincisi boşta 1 ms/s), arada yeniden başlatma (yeni açılış, yeni pid): o aralık sayılmaz
    $s = Get-Summary @(
        (Row '2026-01-01T10:00:00' 'a' 1 0 0), (Row '2026-01-01T10:05:00' 'a' 1 900 20),
        (Row '2026-01-01T11:00:00' 'b' 2 100 0), (Row '2026-01-01T11:05:00' 'b' 2 400 300)) 300
    if ($s.valid_sec -ne 600 -or $s.procs[0].cpu_ms_s -ne 2 -or $s.procs[0].pids -ne 2 -or
        $s.procs[0].idle_ms_s -ne 1 -or $s.procs[0].idle_h -ne 0.1) { throw "SelfTest: $($s | ConvertTo-Json -Depth 3)" }
    'SelfTest tamam'
    return
}

if (-not $Dir) {
    if (-not $Name) { throw '-Name gerekli' }
    $Dir = Join-Path (Split-Path -Parent $PSScriptRoot) "docs\olcumler\soak\$Name"
}
$task = "LowMonitor-soak-$(Split-Path -Leaf $Dir)"

if ($Install) {
    if (Test-Path -LiteralPath "$Dir\samples.csv") { throw "$Dir zaten veri içeriyor; başka -Name ver" }
    New-Item -ItemType Directory -Force -Path $Dir | Out-Null
    @{ hours = $Hours; interval_min = $IntervalMin } | ConvertTo-Json | Set-Content -LiteralPath "$Dir\config.json" -Encoding UTF8
    # Kopya: dal değişse de görev aynı betiği bulur
    Copy-Item -LiteralPath $PSCommandPath -Destination "$Dir\soak.ps1"
    $action = New-ScheduledTaskAction -Execute 'conhost.exe' -Argument "--headless powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$Dir\soak.ps1`" -Sample -Dir `"$Dir`""
    $trigger = New-ScheduledTaskTrigger -Once -At (Get-Date).AddSeconds(5) -RepetitionInterval (New-TimeSpan -Minutes $IntervalMin)
    $settings = New-ScheduledTaskSettingsSet -StartWhenAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew
    Register-ScheduledTask -TaskName $task -Action $action -Trigger $trigger -Settings $settings | Out-Null
    "Başladı: $task → $Dir"
    return
}

if ($Sample) {
    # Test exe'leri (lowmon_ai-<özet>.exe, lowmon-endtest.exe) ölçüme karışmasın
    $own = "Name like 'lowmon%' and not Name like 'lowmon[_]%' and Name != 'lowmon-endtest.exe'"
    Add-Type -Namespace LowMon -Name Input -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] struct Info { public uint Size; public uint Tick; }
[DllImport("user32.dll")] static extern bool GetLastInputInfo(ref Info i);
public static long IdleSeconds() {
    var i = new Info(); i.Size = 8;
    return GetLastInputInfo(ref i) ? unchecked((uint)Environment.TickCount - i.Tick) / 1000 : 0;
}
'@
    $idle = [LowMon.Input]::IdleSeconds()
    $now = Get-Date -Format s
    $boot = (Get-CimInstance Win32_OperatingSystem).LastBootUpTime.ToString('s')
    $ws = @{}
    Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter $own | ForEach-Object { $ws[[int]$_.IDProcess] = [long]($_.WorkingSetPrivate / 1KB) }
    $rows = @(Get-CimInstance Win32_Process -Filter $own | ForEach-Object {
            [pscustomobject]@{
                ts = $now; boot = $boot; name = $_.Name; pid = $_.ProcessId
                start = "$($_.CreationDate.Ticks)"
                cpu_ms = [long](($_.KernelModeTime + $_.UserModeTime) / 10000)
                private_kb = [long]($_.PrivatePageCount / 1KB); private_ws_kb = $ws[[int]$_.ProcessId]
                handles = $_.HandleCount; threads = $_.ThreadCount; path = $_.ExecutablePath; idle_s = $idle
            }
        })
    # Hiç süreç yoksa boş ad: ölçüm sürüyor ama LowMonitor çalışmıyor izi
    if (-not $rows) { $rows = @([pscustomobject]@{ ts = $now; boot = $boot; name = ''; pid = ''; start = ''; cpu_ms = ''; private_kb = ''; private_ws_kb = ''; handles = ''; threads = ''; path = ''; idle_s = $idle }) }
    $rows | Export-Csv -LiteralPath "$Dir\samples.csv" -Append -NoTypeInformation -Encoding UTF8
    $s = Write-Report $Dir
    if ($s.valid_sec -ge (Get-Content -LiteralPath "$Dir\config.json" -Raw | ConvertFrom-Json).hours * 3600) {
        Unregister-ScheduledTask -TaskName $task -Confirm:$false
    }
    return
}

if ($Report) { $null = Write-Report $Dir; Get-Content -LiteralPath "$Dir\report.md" -Encoding UTF8; return }
if ($Uninstall) { Unregister-ScheduledTask -TaskName $task -Confirm:$false; "Kaldırıldı: $task"; return }
throw 'Bir eylem seç: -Install, -Report, -Uninstall ya da -SelfTest'
