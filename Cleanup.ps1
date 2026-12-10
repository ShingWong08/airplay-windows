<#
.SYNOPSIS
    airplay-windows: deletes the build output and what an editor or a merge left behind.

.DESCRIPTION
    Without a switch it opens a tick list: tick what to delete, run it from the first row,
    and come back to the list when it ends; Esc quits.
    With a switch it starts at once: -Group picks the groups (left out, the default ones),
    -DryRun lists what would go without deleting anything, -Yes skips the question.
    Both target folders go whole, the exe, its settings.ini and its logs included; cargo
    build makes them again. Nothing is deleted while the receiver or mirrortest runs from
    here, since Windows locks a running exe. The groups and the rest are the $Settings block
    below. Each run is logged to logs\cleanup.log.

.EXAMPLE
    .\Cleanup.ps1

.EXAMPLE
    .\Cleanup.ps1 -DryRun

.EXAMPLE
    .\Cleanup.ps1 -Yes

.EXAMPLE
    .\Cleanup.ps1 -Group Junk
#>
param(
    # The groups to delete, e.g. Caches,Junk, or All; Tab completes them from the $Settings
    # block. Left out, the groups ticked by default.
    [ArgumentCompleter({
        param($commandName, $parameterName, $wordToComplete, $commandAst)
        $scriptText = Get-Content -LiteralPath (Get-Command $commandAst.GetCommandName()).Source -Raw
        $names = @()
        foreach ($eachMatch in [regex]::Matches($scriptText, '(?m)^\s+Name = "([^"]+)"')) {
            $names += $eachMatch.Groups[1].Value
        }
        $names += "All"
        $names | Where-Object { $_ -like "$wordToComplete*" }
    })]
    [string[]] $Group,
    # List what would be deleted, and how big it is; delete nothing.
    [switch] $DryRun,
    # Delete without asking first, for a script that cannot answer.
    [switch] $Yes,
    # Print what this script takes.
    [switch] $Help
)

$ErrorActionPreference = "Stop"

# Room kept free on the right, so a full-width highlighted row never wraps.
$LINE_MARGIN = 3
# How this script is typed, for the command lines it shows.
$INVOCATION = ".\" + (Split-Path -Leaf $PSCommandPath)

# Every knob of this script. Edit a value, save, and the next run uses it.
#
#   App.Title          Shown in the list's title and in help.
#   Groups             One row of the tick list each, in order; a run that names no group
#                      takes the ones with Default = $true. A group deletes any of:
#     Paths              Files or folders relative to this folder, whole; wildcards work. A
#                        full path, e.g. "$env:LOCALAPPDATA\...", may be outside the project.
#     FolderNames        Folders with these names, whole, wherever they are.
#     FilePatterns       Files matching these, wherever they are.
#   SkipFolders        Folder names never searched for FolderNames and FilePatterns.
#   Keep               Never deleted, whatever a group matches; relative to this folder.
#   LockingPrograms    Process names; nothing is deleted while one runs from this folder,
#                      since Windows locks its exe.
#   Confirm, Menu, Log The question before deleting, colours and keys, the log file.
$Settings = @{

    App = @{
        Title = "airplay-windows"
    }

    Groups = @(
        @{
            Name = "Build"
            Help = "Both target folders: the exe, its settings.ini and its logs included"
            Paths = @("target", "tools\mirrortest\target")
            Default = $true
        }
        @{
            Name = "Junk"
            Help = "Editor, merge, rustfmt and Explorer leftovers"
            FilePatterns = @(
                "Thumbs.db", "Desktop.ini", ".DS_Store",
                "*.swp", "*.swo", "*~", "*.tmp", "*.bak", "*.orig", "*.rej", "*.rs.bk"
            )
            Default = $true
        }
        @{
            Name = "Logs"
            Help = "logs\, what start.ps1 and Cleanup.ps1 write"
            Paths = @("logs")
            Default = $false
        }
    )

    # Git's data, and the build output, which Build takes whole.
    SkipFolders = @(".git", "target")
    Keep = @()
    # The receiver and the test tool; Windows locks their exe while they run.
    LockingPrograms = @("airplay-windows", "mirrortest")

    # Ask before deleting; -Yes, or ticking it in the list, skips the question.
    Confirm = $true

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
        # The last line of the tick list.
        Hint = "Space tick   Enter on Run: start   1-9 tick   Esc quit"
    }

    Log = @{
        # One line per run in Folder\FileName, so what was freed can be looked up later.
        Enabled = $true
        Folder = "logs"
        FileName = "cleanup.log"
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


function Format-Size {
    <#
    A byte count as people read it.

    Parameters:
        Mandatory:
            - Bytes (long): A size in bytes.
    Returns:
        string: e.g. "1.2 GB", "530.4 MB", "12 KB", "300 bytes".
    #>
    param(
        [long] $Bytes
    )

    if ($Bytes -ge 1GB) {
        return "{0:N1} GB" -f ($Bytes / 1GB)
    }
    if ($Bytes -ge 1MB) {
        return "{0:N1} MB" -f ($Bytes / 1MB)
    }
    if ($Bytes -ge 1KB) {
        return "{0:N0} KB" -f ($Bytes / 1KB)
    }

    return "$Bytes bytes"
}


function Get-EntrySize {
    <#
    The size of a file, or of every file in a folder and its subfolders.

    Parameters:
        Mandatory:
            - Entry (FileSystemInfo): A file or a folder.
    Returns:
        long: Bytes; 0 for an empty folder.
    #>
    param(
        [System.IO.FileSystemInfo] $Entry
    )

    if ($Entry -isnot [System.IO.DirectoryInfo]) {
        return [long] $Entry.Length
    }

    $total = (Get-ChildItem -LiteralPath $Entry.FullName -Recurse -File -Force |
        Measure-Object -Property Length -Sum).Sum
    if ($null -eq $total) {
        return 0
    }

    return [long] $total
}


function Add-CleanupTarget {
    <#
    Put a file or folder on the deletion list once, with the name shown and its size. One that
    a Keep entry protects is left off; so is one outside the project, unless the setting named
    it by its full path, so a wrong pattern cannot reach anything else. The project itself, a
    folder above it and a drive root are never taken.

    Parameters:
        Mandatory:
            - Targets (OrderedDictionary): Full path -> target; the list being built.
            - Path (string): The file or folder.
            - Group (string): The group it is deleted for, e.g. "Caches".
        Optional:
            - AllowOutside (bool): Whether it may be outside the project.
        Default:
            - AllowOutside: $false
    #>
    param(
        [System.Collections.Specialized.OrderedDictionary] $Targets,
        [string] $Path,
        [string] $Group,

        [bool] $AllowOutside = $false
    )

    $ignoreCase = [System.StringComparison]::OrdinalIgnoreCase
    $fullPath = [System.IO.Path]::GetFullPath($Path).TrimEnd("\")
    if ($Targets.Contains($fullPath)) {
        return
    }

    $rootPath = $PSScriptRoot.TrimEnd("\")
    $isInside = $fullPath.StartsWith($rootPath + "\", $ignoreCase)
    $isProjectOrAbove = ($rootPath + "\").StartsWith($fullPath + "\", $ignoreCase)
    $isDriveRoot = [System.IO.Path]::GetPathRoot($fullPath).TrimEnd("\") -eq $fullPath
    if (-not $isInside -and (-not $AllowOutside -or $isProjectOrAbove -or $isDriveRoot)) {
        Write-Host "  skipped, outside the project: $fullPath" -ForegroundColor $Settings.Menu.WarningColor
        return
    }

    foreach ($eachKeep in $Settings.Keep) {
        $keepPath = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot $eachKeep)).TrimEnd("\")
        if ($keepPath -eq $fullPath -or $keepPath.StartsWith($fullPath + "\", $ignoreCase)) {
            Write-Host "  kept: $eachKeep" -ForegroundColor $Settings.Menu.MutedColor
            return
        }
    }

    $name = $fullPath
    if ($isInside) {
        $name = $fullPath.Substring($rootPath.Length + 1)
    }
    $Targets[$fullPath] = [pscustomobject] @{
        Path = $fullPath
        Name = $name
        Group = $Group
        Bytes = Get-EntrySize (Get-Item -LiteralPath $fullPath -Force)
    }
}


function Get-FileGroup {
    <#
    The first group with a FilePatterns entry that matches a file name.

    Parameters:
        Mandatory:
            - Name (string): A file name, e.g. "server.cpython-315.pyc".
            - Groups (hashtable[]): The groups to try, in order.
    Returns:
        hashtable: The matching group; $null when none matches.
    #>
    param(
        [string] $Name,
        [hashtable[]] $Groups
    )

    foreach ($eachGroup in $Groups) {
        foreach ($eachPattern in $eachGroup.FilePatterns) {
            if ($Name -like $eachPattern) {
                return $eachGroup
            }
        }
    }

    return $null
}


function Find-Leftover {
    <#
    Walk a folder and put on the list what the groups' FolderNames and FilePatterns match: a
    matching folder whole, a matching file on its own. Folders in SkipFolders, folders already
    on the list and links are never entered, so the walk stays in the project and counts no
    file twice.

    Parameters:
        Mandatory:
            - Folder (string): Where to start.
            - Targets (OrderedDictionary): Full path -> target; filled with the matches.
            - Groups (hashtable[]): The groups to look for.
    #>
    param(
        [string] $Folder,
        [System.Collections.Specialized.OrderedDictionary] $Targets,
        [hashtable[]] $Groups
    )

    foreach ($eachItem in Get-ChildItem -LiteralPath $Folder -Force) {
        if (-not $eachItem.PSIsContainer) {
            $fileGroup = Get-FileGroup -Name $eachItem.Name -Groups $Groups
            if ($fileGroup) {
                Add-CleanupTarget -Targets $Targets -Path $eachItem.FullName -Group $fileGroup.Name
            }
            continue
        }

        if ($Settings.SkipFolders -contains $eachItem.Name -or $Targets.Contains($eachItem.FullName)) {
            continue
        }
        if ($eachItem.Attributes -band [System.IO.FileAttributes]::ReparsePoint) {
            continue
        }

        $folderGroup = $null
        foreach ($eachGroup in $Groups) {
            if ($eachGroup.FolderNames -contains $eachItem.Name) {
                $folderGroup = $eachGroup
                break
            }
        }
        if ($folderGroup) {
            Add-CleanupTarget -Targets $Targets -Path $eachItem.FullName -Group $folderGroup.Name
            continue
        }

        Find-Leftover -Folder $eachItem.FullName -Targets $Targets -Groups $Groups
    }
}


function Get-CleanupTarget {
    <#
    Everything the named groups would delete, measured, without deleting anything: each
    group's Paths first, then one walk for all their FolderNames and FilePatterns.

    Parameters:
        Mandatory:
            - GroupNames (string[]): Names from the Groups settings, e.g. "Caches", "Junk".
    Returns:
        OrderedDictionary: Full path -> target with Path, Name, Group and Bytes.
    #>
    param(
        [string[]] $GroupNames
    )

    $targets = [ordered]@{}
    $walkGroups = @()
    foreach ($eachGroup in $Settings.Groups) {
        if ($GroupNames -notcontains $eachGroup.Name) {
            continue
        }

        foreach ($eachPath in $eachGroup.Paths) {
            $isFullPath = [System.IO.Path]::IsPathRooted($eachPath)
            $pattern = $eachPath
            if (-not $isFullPath) {
                $pattern = Join-Path $PSScriptRoot $eachPath
            }
            foreach ($eachItem in Get-Item -Path $pattern -Force -ErrorAction SilentlyContinue) {
                Add-CleanupTarget -Targets $targets -Path $eachItem.FullName -Group $eachGroup.Name `
                    -AllowOutside $isFullPath
            }
        }
        if ($eachGroup.FolderNames -or $eachGroup.FilePatterns) {
            $walkGroups += $eachGroup
        }
    }

    if ($walkGroups.Count -gt 0) {
        Find-Leftover -Folder $PSScriptRoot -Targets $targets -Groups $walkGroups
    }

    return $targets
}


function Get-LockingProcess {
    <#
    The first process named in LockingPrograms that runs from this folder: Windows locks its
    exe, so deleting the folder around it would fail halfway.

    Returns:
        System.Diagnostics.Process: The running program; $null when none runs from here.
    #>

    if (@($Settings.LockingPrograms).Count -eq 0) {
        return $null
    }

    $rootPath = $PSScriptRoot.TrimEnd("\") + "\"
    foreach ($eachProcess in Get-Process -Name $Settings.LockingPrograms -ErrorAction SilentlyContinue) {
        if ($eachProcess.Path -and $eachProcess.Path.StartsWith($rootPath, [System.StringComparison]::OrdinalIgnoreCase)) {
            return $eachProcess
        }
    }

    return $null
}


function Invoke-Cleanup {
    <#
    Collect what the named groups match, print it by group with sizes, ask when Confirm is on,
    then delete it with a progress line.

    Parameters:
        Mandatory:
            - GroupNames (string[]): Names from the Groups settings, e.g. "Caches", "Junk".
        Optional:
            - DryRun (switch): Print the list without deleting it.
            - Yes (switch): Delete without asking first.
        Default:
            - DryRun: off
            - Yes: off
    Returns:
        int: 0 when everything went, nothing matched or the question was answered no; 1 when
        something could not be deleted, a locking program runs, or there was no one to ask.
    #>
    param(
        [string[]] $GroupNames,

        [switch] $DryRun,
        [switch] $Yes
    )

    $menu = $Settings.Menu
    $targets = @((Get-CleanupTarget -GroupNames $GroupNames).Values)
    if ($targets.Count -eq 0) {
        Write-Host "Nothing to clean." -ForegroundColor $menu.SuccessColor
        return 0
    }

    $totalBytes = 0
    foreach ($eachTarget in $targets) {
        $totalBytes += $eachTarget.Bytes
    }
    $itemWord = "items"
    if ($targets.Count -eq 1) {
        $itemWord = "item"
    }

    # Deleted in the order they are listed, so the progress line follows the list.
    $listed = [System.Collections.Generic.List[object]]::new()
    Write-Host ""
    foreach ($eachName in $GroupNames) {
        $matching = [System.Collections.Generic.List[object]]::new()
        foreach ($eachTarget in $targets) {
            if ($eachTarget.Group -eq $eachName) {
                $matching.Add($eachTarget)
            }
        }
        if ($matching.Count -eq 0) {
            continue
        }

        Write-Host "  $eachName" -ForegroundColor $menu.AccentColor
        foreach ($eachTarget in ($matching | Sort-Object -Property Name)) {
            Write-Host ("    {0,10}  " -f (Format-Size $eachTarget.Bytes)) -NoNewline -ForegroundColor $menu.WarningColor
            Write-Host $eachTarget.Name
            $listed.Add($eachTarget)
        }
        Write-Host ""
    }
    Write-Host "  $($targets.Count) $itemWord, $(Format-Size $totalBytes)." -ForegroundColor $menu.TitleColor

    $groupText = $GroupNames -join ","
    if ($DryRun) {
        Write-Host ""
        Write-Host "  Dry run: nothing was deleted. Leave out -DryRun to delete." -ForegroundColor $menu.SuccessColor
        Write-LogLine -Text ("DryRun Group={0} Items={1} Bytes={2}" -f $groupText, $targets.Count, $totalBytes)
        return 0
    }

    $lockingProcess = Get-LockingProcess
    if ($lockingProcess) {
        Write-Host ""
        Write-Host "  $($lockingProcess.Name) is running from this folder (PID $($lockingProcess.Id)). Close it first: Windows locks its files." -ForegroundColor $menu.ErrorColor
        return 1
    }

    if ($Settings.Confirm -and -not $Yes) {
        Write-Host ""
        if ([Console]::IsInputRedirected) {
            Write-Host "  Nothing was deleted: there is no one to ask. Add -Yes to delete without asking." -ForegroundColor $menu.ErrorColor
            return 1
        }

        Write-Host "  Delete these $($targets.Count) $itemWord?   Y delete   any other key cancels" -ForegroundColor $menu.WarningColor
        if ("$([Console]::ReadKey($true).KeyChar)" -ne "y") {
            Write-Host "  Cancelled. Nothing was deleted." -ForegroundColor $menu.MutedColor
            return 0
        }
    }

    Write-Host ""
    $width = Get-MenuWidth
    $logFolder = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot $Settings.Log.Folder)).TrimEnd("\")
    $isLogDeleted = $false
    $freedBytes = 0
    $failures = 0
    for ($index = 0; $index -lt $listed.Count; $index++) {
        $eachTarget = $listed[$index]
        $progress = "  {0}/{1}  {2}" -f ($index + 1), $listed.Count, $eachTarget.Name
        if ($progress.Length -gt $width) {
            $progress = $progress.Substring(0, $width)
        }
        Write-Host ("`r" + $progress.PadRight($width)) -NoNewline
        try {
            Remove-Item -LiteralPath $eachTarget.Path -Recurse -Force
            $freedBytes += $eachTarget.Bytes
        }
        catch {
            Write-Host ""
            Write-Host "  not deleted: $($eachTarget.Name): $($_.Exception.Message)" -ForegroundColor $menu.ErrorColor
            $failures += 1
        }
        if ($eachTarget.Path -eq $logFolder -or $eachTarget.Path.StartsWith($logFolder + "\", [System.StringComparison]::OrdinalIgnoreCase)) {
            $isLogDeleted = $true
        }
    }
    Write-Host ""
    Write-Host ""

    # This run's own line would put the log folder straight back, so a run that deletes it
    # is not logged.
    if (-not $isLogDeleted) {
        Write-LogLine -Text ("Group={0} Freed={1} Deleted={2} Failed={3}" -f $groupText, $freedBytes, ($targets.Count - $failures), $failures)
    }

    if ($failures -gt 0) {
        Write-Host "  $failures item(s) could not be deleted; see the red lines above." -ForegroundColor $menu.ErrorColor
        return 1
    }

    Write-Host "  Freed $(Format-Size $freedBytes) from $($targets.Count) $itemWord." -ForegroundColor $menu.SuccessColor
    return 0
}


function Get-GroupDetail {
    <#
    What a group deletes, spelled out for the line under the tick list.

    Parameters:
        Mandatory:
            - Group (hashtable): One of the Groups settings.
    Returns:
        string: e.g. "Paths: target   Folders: __pycache__   Files: *.pyc, *.tmp".
    #>
    param(
        [hashtable] $Group
    )

    $parts = @($Group.Help)
    if ($Group.Paths) {
        $parts += "Paths: " + ($Group.Paths -join ", ")
    }
    if ($Group.FolderNames) {
        $parts += "Folders anywhere: " + ($Group.FolderNames -join ", ")
    }
    if ($Group.FilePatterns) {
        $parts += "Files anywhere: " + ($Group.FilePatterns -join ", ")
    }

    return $parts -join "`n"
}


function Show-CleanupMenu {
    <#
    Show the tick list until Esc: tick groups and switches, run them from the first row, and
    come back to the list with the same ticks when it ends.

    Parameters:
        Optional:
            - ReadKey (scriptblock): Returns the next key as a ConsoleKeyInfo.
        Default:
            - ReadKey: [Console]::ReadKey($true)
    Returns:
        int: The exit code of the last run, 0 if none ran.
    #>
    param(
        [scriptblock] $ReadKey = { [Console]::ReadKey($true) }
    )

    $menu = $Settings.Menu
    $rows = @()
    $chosen = @{}
    foreach ($eachGroup in $Settings.Groups) {
        $rows += @{ Key = $eachGroup.Name; Help = $eachGroup.Help; Detail = Get-GroupDetail $eachGroup }
        if ($eachGroup.Default) {
            $chosen[$eachGroup.Name] = $true
        }
    }
    $rows += @{ Key = "-DryRun"; Help = "List what would be deleted; delete nothing"; Detail = "" }
    $rows += @{ Key = "-Yes"; Help = "Delete without asking first"; Detail = "" }

    $labelWidth = 0
    $details = @("Enter starts the command line above with what is ticked.")
    foreach ($eachRow in $rows) {
        $labelWidth = [Math]::Max($labelWidth, $eachRow.Key.Length)
        $details += $eachRow.Detail
    }

    $exitCode = 0
    $selected = 0
    while ($true) {
        $groupNames = @()
        foreach ($eachGroup in $Settings.Groups) {
            if ($chosen.Contains($eachGroup.Name)) {
                $groupNames += $eachGroup.Name
            }
        }
        $arguments = @($INVOCATION)
        if ($groupNames.Count -gt 0) {
            $arguments += "-Group", ($groupNames -join ",")
        }
        foreach ($eachSwitch in @("-DryRun", "-Yes")) {
            if ($chosen.Contains($eachSwitch)) {
                $arguments += $eachSwitch
            }
        }

        $lines = @("Run   " + (Format-CommandLine $arguments))
        foreach ($eachRow in $rows) {
            $mark = "[ ]"
            if ($chosen.Contains($eachRow.Key)) {
                $mark = "[x]"
            }
            $lines += "{0} {1}  {2}" -f $mark, $eachRow.Key.PadRight($labelWidth), $eachRow.Help
        }

        $pick = Select-MenuItem -Title "$($Settings.App.Title)  cleanup" -Lines $lines -Details $details `
            -Hint $menu.Hint -Selected $selected -ReadKey $ReadKey
        if (-not $pick) {
            Clear-Host
            return $exitCode
        }

        $selected = $pick.Index
        if ($selected -gt 0) {
            $key = $rows[$selected - 1].Key
            if ($chosen.Contains($key)) {
                $chosen.Remove($key)
            }
            else {
                $chosen[$key] = $true
            }
            continue
        }
        if ($pick.Key -eq "Spacebar") {
            continue
        }

        Clear-Host
        Write-Host ("> " + (Format-CommandLine $arguments)) -ForegroundColor $menu.AccentColor
        if ($groupNames.Count -eq 0) {
            Write-Host "Tick at least one group first." -ForegroundColor $menu.WarningColor
            $exitCode = 2
        }
        else {
            $exitCode = Invoke-Cleanup -GroupNames $groupNames -DryRun:$chosen.Contains("-DryRun") -Yes:$chosen.Contains("-Yes")
        }

        Write-Host ""
        Write-Host "Exit code $exitCode. Any key: back to the list   Esc: quit" -ForegroundColor $menu.MutedColor
        if ((& $ReadKey).Key -eq "Escape") {
            Clear-Host
            return $exitCode
        }
    }
}


function Show-CleanupHelp {
    <#
    Print what this script takes, and every group with what it deletes.
    #>

    $menu = $Settings.Menu
    Write-Host "$($Settings.App.Title)  cleanup" -ForegroundColor $menu.TitleColor
    Write-Host ""
    $usages = [ordered]@{
        $INVOCATION = "the tick list"
        "$INVOCATION -DryRun" = "list what the default groups would delete"
        "$INVOCATION -Group Name1,Name2" = "delete those groups, after asking"
        "$INVOCATION -Group All -Yes" = "delete every group without asking"
    }
    foreach ($eachUsage in $usages.Keys) {
        Write-Host ("  {0,-36}  " -f $eachUsage) -NoNewline
        Write-Host $usages[$eachUsage] -ForegroundColor $menu.MutedColor
    }
    Write-Host ""
    foreach ($eachGroup in $Settings.Groups) {
        $text = $eachGroup.Help
        if ($eachGroup.Default) {
            $text += " (default)"
        }
        Write-Host ("  {0,-12}  " -f $eachGroup.Name) -NoNewline
        Write-Host $text -ForegroundColor $menu.MutedColor
    }
    Write-Host ""
    Write-Host "  Groups, the skip and keep lists, colours and the log: the `$Settings block in $(Split-Path -Leaf $PSCommandPath)." -ForegroundColor $menu.MutedColor
}


# A name this script has no parameter for lands in $args; say so instead of ignoring it.
if ($args.Count -gt 0) {
    Write-Host "$(Split-Path -Leaf $PSCommandPath) does not take $($args -join ' ')." -ForegroundColor $Settings.Menu.ErrorColor
    exit 2
}

if ($Help) {
    Show-CleanupHelp
    exit 0
}

# Nothing given at all: the tick list. With input redirected there is no one to press keys,
# so print what this script takes instead of guessing what to delete.
if (-not $Group -and -not $DryRun -and -not $Yes) {
    if ([Console]::IsInputRedirected) {
        Show-CleanupHelp
        exit 2
    }

    exit (Show-CleanupMenu)
}

# powershell -File passes "Caches,Junk" as one string, so commas split it here as well.
$requestedNames = @()
foreach ($eachPart in ($Group -join ",") -split ",") {
    if ($eachPart.Trim()) {
        $requestedNames += $eachPart.Trim()
    }
}

$allNames = @()
foreach ($eachGroup in $Settings.Groups) {
    $allNames += $eachGroup.Name
}
foreach ($eachName in $requestedNames) {
    if ($eachName -ne "All" -and $allNames -notcontains $eachName) {
        Write-Host "Unknown group '$eachName'. Groups: $($allNames -join ', '), All." -ForegroundColor $Settings.Menu.ErrorColor
        exit 2
    }
}

# No group named: the ones ticked by default, as the tick list starts.
$groupNames = @()
foreach ($eachGroup in $Settings.Groups) {
    $isWanted = $eachGroup.Default
    if ($requestedNames.Count -gt 0) {
        $isWanted = $requestedNames -contains "All" -or $requestedNames -contains $eachGroup.Name
    }
    if ($isWanted) {
        $groupNames += $eachGroup.Name
    }
}

Write-Host "$($Settings.App.Title)  cleanup" -ForegroundColor $Settings.Menu.TitleColor
exit (Invoke-Cleanup -GroupNames $groupNames -DryRun:$DryRun -Yes:$Yes)
