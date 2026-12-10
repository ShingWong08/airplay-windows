<#
.SYNOPSIS
    airplay-windows: builds, tests and runs the AirPlay receiver with cargo.

.DESCRIPTION
    Without a command it opens a menu: pick a command with the arrow keys or its number, tick
    its options, run it, and come back to the menu when it ends; Esc quits.
    With a command, the options typed after it go to cargo unchanged; with none, the options
    ticked by default are used. Every command, program, option, colour and the log are the
    $Settings block below: a command added there appears in the menu, in help and in Tab
    completion. cargo is found in %USERPROFILE%\.cargo\bin even when it is not on PATH. Each
    run is logged to logs\start.log.

.EXAMPLE
    .\start.ps1

.EXAMPLE
    .\start.ps1 run --release

.EXAMPLE
    .\start.ps1 test

.EXAMPLE
    .\start.ps1 mirrortest C:\Videos\ipad.mp4 pairs
#>
param(
    # The command; Tab completes it from the Commands in the $Settings block.
    [ArgumentCompleter({
        param($commandName, $parameterName, $wordToComplete, $commandAst)
        $scriptText = Get-Content -LiteralPath (Get-Command $commandAst.GetCommandName()).Source -Raw
        $names = @()
        foreach ($eachMatch in [regex]::Matches($scriptText, '(?m)^\s+Name = "([^"]+)"')) {
            $names += $eachMatch.Groups[1].Value
        }
        $names += "help"
        $names | Select-Object -Unique | Where-Object { $_ -like "$wordToComplete*" }
    })]
    [string] $Command
)

$ErrorActionPreference = "Stop"

# Room kept free on the right, so a full-width highlighted row never wraps.
$LINE_MARGIN = 3
# How long doctor waits for a program to print its version before calling it broken.
$VERSION_TIMEOUT_SECONDS = 10
# How this script is typed, for the command lines it shows.
$INVOCATION = ".\" + (Split-Path -Leaf $PSCommandPath)

# Every knob of this script. Edit a value, save, and the next run uses it; the settings
# command re-reads this block when the editor closes.
#
#   App.Title          Shown in every menu title and in help.
#   Programs           The programs the commands run, by name. Doctor checks each one.
#     Path               A name on PATH, or a path: %VARIABLE% is expanded, and a relative
#                        path is taken from this folder.
#     Arguments          Go before a command's own, e.g. @("-3.13") for the py launcher.
#     VersionArguments   Make it print its version; left out, the version is not checked.
#     MinVersion         The oldest version that works, e.g. "3.10".
#     Install            Shown when it is missing or too old.
#   PathPrepend        Folders put in front of PATH while a command runs.
#   Environment        Variables set while a command runs, e.g. @{ PYTHONUTF8 = "1" }.
#   Commands           The menu, in order. Each runs its Program with its Arguments, then the
#                      options ticked in the menu or typed after its name.
#     Name               What is typed, e.g. .\start.ps1 serve; Summary and Description
#                        are what the menu shows.
#     Program            A name from Programs.
#     Arguments          Always passed, before the options.
#     Options            Each has Help and a Flag (passed as is), a Metavar (asks for a
#                        value when ticked; with no Flag only the value is passed), or both.
#                        Default = $true ticks a flag at the start; a string is a value.
#     Folder             Where it runs, relative to this folder; left out, this folder.
#     Detach             $true starts it in its own window and comes straight back.
#   RequiredFiles      Doctor checks that these are here.
#   Menu, Editor, Log  Colours and keys, the settings command's editor, the log file.
$Settings = @{

    App = @{
        Title = "airplay-windows"
    }

    Programs = @{
        cargo = @{
            Path = "cargo"
            Arguments = @()
            VersionArguments = @("--version")
            Install = "Install Rust stable for the x86_64-pc-windows-gnu host from https://rustup.rs; no Visual Studio is needed."
        }
    }

    # rustup puts cargo here without changing PATH (see CLAUDE.md).
    PathPrepend = @("%USERPROFILE%\.cargo\bin")
    Environment = @{}

    Commands = @(
        @{
            Name = "run"
            Summary = "Build if needed, then start the receiver"
            Description = "cargo run: builds the receiver when the source changed, then runs it in this window until it is closed. The exe writes settings.ini and logs\ next to itself, in target\release."
            Program = "cargo"
            Arguments = @("run")
            Options = @(
                @{ Flag = "--release"; Help = "The optimised build the README uses"; Default = $true }
            )
        }
        @{
            Name = "build"
            Summary = "Build the receiver"
            Description = "cargo build. Stop the receiver first: Windows locks a running exe."
            Program = "cargo"
            Arguments = @("build")
            Options = @(
                @{ Flag = "--release"; Help = "Build target\release\airplay-windows.exe"; Default = $true }
            )
        }
        @{
            Name = "test"
            Summary = "Run the unit tests"
            Description = "cargo test --workspace: the receiver's tests and FairPlay's reference vectors."
            Program = "cargo"
            Arguments = @("test", "--workspace")
        }
        @{
            Name = "clippy"
            Summary = "Lint everything"
            Description = "cargo clippy --workspace --all-targets."
            Program = "cargo"
            Arguments = @("clippy", "--workspace", "--all-targets")
        }
        @{
            Name = "fmt"
            Summary = "Format the code"
            Description = "cargo fmt --all. fairplay\ is third-party code; it is formatted too, but never restyled by hand."
            Program = "cargo"
            Arguments = @("fmt", "--all")
            Options = @(
                @{ Flag = "--check"; Help = "Only list what would change" }
            )
        }
        @{
            Name = "mirrortest"
            Summary = "Play an MP4 through the real mirror path"
            Description = "Builds and runs tools\mirrortest, which feeds a video to the receiver's decode and present path as if an iPad sent it. Modes: paced (the default, about 30 fps), pairs (60 fps sent two at a time), fast, or a frame rate such as 60. See SKILLS.md."
            Program = "cargo"
            Arguments = @("run", "--release", "--")
            Folder = "tools\mirrortest"
            Options = @(
                @{ Metavar = "MP4"; Help = "The video to play, a full path" }
                @{ Metavar = "MODE"; Help = "paced, pairs, fast, or a frame rate such as 60" }
            )
        }
    )

    RequiredFiles = @("Cargo.toml", "Cargo.lock", "src\main.rs", "tools\mirrortest\Cargo.toml")

    Menu = @{
        # Any ConsoleColor name: Black, DarkBlue, DarkGreen, DarkCyan, DarkRed, DarkMagenta,
        # DarkYellow, Gray, DarkGray, Blue, Green, Cyan, Red, Magenta, Yellow, White.
        TitleColor = "Cyan"
        AccentColor = "Cyan"
        # The highlighted row: text colour, then the bar behind it.
        HighlightForeground = "Black"
        HighlightBackground = "Gray"
        MutedColor = "DarkGray"
        SuccessColor = "Green"
        WarningColor = "Yellow"
        ErrorColor = "Red"
        # One character; RuleWidth 0 means as wide as the window.
        RuleCharacter = "-"
        RuleWidth = 0
        # Clear the screen before each redraw; $false keeps the scrollback.
        ClearScreen = $true
        # The last line of the command menu, and of a command's option screen.
        Hint = "Up/Down move   Enter choose   1-9 pick   Esc quit"
        OptionHint = "Space tick   Enter on Run: start   Esc back"
    }

    Editor = @{
        # Opened by the settings command; empty means notepad.exe. For VS Code use "code"
        # with Arguments @("--wait"), so the block is re-read when its tab closes.
        Command = ""
        Arguments = @()
    }

    Log = @{
        # One line per run in Folder\FileName, so a failure can be looked up later.
        Enabled = $true
        Folder = "logs"
        FileName = "start.log"
    }
}


function Get-MenuWidth {
    <#
    The column the menus draw in: Menu.RuleWidth, or the window's width less LINE_MARGIN.

    Returns:
        int: At least 20.
    #>

    if ($Settings.Menu.RuleWidth -gt 0) {
        return $Settings.Menu.RuleWidth
    }

    $windowWidth = 0
    if ($Host.UI.RawUI) {
        $windowWidth = $Host.UI.RawUI.WindowSize.Width
    }

    return [Math]::Max(20, $windowWidth - $LINE_MARGIN)
}


function Write-MenuRule {
    <#
    Draw the line that separates a menu's parts.
    #>

    Write-Host ($Settings.Menu.RuleCharacter * (Get-MenuWidth)) -ForegroundColor $Settings.Menu.MutedColor
}


function Write-MenuRow {
    <#
    Draw one numbered row, padded to the full width so the highlighted row is a solid bar.

    Parameters:
        Mandatory:
            - Number (int): The row's number, counted from 1.
            - Text (string): What the row says.
            - Width (int): The column the row is cut and padded to.
            - NumberWidth (int): Digits in the longest number, so the text lines up.
            - IsSelected (bool): Whether to draw it as the highlighted row.
    #>
    param(
        [int] $Number,
        [string] $Text,
        [int] $Width,
        [int] $NumberWidth,
        [bool] $IsSelected
    )

    $marker = "  "
    if ($IsSelected) {
        $marker = "> "
    }

    $row = "{0}{1}  {2}" -f $marker, "$Number".PadLeft($NumberWidth), $Text
    if ($row.Length -gt $Width) {
        $row = $row.Substring(0, [Math]::Max(0, $Width - 3)) + "..."
    }
    $row = $row.PadRight($Width)

    if ($IsSelected) {
        Write-Host $row -ForegroundColor $Settings.Menu.HighlightForeground -BackgroundColor $Settings.Menu.HighlightBackground
        return
    }

    Write-Host $row
}


function Select-MenuItem {
    <#
    Draw a list with one highlighted row and wait for a key: Up/Down/Home/End move the
    highlight, Enter or Space picks, a digit picks that row, Esc gives up. Rows wider than the
    window are cut, so each stays on one row; Details shows the highlighted item in full.

    Parameters:
        Mandatory:
            - Title (string): The heading, e.g. "OPTMentor  start".
            - Lines (string[]): One row per item.
            - Hint (string): The keys, shown last.
        Optional:
            - Details (string[]): Full text for each item, shown under the list.
            - Selected (int): The row highlighted first.
            - ReadKey (scriptblock): Returns the next key as a ConsoleKeyInfo.
        Default:
            - Details: none
            - Selected: 0
            - ReadKey: [Console]::ReadKey($true)
    Returns:
        hashtable: @{ Index = the row; Key = "Enter", "Spacebar" or "Digit" }, or $null on Esc.
    #>
    param(
        [string] $Title,
        [string[]] $Lines,
        [string] $Hint,

        [string[]] $Details = @(),
        [int] $Selected = 0,
        [scriptblock] $ReadKey = { [Console]::ReadKey($true) }
    )

    if ($Lines.Count -eq 0) {
        return $null
    }

    $menu = $Settings.Menu
    $width = Get-MenuWidth
    $numberWidth = "$($Lines.Count)".Length

    while ($true) {
        if ($menu.ClearScreen) {
            Clear-Host
        }
        Write-Host $Title -ForegroundColor $menu.TitleColor
        Write-MenuRule
        for ($index = 0; $index -lt $Lines.Count; $index++) {
            Write-MenuRow -Number ($index + 1) -Text $Lines[$index] -Width $width `
                -NumberWidth $numberWidth -IsSelected ($index -eq $Selected)
        }
        if ($Details.Count -gt $Selected -and $Details[$Selected]) {
            Write-MenuRule
            Write-Host $Details[$Selected] -ForegroundColor $menu.MutedColor
        }
        Write-Host ""
        Write-Host $Hint -ForegroundColor $menu.MutedColor

        $key = & $ReadKey
        switch ($key.Key) {
            "UpArrow" { $Selected = ($Selected + $Lines.Count - 1) % $Lines.Count }
            "DownArrow" { $Selected = ($Selected + 1) % $Lines.Count }
            "Home" { $Selected = 0 }
            "End" { $Selected = $Lines.Count - 1 }
            "Escape" { return $null }
            "Enter" { return @{ Index = $Selected; Key = "Enter" } }
            "Spacebar" { return @{ Index = $Selected; Key = "Spacebar" } }
        }

        # 1-9 pick the matching row and 0 the tenth, so a short menu needs no arrow keys.
        if ([char]::IsDigit($key.KeyChar)) {
            $digit = [int] [string] $key.KeyChar
            $index = $digit - 1
            if ($digit -eq 0) {
                $index = 9
            }
            if ($index -lt $Lines.Count) {
                return @{ Index = $index; Key = "Digit" }
            }
        }
    }
}


function Format-CommandLine {
    <#
    Join arguments into one command line, quoted the way Windows programs split it again: an
    argument with a space or a quote goes in quotes, with its quotes and the backslashes before
    them escaped. Used both to show a command and to start it.

    Parameters:
        Mandatory:
            - Arguments (string[]): e.g. "serve", "--out", "C:\My Site".
    Returns:
        string: e.g. serve --out "C:\My Site".
    #>
    param(
        [string[]] $Arguments
    )

    $quoted = @()
    foreach ($eachArgument in $Arguments) {
        if ($eachArgument -and $eachArgument -notmatch '[\s"]') {
            $quoted += $eachArgument
            continue
        }

        # Backslashes are doubled only where a quote follows them, the closing one included.
        $escaped = $eachArgument -replace '(\\*)"', '$1$1\"' -replace '(\\+)$', '$1$1'
        $quoted += '"' + $escaped + '"'
    }

    return $quoted -join " "
}


function Write-LogLine {
    <#
    Append one timestamped line to the log, when logging is on. A failed write warns in yellow
    and lets the command that ran finish.

    Parameters:
        Mandatory:
            - Text (string): What happened, e.g. "serve --open -> exit 0".
    #>
    param(
        [string] $Text
    )

    $log = $Settings.Log
    if (-not $log.Enabled) {
        return
    }

    $logFolder = Join-Path $PSScriptRoot $log.Folder
    $path = Join-Path $logFolder $log.FileName
    $stamp = Get-Date -Format "yyyy-MM-dd HH:mm:ss"
    try {
        New-Item -ItemType Directory -Path $logFolder -Force | Out-Null
        Add-Content -LiteralPath $path -Value "$stamp  $Text" -Encoding utf8
    }
    catch {
        Write-Host "Could not write ${path}: $($_.Exception.Message)" -ForegroundColor $Settings.Menu.WarningColor
    }
}


function Get-StartCommand {
    <#
    The commands the menu offers: the Commands settings, then doctor and settings, which every
    start.ps1 has.

    Returns:
        hashtable[]: Each with Name, Summary and Description. One from the settings also has
        Program, Arguments, Options, Folder and Detach; a built-in one has BuiltIn instead.
    #>

    $commands = @($Settings.Commands)
    $commands += @{
        BuiltIn = "doctor"
        Name = "doctor"
        Summary = "Check the programs and files"
        Description = "Checks that every program in the Programs settings is there and new enough, and that the RequiredFiles are here. One line each; exit code 1 when something is missing."
    }
    $commands += @{
        BuiltIn = "settings"
        Name = "settings"
        Summary = "Edit the settings in this file"
        Description = "Opens $(Split-Path -Leaf $PSCommandPath), where every command, program, option, colour and the log live, and re-reads its `$Settings block when the editor closes."
    }

    return $commands
}


function Get-OptionLabel {
    <#
    How an option is shown and remembered: its flag, then the name of its value.

    Parameters:
        Mandatory:
            - Option (hashtable): One of a command's Options.
    Returns:
        string: e.g. "--open", "--port PORT", or "FILE" for a value with no flag.
    #>
    param(
        [hashtable] $Option
    )

    return ("$($Option.Flag) $($Option.Metavar)").Trim()
}


function ConvertTo-OptionArgument {
    <#
    The arguments one ticked option adds: its flag, then its value when it has one.

    Parameters:
        Mandatory:
            - Option (hashtable): One of a command's Options.
        Optional:
            - Value (string): What was typed for its Metavar.
        Default:
            - Value: ""
    Returns:
        string[]: e.g. "--port", "9000"; just "cpu.circ" for an option with no flag.
    #>
    param(
        [hashtable] $Option,

        [string] $Value = ""
    )

    $arguments = @()
    if ($Option.Flag) {
        $arguments += $Option.Flag
    }
    if ($Value) {
        $arguments += $Value
    }

    return $arguments
}


function Get-DefaultOption {
    <#
    The options a command starts with: flags whose Default is $true, and Metavar options whose
    Default is a value.

    Parameters:
        Mandatory:
            - Command (hashtable): One command from Get-StartCommand.
    Returns:
        hashtable: Option label -> the arguments it adds; empty when nothing is ticked.
    #>
    param(
        [hashtable] $Command
    )

    $chosen = @{}
    foreach ($eachOption in $Command.Options) {
        $label = Get-OptionLabel $eachOption
        if ($eachOption.Default -is [string] -and $eachOption.Default) {
            $chosen[$label] = @(ConvertTo-OptionArgument -Option $eachOption -Value $eachOption.Default)
        }
        elseif ($eachOption.Default -eq $true) {
            $chosen[$label] = @(ConvertTo-OptionArgument -Option $eachOption)
        }
    }

    return $chosen
}


function Get-OptionArgument {
    <#
    The ticked options as arguments, in the order the command lists them, so a value with no
    flag always lands in the same place.

    Parameters:
        Mandatory:
            - Command (hashtable): One command from Get-StartCommand.
            - Chosen (hashtable): Option label -> the arguments it adds.
    Returns:
        string[]: e.g. "--open", "--port", "9000"; nothing when no option is ticked.
    #>
    param(
        [hashtable] $Command,
        [hashtable] $Chosen
    )

    $arguments = @()
    foreach ($eachOption in $Command.Options) {
        $label = Get-OptionLabel $eachOption
        if ($Chosen.Contains($label)) {
            $arguments += $Chosen[$label]
        }
    }

    return $arguments
}


function Select-Option {
    <#
    Tick a command's options on one screen, then start it from the first row, which shows the
    command line the ticks add up to. Space or Enter ticks the highlighted option; one with a
    Metavar asks for its value when ticked.

    Parameters:
        Mandatory:
            - Command (hashtable): One command from Get-StartCommand, with Options.
        Optional:
            - ReadKey (scriptblock): Returns the next key as a ConsoleKeyInfo.
        Default:
            - ReadKey: [Console]::ReadKey($true)
    Returns:
        hashtable: Option label -> the arguments it adds; $null on Esc.
    #>
    param(
        [hashtable] $Command,

        [scriptblock] $ReadKey = { [Console]::ReadKey($true) }
    )

    $options = @($Command.Options)
    $chosen = Get-DefaultOption -Command $Command
    $labelWidth = 0
    $details = @($Command.Description)
    foreach ($eachOption in $options) {
        $labelWidth = [Math]::Max($labelWidth, (Get-OptionLabel $eachOption).Length)
        $details += $eachOption.Help
    }

    $selected = 0
    while ($true) {
        $lines = @()
        foreach ($eachOption in $options) {
            $label = Get-OptionLabel $eachOption
            $mark = "[ ]"
            $shown = $label
            if ($chosen.Contains($label)) {
                $mark = "[x]"
                $shown = Format-CommandLine $chosen[$label]
            }
            $lines += "{0} {1}  {2}" -f $mark, $shown.PadRight($labelWidth), $eachOption.Help
        }
        $preview = @($INVOCATION, $Command.Name) + @(Get-OptionArgument -Command $Command -Chosen $chosen)
        $runLine = "Run   " + (Format-CommandLine $preview)

        $pick = Select-MenuItem -Title "$($Settings.App.Title)  $($Command.Name)" -Lines (@($runLine) + $lines) `
            -Details $details -Hint $Settings.Menu.OptionHint -Selected $selected -ReadKey $ReadKey
        if (-not $pick) {
            return $null
        }

        $selected = $pick.Index
        if ($selected -eq 0) {
            if ($pick.Key -eq "Spacebar") {
                continue
            }

            return $chosen
        }

        $option = $options[$selected - 1]
        $label = Get-OptionLabel $option
        if ($chosen.Contains($label)) {
            $chosen.Remove($label)
            continue
        }
        if (-not $option.Metavar) {
            $chosen[$label] = @(ConvertTo-OptionArgument -Option $option)
            continue
        }

        $value = (Read-Host "$($option.Metavar) for $label").Trim().Trim('"')
        if ($value) {
            $chosen[$label] = @(ConvertTo-OptionArgument -Option $option -Value $value)
        }
    }
}


function Invoke-WithEnvironment {
    <#
    Run a script block with the Environment settings set and PathPrepend in front of PATH,
    then put every variable back, so a terminal that ran this script keeps its own.

    Parameters:
        Mandatory:
            - Action (scriptblock): What to run.
    Returns:
        object: What Action returns.
    #>
    param(
        [scriptblock] $Action
    )

    $savedPath = $env:Path
    $savedValues = @{}
    foreach ($eachName in $Settings.Environment.Keys) {
        $savedValues[$eachName] = [Environment]::GetEnvironmentVariable($eachName)
        $value = [Environment]::ExpandEnvironmentVariables($Settings.Environment[$eachName])
        [Environment]::SetEnvironmentVariable($eachName, $value)
    }
    # Expanded after Environment is set, so a folder may name one of its variables.
    $folders = @()
    foreach ($eachFolder in $Settings.PathPrepend) {
        $folders += [Environment]::ExpandEnvironmentVariables($eachFolder)
    }
    if ($folders.Count -gt 0) {
        $env:Path = ($folders -join ";") + ";" + $env:Path
    }

    try {
        return (& $Action)
    }
    finally {
        $env:Path = $savedPath
        foreach ($eachName in $savedValues.Keys) {
            [Environment]::SetEnvironmentVariable($eachName, $savedValues[$eachName])
        }
    }
}


function Resolve-ProgramPath {
    <#
    Find the file a program's Path setting means: %VARIABLE% expanded, a relative path with a
    folder in it taken from this script's folder, a bare name looked up on PATH.

    Parameters:
        Mandatory:
            - Path (string): e.g. "python", "%ANDROID_HOME%\platform-tools\adb.exe".
    Returns:
        string: The full path; $null when there is no such program.
    #>
    param(
        [string] $Path
    )

    $expanded = [Environment]::ExpandEnvironmentVariables($Path)
    if ($expanded -match '[\\/]' -and -not [System.IO.Path]::IsPathRooted($expanded)) {
        $expanded = Join-Path $PSScriptRoot $expanded
    }

    $found = Get-Command -Name $expanded -CommandType Application -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if (-not $found) {
        return $null
    }

    return $found.Source
}


function Get-ProgramVersion {
    <#
    Run a program with its VersionArguments and read the first version number it prints, on
    either output (java prints its version to stderr).

    Parameters:
        Mandatory:
            - Path (string): The program's full path.
            - Arguments (string[]): What makes it print its version, e.g. "--version".
    Returns:
        version: e.g. 3.15.2; $null when it printed none, failed, or took longer than
        VERSION_TIMEOUT_SECONDS.
    #>
    param(
        [string] $Path,
        [string[]] $Arguments
    )

    $startInfo = [System.Diagnostics.ProcessStartInfo]::new($Path, (Format-CommandLine $Arguments))
    $startInfo.UseShellExecute = $false
    $startInfo.RedirectStandardOutput = $true
    $startInfo.RedirectStandardError = $true
    $startInfo.CreateNoWindow = $true

    $process = [System.Diagnostics.Process]::Start($startInfo)
    # Both outputs are read at once, so neither fills up while the other is waited on.
    $outputTask = $process.StandardOutput.ReadToEndAsync()
    $errorTask = $process.StandardError.ReadToEndAsync()
    if (-not $process.WaitForExit($VERSION_TIMEOUT_SECONDS * 1000)) {
        $process.Kill()
        return $null
    }

    $text = $outputTask.Result + $errorTask.Result
    if ($process.ExitCode -ne 0 -or $text -notmatch '\d+(\.\d+){1,3}') {
        return $null
    }

    return [version] $Matches[0]
}


function Test-Program {
    <#
    Check that a program from the Programs settings is there and, when it has a MinVersion,
    new enough.

    Parameters:
        Mandatory:
            - Name (string): A name from Programs, e.g. "python".
    Returns:
        pscustomobject: IsOk; Path, the full path or ""; Detail, the version and path, or
        what is wrong followed by the Install hint.
    #>
    param(
        [string] $Name
    )

    $program = $Settings.Programs[$Name]
    if (-not $program) {
        return [pscustomobject] @{ IsOk = $false; Path = ""; Detail = "'$Name' is not in the Programs settings." }
    }

    $path = Resolve-ProgramPath $program.Path
    if (-not $path) {
        return [pscustomobject] @{ IsOk = $false; Path = ""; Detail = "$($program.Path) was not found. $($program.Install)" }
    }
    if (-not $program.VersionArguments) {
        return [pscustomobject] @{ IsOk = $true; Path = $path; Detail = $path }
    }

    $version = $null
    try {
        $version = Get-ProgramVersion -Path $path -Arguments $program.VersionArguments
    }
    catch {
        return [pscustomobject] @{ IsOk = $false; Path = $path; Detail = "$path could not run: $($_.Exception.Message)" }
    }
    if (-not $version) {
        return [pscustomobject] @{ IsOk = $false; Path = $path; Detail = "$path did not report a version. $($program.Install)" }
    }

    # [version] needs a dot, so "17" is read as 17.0.
    $minimum = "$($program.MinVersion)"
    if ($minimum -and $minimum -notmatch '\.') {
        $minimum += ".0"
    }
    if ($minimum -and $version -lt [version] $minimum) {
        return [pscustomobject] @{ IsOk = $false; Path = $path; Detail = "$version is older than $($program.MinVersion). $($program.Install)" }
    }

    return [pscustomobject] @{ IsOk = $true; Path = $path; Detail = "$version  $path" }
}


function Invoke-Program {
    <#
    Start a command's program with its Arguments and the options given, from its Folder: in
    this window until it ends, or in its own window when Detach is on. The program shares the
    console, so its colours, prompts and progress bars work as if it were typed.

    Parameters:
        Mandatory:
            - Command (hashtable): One command from the Commands settings.
            - Options (string[]): The option arguments, passed after the command's own.
    Returns:
        int: The program's exit code; 0 once a detached program started; 1 when the program is
        missing or too old.
    #>
    param(
        [hashtable] $Command,
        [string[]] $Options
    )

    $menu = $Settings.Menu
    $check = Test-Program $Command.Program
    if (-not $check.IsOk) {
        Write-Host "$($Command.Program): $($check.Detail)" -ForegroundColor $menu.ErrorColor
        return 1
    }

    $program = $Settings.Programs[$Command.Program]
    # A setting left out reads as $null; it must not reach the program as an empty argument.
    $arguments = @()
    foreach ($eachArgument in @($program.Arguments) + @($Command.Arguments) + @($Options)) {
        if ($null -ne $eachArgument) {
            $arguments += $eachArgument
        }
    }
    $folder = $PSScriptRoot
    if ($Command.Folder) {
        $folder = Join-Path $PSScriptRoot $Command.Folder
    }

    $shownPath = [Environment]::ExpandEnvironmentVariables($program.Path)
    Write-Host ("> " + (Format-CommandLine (@($shownPath) + $arguments))) -ForegroundColor $menu.AccentColor
    $startArguments = @{ FilePath = $check.Path; WorkingDirectory = $folder; PassThru = $true }
    if ($arguments.Count -gt 0) {
        $startArguments.ArgumentList = Format-CommandLine $arguments
    }
    if (-not $Command.Detach) {
        $startArguments.NoNewWindow = $true
    }
    $process = Start-Process @startArguments

    if ($Command.Detach) {
        Write-Host "Started in its own window (PID $($process.Id))." -ForegroundColor $menu.MutedColor
        return 0
    }
    # Reading Handle now keeps ExitCode readable after the process is gone. WaitForExit, not
    # Start-Process -Wait, which would also wait for a browser the program opened.
    $null = $process.Handle
    $process.WaitForExit()

    return $process.ExitCode
}


function Write-DoctorLine {
    <#
    Print one doctor check: what was checked, a coloured verdict, and what was found.

    Parameters:
        Mandatory:
            - Name (string): What was checked, e.g. "python".
            - Status (string): The verdict, e.g. "ok" or "missing".
            - StatusColor (string): The ConsoleColor for the verdict.
            - Detail (string): What was found, e.g. "3.15.2  C:\Python\python.exe".
            - NameWidth (int): The column the names are padded to, so the verdicts line up.
    #>
    param(
        [string] $Name,
        [string] $Status,
        [string] $StatusColor,
        [string] $Detail,
        [int] $NameWidth
    )

    Write-Host ("  " + $Name.PadRight($NameWidth)) -NoNewline
    Write-Host ("{0,-9}" -f $Status) -ForegroundColor $StatusColor -NoNewline
    Write-Host $Detail -ForegroundColor $Settings.Menu.MutedColor
}


function Invoke-Doctor {
    <#
    Check every program in the Programs settings and every file in RequiredFiles, one coloured
    line each.

    Returns:
        int: 0 when everything is there, 1 otherwise.
    #>

    $menu = $Settings.Menu
    $problems = 0
    $programNames = @($Settings.Programs.Keys | Sort-Object)
    $nameWidth = 0
    foreach ($eachName in $programNames + @($Settings.RequiredFiles)) {
        $nameWidth = [Math]::Max($nameWidth, "$eachName".Length + 2)
    }

    foreach ($eachName in $programNames) {
        $check = Test-Program $eachName
        if ($check.IsOk) {
            Write-DoctorLine -Name $eachName -Status "ok" -StatusColor $menu.SuccessColor -Detail $check.Detail -NameWidth $nameWidth
            continue
        }
        Write-DoctorLine -Name $eachName -Status "problem" -StatusColor $menu.ErrorColor -Detail $check.Detail -NameWidth $nameWidth
        $problems += 1
    }

    foreach ($eachFile in $Settings.RequiredFiles) {
        if (Test-Path -Path (Join-Path $PSScriptRoot $eachFile)) {
            Write-DoctorLine -Name $eachFile -Status "ok" -StatusColor $menu.SuccessColor -Detail "here" -NameWidth $nameWidth
            continue
        }
        Write-DoctorLine -Name $eachFile -Status "missing" -StatusColor $menu.ErrorColor -Detail "not in $PSScriptRoot" -NameWidth $nameWidth
        $problems += 1
    }

    Write-Host ""
    if ($problems -gt 0) {
        Write-Host "  $problems check(s) need attention." -ForegroundColor $menu.ErrorColor
        return 1
    }

    Write-Host "  Everything is here." -ForegroundColor $menu.SuccessColor
    return 0
}


function Import-Settings {
    <#
    Re-read the $Settings block from this file, so an edit made by the settings command is
    used without leaving the menu.

    Parameters:
        Optional:
            - Path (string): The script to read.
        Default:
            - Path: $PSCommandPath
    Returns:
        hashtable: The settings as the file has them now.
    Raises:
        Exception: The file has a syntax error, or no $Settings block.
    #>
    param(
        [string] $Path = $PSCommandPath
    )

    $tokens = $null
    $errors = $null
    $ast = [System.Management.Automation.Language.Parser]::ParseFile($Path, [ref] $tokens, [ref] $errors)
    if ($errors.Count -gt 0) {
        throw "$(Split-Path -Leaf $Path) has a syntax error at line $($errors[0].Extent.StartLineNumber): $($errors[0].Message)"
    }

    $assignment = $ast.Find({
        param($node)
        $node -is [System.Management.Automation.Language.AssignmentStatementAst] -and
            $node.Left.Extent.Text -eq '$Settings'
    }, $false)
    if (-not $assignment) {
        throw "$(Split-Path -Leaf $Path) has no `$Settings = @{ ... } block to re-read."
    }

    return (& ([scriptblock]::Create($assignment.Right.Extent.Text)))
}


function Open-Settings {
    <#
    Open this file in the Editor settings' program, wait for it to close, then re-read the
    $Settings block, so a command, a path or a colour changed there is used straight away.
    #>

    $editor = $Settings.Editor.Command
    if (-not $editor) {
        $editor = "notepad.exe"
    }

    $arguments = @()
    foreach ($eachArgument in $Settings.Editor.Arguments) {
        $arguments += $eachArgument
    }
    $arguments += $PSCommandPath
    Start-Process -FilePath $editor -ArgumentList (Format-CommandLine $arguments) -Wait

    try {
        $script:Settings = Import-Settings
        Write-Host "Settings re-read from $(Split-Path -Leaf $PSCommandPath)." -ForegroundColor $Settings.Menu.SuccessColor
    }
    catch {
        Write-Host "Settings left as they were: $($_.Exception.Message)" -ForegroundColor $Settings.Menu.ErrorColor
    }
}


function Invoke-StartCommand {
    <#
    Run one command with its options, and log its command line and exit code. A command that
    cannot start (a wrong Folder, a broken program) prints why and returns 1, so the menu stays.
    Ctrl+C stops the program and this script with it; the log then says "stopped".

    Parameters:
        Mandatory:
            - Command (hashtable): One command from Get-StartCommand.
            - Options (string[]): The option arguments, e.g. "--open", "--port", "9000".
    Returns:
        int: The exit code of what ran.
    #>
    param(
        [hashtable] $Command,
        [string[]] $Options
    )

    $exitCode = $null
    try {
        if ($Command.BuiltIn -eq "settings") {
            Open-Settings
            $exitCode = 0
        }
        elseif ($Command.BuiltIn -eq "doctor") {
            $exitCode = Invoke-WithEnvironment { Invoke-Doctor }
        }
        else {
            $exitCode = Invoke-WithEnvironment { Invoke-Program -Command $Command -Options $Options }
        }
    }
    catch {
        Write-Host "$($Command.Name) could not start: $($_.Exception.Message)" -ForegroundColor $Settings.Menu.ErrorColor
        $exitCode = 1
    }
    finally {
        $result = "stopped"
        if ($null -ne $exitCode) {
            $result = "exit $exitCode"
        }
        Write-LogLine -Text ("{0} -> {1}" -f (Format-CommandLine (@($Command.Name) + @($Options))), $result)
    }

    return $exitCode
}


function Show-StartMenu {
    <#
    Show the command menu until Esc: pick a command, tick its options, run it, and come back
    to the menu when it ends.

    Parameters:
        Optional:
            - ReadKey (scriptblock): Returns the next key as a ConsoleKeyInfo.
        Default:
            - ReadKey: [Console]::ReadKey($true)
    Returns:
        int: The exit code of the last command run, 0 if none ran.
    #>
    param(
        [scriptblock] $ReadKey = { [Console]::ReadKey($true) }
    )

    $exitCode = 0
    $selected = 0
    while ($true) {
        # Read every time: the settings command may have changed a name or an option.
        $commands = @(Get-StartCommand)
        $nameWidth = 0
        foreach ($eachCommand in $commands) {
            $nameWidth = [Math]::Max($nameWidth, $eachCommand.Name.Length)
        }
        $lines = @()
        $details = @()
        foreach ($eachCommand in $commands) {
            $lines += "{0}  {1}" -f $eachCommand.Name.PadRight($nameWidth), $eachCommand.Summary
            $details += $eachCommand.Description
        }

        $pick = Select-MenuItem -Title "$($Settings.App.Title)  start" -Lines $lines -Details $details `
            -Hint $Settings.Menu.Hint -Selected ([Math]::Min($selected, $lines.Count - 1)) -ReadKey $ReadKey
        if (-not $pick) {
            Clear-Host
            return $exitCode
        }

        $selected = $pick.Index
        $command = $commands[$selected]
        $chosen = Get-DefaultOption -Command $command
        if ($command.Options.Count -gt 0) {
            $chosen = Select-Option -Command $command -ReadKey $ReadKey
            if ($null -eq $chosen) {
                continue
            }
        }
        $options = @(Get-OptionArgument -Command $command -Chosen $chosen)

        Clear-Host
        Write-Host ("> " + (Format-CommandLine (@($INVOCATION, $command.Name) + $options))) -ForegroundColor $Settings.Menu.AccentColor
        Write-Host ""
        $exitCode = Invoke-StartCommand -Command $command -Options $options

        Write-Host ""
        Write-Host "Exit code $exitCode. Any key: back to the menu   Esc: quit" -ForegroundColor $Settings.Menu.MutedColor
        if ((& $ReadKey).Key -eq "Escape") {
            Clear-Host
            return $exitCode
        }
    }
}


function Show-StartHelp {
    <#
    Print every command with its options, built from the commands themselves.
    #>

    $menu = $Settings.Menu
    Write-Host "$($Settings.App.Title)  start" -ForegroundColor $menu.TitleColor
    Write-Host ""
    Write-Host ("  {0,-44}  " -f $INVOCATION) -NoNewline
    Write-Host "the menu" -ForegroundColor $menu.MutedColor
    foreach ($eachCommand in Get-StartCommand) {
        $usage = "$INVOCATION $($eachCommand.Name)"
        foreach ($eachOption in $eachCommand.Options) {
            $usage += " [$(Get-OptionLabel $eachOption)]"
        }
        Write-Host ("  {0,-44}  " -f $usage) -NoNewline
        Write-Host $eachCommand.Summary -ForegroundColor $menu.MutedColor
    }
    Write-Host ("  {0,-44}  " -f "$INVOCATION help") -NoNewline
    Write-Host "this list" -ForegroundColor $menu.MutedColor
    Write-Host ""
    Write-Host "  Options typed after a command go to its program unchanged; with none, its default ones are used." -ForegroundColor $menu.MutedColor
    Write-Host "  Commands, programs, options, colours and the log: the `$Settings block in $(Split-Path -Leaf $PSCommandPath)." -ForegroundColor $menu.MutedColor
}


# With nothing given in a console the menu opens; with input redirected there is no one to
# press keys, so the help is printed instead.
if (-not $Command) {
    if ([Console]::IsInputRedirected) {
        Show-StartHelp
        exit 2
    }

    exit (Show-StartMenu)
}

if ($Command -eq "help") {
    Show-StartHelp
    exit 0
}

$selectedCommand = $null
$commandNames = @()
foreach ($eachCommand in Get-StartCommand) {
    $commandNames += $eachCommand.Name
    if ($eachCommand.Name -eq $Command) {
        $selectedCommand = $eachCommand
    }
}
if ($null -eq $selectedCommand) {
    Write-Host "Unknown command '$Command'. Commands: $($commandNames -join ', '), help." -ForegroundColor $Settings.Menu.ErrorColor
    exit 2
}

# Options typed after the command replace its defaults, so a run can turn a default off.
$options = @($args)
if ($options.Count -eq 0) {
    $options = @(Get-OptionArgument -Command $selectedCommand -Chosen (Get-DefaultOption -Command $selectedCommand))
}

exit (Invoke-StartCommand -Command $selectedCommand -Options $options)
