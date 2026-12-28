param(
    [ValidateSet('Search', 'Apply')]
    [string]$Mode = 'Search',
    [string]$OutputFile,
    [string]$JobFile,
    [string]$JobJson = '',
    [string]$PipeName = '',
    [string]$StateFile
)

# UTILHELP_HELPER_BODY
$ErrorActionPreference = 'Stop'

# Атомарная запись JSON в UTF-8 без BOM: временный файл + Move-Item -Force.
function Write-JsonAtomic {
    param([string]$Path, $Object)
    if ([string]::IsNullOrWhiteSpace($Path)) { throw 'Не задан путь для записи JSON' }
    $dir = Split-Path -Parent $Path
    if ($dir -and -not (Test-Path -LiteralPath $dir)) {
        New-Item -ItemType Directory -Path $dir -Force | Out-Null
    }
    $json = ConvertTo-Json -InputObject $Object -Depth 8
    $utf8 = New-Object System.Text.UTF8Encoding($false)
    $tmp = "$Path.$PID.tmp"
    [System.IO.File]::WriteAllText($tmp, $json, $utf8)
    Move-Item -LiteralPath $tmp -Destination $Path -Force
}

function Format-HResult {
    param($Value)
    try {
        $h = [int64]$Value
        return ('0x{0:X8}' -f ($h -band 0xFFFFFFFFL))
    } catch {
        return '0x00000000'
    }
}

# Режим Search: поиск неприменённых драйверных обновлений без прав администратора.
function Invoke-Search {
    $result = [ordered]@{ ok = $false; error = $null; updates = @() }
    try {
        if ([string]::IsNullOrWhiteSpace($OutputFile)) { throw 'Не задан путь для результата поиска' }
        $session = New-Object -ComObject Microsoft.Update.Session
        $searcher = $session.CreateUpdateSearcher()
        $searchResult = $searcher.Search("IsInstalled=0 and Type='Driver'")
        $list = New-Object System.Collections.ArrayList
        $count = [int]$searchResult.Updates.Count
        for ($i = 0; $i -lt $count; $i++) {
            $u = $searchResult.Updates.Item($i)
            $updId = ''
            try { $updId = [string]$u.Identity.UpdateID } catch { $updId = '' }
            $title = ''
            try { $title = [string]$u.Title } catch { $title = '' }
            $desc = $null
            try {
                $dv = [string]$u.Description
                if (-not [string]::IsNullOrWhiteSpace($dv)) { $desc = $dv }
            } catch { $desc = $null }
            $driverClass = $null
            try {
                $dc = [string]$u.DriverClass
                if (-not [string]::IsNullOrWhiteSpace($dc)) { $driverClass = $dc }
            } catch { $driverClass = $null }
            $provider = $null
            try {
                $pv = [string]$u.DriverProvider
                if (-not [string]::IsNullOrWhiteSpace($pv)) { $provider = $pv }
            } catch { $provider = $null }
            $hardwareId = $null
            try {
                $h = $u.DriverHardwareID
                if ($null -ne $h) {
                    if ($h -is [System.Array]) {
                        $parts = @($h | ForEach-Object { [string]$_ } | Where-Object { -not [string]::IsNullOrWhiteSpace($_) })
                        if ($parts.Count -gt 0) { $hardwareId = $parts -join ';' }
                    } else {
                        $hs = [string]$h
                        if (-not [string]::IsNullOrWhiteSpace($hs)) { $hardwareId = $hs }
                    }
                }
            } catch { $hardwareId = $null }
            $model = $null
            try {
                $mv = [string]$u.DriverModel
                if (-not [string]::IsNullOrWhiteSpace($mv)) { $model = $mv }
            } catch { $model = $null }
            $date = $null
            try {
                $d = $u.DriverVerDate
                if ($null -ne $d) { $date = ([datetime]$d).ToString('yyyy-MM-dd') }
            } catch { $date = $null }
            $size = $null
            try {
                $s = $u.MaxDownloadSize
                if ($null -ne $s) { $size = [int64]$s }
            } catch { $size = $null }
            $reboot = $false
            try { $reboot = [bool]$u.RebootRequired } catch { $reboot = $false }
            $kb = @()
            try {
                $kb = @($u.KBArticleIDs | ForEach-Object { [string][int]$_ })
            } catch { $kb = @() }
            [void]$list.Add([ordered]@{
                update_id       = $updId
                title           = $title
                description     = $desc
                driver_class    = $driverClass
                provider        = $provider
                hardware_id     = $hardwareId
                model           = $model
                date            = $date
                size_bytes      = $size
                reboot_required = $reboot
                kb              = @($kb)
            })
        }
        $result.ok = $true
        $result.updates = @($list)
    } catch {
        $result.ok = $false
        $result.error = $_.Exception.Message
        $result.updates = @()
    }
    Write-JsonAtomic -Path $OutputFile -Object $result
}

# Режим Apply: скачивание и тихая установка обновлений из job-файла.
# Принимает только GUID из job-файла; произвольных команд не выполняет.
function Invoke-Apply {
    $stateItems = New-Object System.Collections.ArrayList
    $script:ApplyFinished = $false
    $script:ApplyError = $null
    $script:PipeBroken = $false

    function Save-ApplyState {
        # Функция НИКОГДА не бросает исключение наружу: обрыв pipe означает, что окно закрыто,
        # но оставшиеся обновления Windows Update всё равно должны доустановиться.
        try {
            $obj = [ordered]@{
                finished = [bool]$script:ApplyFinished
                error    = $script:ApplyError
                items    = @($stateItems)
            }
            if (-not [string]::IsNullOrWhiteSpace($PipeName)) {
                if ($script:PipeBroken) { return }
                try {
                    if ($null -eq $script:PipeWriter) {
                        $client = New-Object System.IO.Pipes.NamedPipeClientStream(
                            '.',
                            $PipeName,
                            [System.IO.Pipes.PipeDirection]::Out
                        )
                        $client.Connect(15000)
                        $script:PipeWriter = New-Object System.IO.StreamWriter(
                            $client,
                            (New-Object System.Text.UTF8Encoding($false))
                        )
                        $script:PipeWriter.AutoFlush = $true
                    }
                    $json = ConvertTo-Json -InputObject $obj -Depth 8 -Compress
                    $script:PipeWriter.WriteLine($json)
                    $script:PipeWriter.Flush()
                } catch {
                    $script:PipeBroken = $true
                    try { if ($null -ne $script:PipeWriter) { $script:PipeWriter.Dispose() } } catch { }
                    $script:PipeWriter = $null
                }
            } else {
                Write-JsonAtomic -Path $StateFile -Object $obj
            }
        } catch {
            # Статус никогда не должен ронять установку пакета.
        }
    }

    function Set-ItemState {
        param($Item, [string]$State, [int]$Progress, $ErrorText, [bool]$Reboot = $false)
        $Item.state = $State
        $Item.progress = $Progress
        if ($null -ne $ErrorText) { $Item.error = [string]$ErrorText } else { $Item.error = $null }
        if ($Reboot) { $Item.reboot_required = $true }
        Save-ApplyState
    }

    if ([string]::IsNullOrWhiteSpace($StateFile) -and [string]::IsNullOrWhiteSpace($PipeName)) { exit 1 }
    if ([string]::IsNullOrWhiteSpace($JobFile) -and [string]::IsNullOrWhiteSpace($JobJson)) {
        $script:ApplyFinished = $true
        $script:ApplyError = 'Не задан файл задания'
        try { Save-ApplyState } catch { }
        exit 1
    }

    $job = $null
    try {
        if (-not [string]::IsNullOrWhiteSpace($JobJson)) {
            $jobText = $JobJson
        } else {
            $jobText = [System.IO.File]::ReadAllText($JobFile, [System.Text.Encoding]::UTF8)
        }
        $job = ConvertFrom-Json -InputObject $jobText
    } catch {
        $script:ApplyFinished = $true
        $script:ApplyError = "Не удалось прочитать файл задания: $($_.Exception.Message)"
        try { Save-ApplyState } catch { }
        exit 1
    }

    $jobItems = @()
    try {
        if ($null -ne $job) {
            foreach ($ji in @($job.items)) {
                if ($null -eq $ji) { continue }
                $rev = $null
                if ($null -ne $ji.revision_number) {
                    try { $rev = [int]$ji.revision_number } catch { $rev = $null }
                }
                $jobItems += [pscustomobject]@{
                    id              = [string]$ji.id
                    update_id       = ([string]$ji.update_id).Trim().ToLowerInvariant()
                    revision_number = $rev
                }
            }
        }
    } catch {
        $script:ApplyFinished = $true
        $script:ApplyError = "Некорректный формат файла задания: $($_.Exception.Message)"
        try { Save-ApplyState } catch { }
        exit 1
    }

    foreach ($ji in $jobItems) {
        [void]$stateItems.Add([ordered]@{
            id              = $ji.id
            state           = 'queued'
            progress        = 0
            error           = $null
            reboot_required = $false
        })
    }

    $guidPattern = '^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$'

    try {
        Save-ApplyState

        # Один поиск pending-драйверов и карта по GUID (в нижнем регистре).
        $session = New-Object -ComObject Microsoft.Update.Session
        $searcher = $session.CreateUpdateSearcher()
        $searchResult = $searcher.Search("IsInstalled=0 and Type='Driver'")
        $map = @{}
        $count = [int]$searchResult.Updates.Count
        for ($i = 0; $i -lt $count; $i++) {
            $u = $searchResult.Updates.Item($i)
            $uid = ([string]$u.Identity.UpdateID).Trim().ToLowerInvariant()
            $rev = 0
            try { $rev = [int]$u.Identity.RevisionNumber } catch { $rev = 0 }
            $map[$uid] = [pscustomobject]@{ update = $u; revision = $rev }
        }

        for ($k = 0; $k -lt $jobItems.Count; $k++) {
            $ji = $jobItems[$k]
            $st = $stateItems[$k]
            try {
                if ($ji.update_id -notmatch $guidPattern) {
                    Set-ItemState -Item $st -State 'error' -Progress 100 -ErrorText 'Некорректный идентификатор обновления'
                    continue
                }
                $entry = $map[$ji.update_id]
                if ($null -eq $entry) {
                    Set-ItemState -Item $st -State 'error' -Progress 100 -ErrorText 'Обновление уже установлено или больше не применимо'
                    continue
                }
                if ($null -ne $ji.revision_number -and [int]$ji.revision_number -ne [int]$entry.revision) {
                    Set-ItemState -Item $st -State 'error' -Progress 100 -ErrorText 'Обновление уже установлено или больше не применимо'
                    continue
                }
                $update = $entry.update
                $coll = New-Object -ComObject Microsoft.Update.UpdateColl
                [void]$coll.Add($update)

                # Этап скачивания.
                Set-ItemState -Item $st -State 'downloading' -Progress 15 -ErrorText $null
                $dlResult = $null
                try {
                    $downloader = $session.CreateUpdateDownloader()
                    $downloader.Updates = $coll
                    $dlResult = $downloader.Download()
                } catch {
                    Set-ItemState -Item $st -State 'error' -Progress 100 -ErrorText ("Ошибка загрузки обновления: " + $_.Exception.Message)
                    continue
                }
                $dlCode = [int]$dlResult.ResultCode
                $dlOk = $false
                if ($dlCode -eq 2) { $dlOk = $true }
                elseif ($dlCode -eq 3) {
                    try {
                        if ([int]$dlResult.GetUpdateResult(0).ResultCode -eq 2) { $dlOk = $true }
                    } catch { }
                }
                if ($dlOk -and -not [bool]$update.IsDownloaded) { $dlOk = $false }
                if (-not $dlOk) {
                    $hr = Format-HResult $dlResult.HResult
                    $perCode = $null
                    try {
                        $per = $dlResult.GetUpdateResult(0)
                        if ($null -ne $per) {
                            $perCode = [int]$per.ResultCode
                            if ($hr -eq '0x00000000') { $hr = Format-HResult $per.HResult }
                        }
                    } catch { }
                    $msg = "Ошибка загрузки обновления: код $dlCode"
                    if ($null -ne $perCode) { $msg += ", код обновления $perCode" }
                    $msg += ", HRESULT $hr"
                    Set-ItemState -Item $st -State 'error' -Progress 100 -ErrorText $msg
                    continue
                }
                Set-ItemState -Item $st -State 'downloaded' -Progress 45 -ErrorText $null

                # Этап установки.
                Set-ItemState -Item $st -State 'installing' -Progress 65 -ErrorText $null
                $installResult = $null
                $installer = $null
                try {
                    $installer = $session.CreateUpdateInstaller()
                    $installer.ForceQuiet = $true
                    $installer.AllowSourcePrompts = $false
                    if ([bool]$installer.IsBusy) {
                        Set-ItemState -Item $st -State 'error' -Progress 100 -ErrorText 'Установка невозможна: другой процесс Windows Update ещё выполняется'
                        continue
                    }
                    if ([bool]$installer.RebootRequiredBeforeInstallation) {
                        Set-ItemState -Item $st -State 'error' -Progress 100 -ErrorText 'Установка невозможна: требуется перезагрузка компьютера'
                        continue
                    }
                    $installer.Updates = $coll
                    $installResult = $installer.Install()
                } catch {
                    Set-ItemState -Item $st -State 'error' -Progress 100 -ErrorText ("Ошибка установки обновления: " + $_.Exception.Message)
                    continue
                }
                $instCode = [int]$installResult.ResultCode
                $instOk = $false
                if ($instCode -eq 2) { $instOk = $true }
                elseif ($instCode -eq 3) {
                    try {
                        if ([int]$installResult.GetUpdateResult(0).ResultCode -eq 2) { $instOk = $true }
                    } catch { }
                }
                if (-not $instOk) {
                    $hr = Format-HResult $installResult.HResult
                    try {
                        if ($hr -eq '0x00000000') { $hr = Format-HResult $installResult.GetUpdateResult(0).HResult }
                    } catch { }
                    $msg = "Ошибка установки обновления: код $instCode, HRESULT $hr"
                    Set-ItemState -Item $st -State 'error' -Progress 100 -ErrorText $msg
                    continue
                }
                # Commit и перезагрузку не вызываем: только фиксируем требование перезагрузки.
                $needReboot = $false
                try { if ([bool]$installer.RebootRequired) { $needReboot = $true } } catch { }
                try {
                    if ($null -ne $installResult -and $null -ne $installResult.PSObject.Properties['RebootRequired']) {
                        if ([bool]$installResult.RebootRequired) { $needReboot = $true }
                    }
                } catch { }
                try { if ([bool]$update.RebootRequired) { $needReboot = $true } } catch { }
                if ($needReboot) {
                    Set-ItemState -Item $st -State 'reboot_required' -Progress 100 -ErrorText $null -Reboot $true
                } else {
                    Set-ItemState -Item $st -State 'installed' -Progress 100 -ErrorText $null
                }
            } catch {
                Set-ItemState -Item $st -State 'error' -Progress 100 -ErrorText ("Ошибка обработки обновления: " + $_.Exception.Message)
            }
        }

        $script:ApplyFinished = $true
        $script:ApplyError = $null
        Save-ApplyState
        exit 0
    } catch {
        $script:ApplyFinished = $true
        $script:ApplyError = "Критическая ошибка helper: $($_.Exception.Message)"
        try { Save-ApplyState } catch { }
        exit 1
    }
}

try {
    if ($Mode -eq 'Search') {
        Invoke-Search
        exit 0
    }
    if ($Mode -eq 'Apply') {
        Invoke-Apply
        exit 0
    }
    throw "Неизвестный режим: $Mode"
} catch {
    exit 1
}
