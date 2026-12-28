param([string]$First,[string]$Second)
$ErrorActionPreference = 'Stop'
if ($env:GNSSCOPE_TEST_HOST -ne 'github-hosted' -or $env:GITHUB_REF -ne 'refs/heads/qa/089-win32-picker') { throw 'Disposable runner only' }
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$files = [System.Collections.Specialized.StringCollection]::new()
[void]$files.Add($First)
if ($Second) { [void]$files.Add($Second) }
$transfer = [System.Windows.Forms.DataObject]::new()
$transfer.SetFileDropList($files)
$form = [System.Windows.Forms.Form]::new()
$form.Text = 'GNSScope test drag source'
$form.StartPosition = 'Manual'
$form.Location = [System.Drawing.Point]::new(34,520)
$form.ClientSize = [System.Drawing.Size]::new(210,70)
$form.TopMost = $true
$form.Add_Shown({ [Console]::WriteLine($form.Handle.ToInt64()) })
$form.Add_MouseDown({
    $effect = $form.DoDragDrop($transfer, [System.Windows.Forms.DragDropEffects]::Copy)
    [Console]::WriteLine($effect.ToString())
    $form.Close()
})
[System.Windows.Forms.Application]::Run($form)
