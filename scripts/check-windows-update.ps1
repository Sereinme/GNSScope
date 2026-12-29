# Run only on a disposable Windows release runner. Inno uses the current user's
# installed-app registration, even when the executable is in a temporary folder.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or !$IsWindows) { throw 'Requires a Windows Actions runner' }

$root = (New-Item -ItemType Directory (Join-Path $env:RUNNER_TEMP 'windows-update')).FullName
$dir = Join-Path $root 'GNSScope 观测 & test'
$program = Join-Path $dir 'GNSScope.exe'
$previous = Join-Path $root 'previous.exe'
$setup = (Get-Item "target/release/dist/GNSScope-v$env:GNSSCOPE_VERSION-windows-x86_64-setup.exe").FullName
$expected = (Get-FileHash $env:GNSSCOPE_EXE).Hash
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{7E55EA6F-7385-4B8F-9A0A-72635B0674EC}_is1'
$env:GNSSCOPE_SPLASH = '0'
curl.exe -fsSL --retry 3 -o $previous https://github.com/Sereinme/GNSScope/releases/download/v0.8.7/GNSScope-v0.8.7-windows-x86_64-setup.exe
if ($LASTEXITCODE -ne 0 -or (Get-FileHash $previous).Hash -ne 'f0e797656778d8f35334afbf47572ef8eed61c3f51debf6c3936aed043ddf1c4') {
    throw '0.8.7 installer verification failed'
}

function Confirm-UpdatedWorkbench {
    # No input is sent until the new workbench is already visible.
    $deadline = [DateTime]::UtcNow.AddSeconds(60)
    do {
        Start-Sleep -Milliseconds 250
        $apps = @(Get-Process GNSScope -ErrorAction SilentlyContinue)
        if ($apps.Count -gt 1) { throw 'Duplicate GNSScope launches' }
        if ($apps.Count -eq 1 -and $apps[0].MainWindowTitle -like 'GNSScope*') {
            $app = $apps[0]
            # Get-Process attaches by PID. Retain a handle before the process
            # exits so .NET can still read its exit code after WaitForExit.
            $null = $app.Handle
            if ($app.Path -ne $program -or (Get-FileHash $app.Path).Hash -ne $expected -or
                (Get-ItemProperty $key).DisplayVersion -ne $env:GNSSCOPE_VERSION) {
                throw 'Wrong automatic restart path, version or executable'
            }
            if (!$app.WaitForInputIdle(30000)) { throw 'Updated workbench did not become interactive' }
            Write-Host "One visible workbench at $($app.Path), version $env:GNSSCOPE_VERSION, SHA-256 $expected"
            if (!$app.CloseMainWindow()) { throw 'Updated workbench did not accept a close request' }
            if (!$app.WaitForExit(30000)) { throw 'Updated workbench timed out on exit' }
            if ($app.ExitCode -ne 0) { throw "Updated workbench exit code '$($app.ExitCode)'" }
            Write-Host "Updated workbench exit code $($app.ExitCode)"
            return
        }
    } while ([DateTime]::UtcNow -lt $deadline)
    throw 'No automatic restart within 60 seconds'
}

foreach ($mode in 'legacy', 'current') {
    $output = Join-Path $root $mode
    $env:GNSSCOPE_RUNE_LIBRARY = Join-Path $output '验收 space/观测 library.sqlite3'
    $p = Start-Process $previous -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART',"/DIR=`"$dir`"" -PassThru -Wait
    if ($p.ExitCode -ne 0 -or (Get-ItemProperty $key).DisplayVersion -ne '0.8.7' -or
        (Get-FileHash $program).Hash -eq $expected) { throw 'Missing previous installation' }
    python -B scripts/check-release-smoke.py --binary $program --upgrade-stage prepare --output-dir $output
    if ($LASTEXITCODE -ne 0) { throw 'Could not prepare 0.8.7 library' }
    if (Get-Process GNSScope -ErrorAction SilentlyContinue) { throw 'Unexpected workbench before update' }
    Write-Host "Testing $mode in-app install"
    if ($mode -eq 'legacy') {
        # 0.8.7 passes no arguments. Mirror its verified package name and TempDir.
        $stage = New-Item -ItemType Directory (Join-Path ([IO.Path]::GetTempPath()) ".gnsscope-update-$(Get-Random -Minimum 100000 -Maximum 1000000)")
        $staged = Copy-Item $setup $stage.FullName -PassThru
        Start-Process $staged.FullName
    } else {
        $env:GNSSCOPE_TEST_WINDOWS_EXE = $program
        $env:GNSSCOPE_TEST_WINDOWS_SETUP = $setup
        cargo test --release --locked --target x86_64-pc-windows-msvc -p gnsscope --bin gnsscope -- --ignored --exact updates::install::packaged_windows_update
        if ($LASTEXITCODE -ne 0) { throw 'Windows updater command failed' }
    }
    Confirm-UpdatedWorkbench
    python -B scripts/check-release-smoke.py --binary $program --upgrade-stage verify --output-dir $output
    if ($LASTEXITCODE -ne 0) { throw 'Updated workbench lost its saved run or settings' }
}
