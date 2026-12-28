param([long]$WorkbenchHandle, [int]$WorkbenchProcess)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$element = [System.Windows.Automation.AutomationElement]
$request = [System.Windows.Automation.CacheRequest]::new()
$request.TreeFilter = [System.Windows.Automation.Automation]::RawViewCondition
foreach ($property in @($element::NameProperty, $element::AutomationIdProperty, $element::ControlTypeProperty,
                       $element::IsEnabledProperty, $element::HasKeyboardFocusProperty, $element::IsKeyboardFocusableProperty,
                       $element::BoundingRectangleProperty, [System.Windows.Automation.SelectionItemPattern]::IsSelectedProperty)) {
    $request.Add($property)
}
while ($null -ne ($line = [Console]::ReadLine())) {
    $handle = if ($line -eq 'tree') { $WorkbenchHandle } else { [long]$line }
    $window = $element::FromHandle([IntPtr]$handle)
    if ($window.Current.ProcessId -ne $WorkbenchProcess) { throw 'Unexpected process' }
    $request.Push()
    try {
        $items = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    } finally { $request.Pop() }
    $rows = @(foreach ($item in $items) {
        $state = $item.Cached
        if ($state.AutomationId -or $state.Name -or $state.HasKeyboardFocus) {
            $rect = $state.BoundingRectangle
            $point = if ($rect.IsEmpty) { $null } else { @([int]($rect.Left+$rect.Width/2), [int]($rect.Top+$rect.Height/2)) }
            $row = @{ key=$state.AutomationId; name=$state.Name; role=$state.ControlType.ProgrammaticName; enabled=$state.IsEnabled;
                      focused=$state.HasKeyboardFocus; focusable=$state.IsKeyboardFocusable; center=$point }
            if ($row.role -eq 'ControlType.TabItem') {
                $selected = $item.GetCachedPropertyValue([System.Windows.Automation.SelectionItemPattern]::IsSelectedProperty, $true)
                if ($selected -is [bool]) { $row.selected = $selected }
            }
            $row
        }
    })
    [Console]::WriteLine((ConvertTo-Json -InputObject $rows -Depth 4 -Compress))
}
