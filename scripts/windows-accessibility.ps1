param([long]$WorkbenchHandle, [long]$SettingsHandle)

# Inspect only the two HWNDs opened by check-windows-frame.py. The first query
# enables AccessKit and the populated tree arrives on a later event-loop turn.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes

function Read-WorkbenchControl([long]$WindowHandle, [string]$Key, [string]$Role) {
    $condition = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::AutomationIdProperty, $Key)
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        $window = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$WindowHandle)
        $item = $window.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $condition)
        if ($item) {
            $actual = $item.Current.ControlType.ProgrammaticName
            if ($actual -ne "ControlType.$Role") { throw "Unexpected role for $Key ($actual)" }
            return $item.Current.Name
        }
        Start-Sleep -Milliseconds 100
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Missing UI Automation control $Key in window $WindowHandle"
}

@{
    'open-settings' = Read-WorkbenchControl $WorkbenchHandle 'open-settings' 'Button'
    'commands' = Read-WorkbenchControl $WorkbenchHandle 'commands' 'Button'
    'settings-general' = Read-WorkbenchControl $SettingsHandle 'settings-general' 'TabItem'
    'settings-appearance' = Read-WorkbenchControl $SettingsHandle 'settings-appearance' 'TabItem'
} | ConvertTo-Json -Compress
