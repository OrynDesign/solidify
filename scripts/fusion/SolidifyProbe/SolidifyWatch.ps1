# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.
#
# SolidifyWatch: NOT TRIED ON WINDOWS (written on Linux, where there is neither PowerShell nor Fusion).
# For Windows PowerShell 5.1, nothing to install. Every 30 s it reads the last line of fusion_progress.jsonl, the file that
# SolidifyProbe writes a line to before each test, and keeps its own clock: when the TEXT of that line has not changed for
# StallSeconds and it is the start of a test (`op_start`) or a sign of life of a check of the survey (`survey_progress`, one every
# few seconds while it reads the faces: a line that stops coming is a block), Fusion is taken to be hung inside that test or check. The script writes a line
# {"event": "watchdog_kill", "wall": ...} and closes Fusion (Stop-Process), then stops. (The date and size that Windows shows for a
# file that another process has open can lag behind, so they are not used.) It never opens Fusion again and never starts the script:
# to go on, open Fusion, run SolidifyProbe on the same folders and answer yes to "Riprendere la prova interrotta?" (the line it wrote
# tells the report how long the test had been stuck).
#
# Two limits. -Progress must be the real progress file of the run: if the kit's config.json sets another output_dir than the default
# (~\SolidifyProbe) and -Progress is not given, the script watches nothing and says nothing. And a block in the import or in the scan
# of a model (the last line is neither `op_start` nor `survey_progress`) is not seen: only a block inside a test or a check is.
#
# It closes ALL of Fusion, with whatever else is open in it: use a Fusion that has nothing else, and start the script just before the
# probe (it acts only once the last line has changed since it started, so the file of an old run cannot make it act).
#
#   powershell -ExecutionPolicy Bypass -File SolidifyWatch.ps1                  (leave the window open while the probe runs)
#   powershell -ExecutionPolicy Bypass -File SolidifyWatch.ps1 -StallSeconds 900 -Progress D:\kit\out\fusion_progress.jsonl
#
# StallSeconds must be longer than the slowest test that does return. In the rounds 4 to 6 only one of the 21,121 tests took more than
# 31 s: 1,142 s; it would be closed at 240 s and recorded as a block (the next slowest took 30 s). The checks and the battery of 1.4 are
# not measured yet: for the long run of a kit that has them use -StallSeconds 900 (one call of the survey, as `booleans` on a big file, can be long).
param(
    [string]$Progress = (Join-Path $env:USERPROFILE 'SolidifyProbe\fusion_progress.jsonl'),
    [int]$StallSeconds = 240,
    [int]$PollSeconds = 30
)

$prev, $since, $moved = $null, (Get-Date), $false
Write-Host "SolidifyWatch: guardo $Progress; chiudo Fusion se una prova resta ferma $StallSeconds s. Ctrl+C per fermare."
while ($true) {
    Start-Sleep -Seconds $PollSeconds
    if (-not (Test-Path -LiteralPath $Progress)) { continue }
    $line = Get-Content -LiteralPath $Progress -Tail 5 -Encoding UTF8 | Where-Object { $_.Trim() } | Select-Object -Last 1
    if ($line -ne $prev) {  # every line has its own `t`, so a new text is a sign of life
        if ($null -ne $prev) { $moved = $true }
        $prev, $since = $line, (Get-Date)
    }
    try { $last = $line | ConvertFrom-Json } catch { continue }  # a line cut in the middle: look again at the next turn
    if ($last.event -eq 'run_end' -and $moved) {
        Write-Host 'SolidifyWatch: la prova e'' finita.'
        break
    }
    $stalled = [int]((Get-Date) - $since).TotalSeconds
    if (-not $moved -or ($last.event -ne 'op_start' -and $last.event -ne 'survey_progress') -or $stalled -lt $StallSeconds) { continue }
    $wall = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()  # the same clock as the "wall" of the lines that the script writes
    Write-Host "SolidifyWatch: $($last.model), prova $($last.op) su $($last.target), ferma da $stalled s: chiudo Fusion."
    Get-Process -Name Fusion360 -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Seconds 3  # the file is still open in Fusion until it is gone
    $text = "`n" + '{"event": "watchdog_kill", "wall": ' + $wall + ', "stalled_s": ' + $stalled + '}' + "`n"
    [System.IO.File]::AppendAllText($Progress, $text, (New-Object System.Text.UTF8Encoding($false)))  # no byte order mark inside the file
    Write-Host 'SolidifyWatch: fatto. Riaprire Fusion e rilanciare SolidifyProbe sulle stesse cartelle (riprendera'' da dove si era fermato).'
    break
}
