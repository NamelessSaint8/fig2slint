param([Parameter(Mandatory)][string]$Binary)
$ErrorActionPreference = "Stop"

function Find-SignTool {
    $kits = Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin"
    $tool = Get-ChildItem "$kits\*\x64\signtool.exe" | Sort-Object FullName -Descending | Select-Object -First 1
    if (!$tool) {
        throw "Windows SDK SignTool is unavailable."
    }
    return $tool.FullName
}

function Invoke-PortableSigning([string]$Executable) {
    $tool = Find-SignTool
    $pfx = Join-Path $env:RUNNER_TEMP ([System.Guid]::NewGuid().ToString() + ".pfx")
    try {
        [System.IO.File]::WriteAllBytes($pfx, [System.Convert]::FromBase64String($env:WINDOWS_CERTIFICATE_PFX))
        & $tool sign /fd SHA256 /td SHA256 /tr "http://timestamp.digicert.com" /f $pfx /p $env:WINDOWS_CERTIFICATE_PASSWORD $Executable
        if ($LASTEXITCODE -ne 0) { throw "SignTool could not sign fig2slint.exe." }
        & $tool verify /pa $Executable
        if ($LASTEXITCODE -ne 0) { throw "SignTool could not verify fig2slint.exe." }
    } finally {
        if (Test-Path $pfx) { Remove-Item -LiteralPath $pfx -Force }
    }
}

if (!$env:WINDOWS_CERTIFICATE_PFX -and !$env:WINDOWS_CERTIFICATE_PASSWORD) {
    "signing=unsigned" >> $env:GITHUB_OUTPUT
    return
}
if (!$env:WINDOWS_CERTIFICATE_PFX -or !$env:WINDOWS_CERTIFICATE_PASSWORD) {
    throw "Both Windows signing secrets must be configured."
}
Invoke-PortableSigning $Binary
"signing=signed" >> $env:GITHUB_OUTPUT
