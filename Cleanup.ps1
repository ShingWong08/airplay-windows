<#
Delete everything in this repository that a build or an editor left behind: the target
folders of the receiver and of tools\mirrortest (each exe, its settings.ini and its logs
included), and editor, merge and Windows leftovers. cargo build makes the build output
again.

Parameters:
    Optional:
        - DryRun (switch): List what would be deleted and how big it is; delete nothing.
    Default:
        - DryRun: off
Example:
    .\Cleanup.ps1 -DryRun
    .\Cleanup.ps1
#>
param(
    [switch] $DryRun
)

$ErrorActionPreference = "Stop"

# Build output; cargo makes each of them again on the next build.
$TARGET_FOLDERS = @("target", "tools\mirrortest\target")
# Leftovers from editors, merges, rustfmt and Windows Explorer; nothing in the repo uses them.
$JUNK_PATTERNS = @(
    "Thumbs.db", "Desktop.ini", ".DS_Store",
    "*.swp", "*.swo", "*~", "*.tmp", "*.bak", "*.orig", "*.rej", "*.rs.bk"
)
# Never searched for junk: git's own data, and the build output handled above.
$SKIPPED_FOLDERS = @(".git", "target")
# Programs whose exe lives in a target folder; Windows locks it while they run.
$PROGRAMS = @("airplay-windows", "mirrortest")
# Width of the name column, so sizes line up.
$NAME_WIDTH = 32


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


function Get-FolderSize {
    <#
    The total size of the files in a folder and all of its subfolders.

    Parameters:
        Mandatory:
            - Path (string): The folder.
    Returns:
        long: Bytes; 0 for an empty folder.
    #>
    param(
        [string] $Path
    )

    $total = (Get-ChildItem -LiteralPath $Path -Recurse -File -Force | Measure-Object -Property Length -Sum).Sum
    if ($null -eq $total) {
        return 0
    }

    return [long] $total
}


function Find-JunkFiles {
    <#
    Collect the files matching JUNK_PATTERNS under a folder, without entering .git or
    target folders.

    Parameters:
        Mandatory:
            - Folder (string): Where to start.
            - Found (List[FileInfo]): Filled with the matches.
    #>
    param(
        [string] $Folder,
        [System.Collections.Generic.List[System.IO.FileInfo]] $Found
    )

    foreach ($eachItem in Get-ChildItem -LiteralPath $Folder -Force) {
        if ($eachItem.PSIsContainer) {
            if ($SKIPPED_FOLDERS -notcontains $eachItem.Name) {
                Find-JunkFiles -Folder $eachItem.FullName -Found $Found
            }
            continue
        }

        foreach ($eachPattern in $JUNK_PATTERNS) {
            if ($eachItem.Name -like $eachPattern) {
                $Found.Add($eachItem)
                break
            }
        }
    }
}


function Remove-Entry {
    <#
    Delete a file or folder and print one coloured line about it: the name, its size, and
    what happened.

    Parameters:
        Mandatory:
            - Path (string): The file or folder.
            - Name (string): How to show it, e.g. "tools\mirrortest\target".
            - Bytes (long): Its size.
    Returns:
        bool: Whether it is gone (or, in a dry run, would be deleted).
    #>
    param(
        [string] $Path,
        [string] $Name,
        [long] $Bytes
    )

    Write-Host ("  {0,-$NAME_WIDTH}" -f $Name) -NoNewline
    Write-Host ("{0,10}  " -f (Format-Size $Bytes)) -ForegroundColor Yellow -NoNewline
    if ($DryRun) {
        Write-Host "would be deleted" -ForegroundColor DarkGray
        return $true
    }

    try {
        Remove-Item -LiteralPath $Path -Recurse -Force
    }
    catch {
        Write-Host "not deleted: $($_.Exception.Message)" -ForegroundColor Red
        return $false
    }
    Write-Host "deleted" -ForegroundColor Green

    return $true
}


$root = $PSScriptRoot

Write-Host ""
Write-Host "airplay-windows cleanup" -ForegroundColor Cyan
if ($DryRun) {
    Write-Host "Dry run: nothing is deleted." -ForegroundColor DarkGray
}
Write-Host ""

foreach ($eachProcess in Get-Process -Name $PROGRAMS -ErrorAction SilentlyContinue) {
    if ($eachProcess.Path -and $eachProcess.Path.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) {
        Write-Host "$($eachProcess.Name) is running (PID $($eachProcess.Id)). Close it first: Windows locks its exe." -ForegroundColor Red
        exit 1
    }
}

$freedBytes = 0
$failures = 0

Write-Host "Build output" -ForegroundColor Cyan
foreach ($eachFolder in $TARGET_FOLDERS) {
    $path = Join-Path $root $eachFolder
    if (-not (Test-Path -LiteralPath $path)) {
        Write-Host ("  {0,-$NAME_WIDTH}{1,10}  already clean" -f $eachFolder, "") -ForegroundColor DarkGray
        continue
    }

    $bytes = Get-FolderSize $path
    if (Remove-Entry -Path $path -Name $eachFolder -Bytes $bytes) {
        $freedBytes += $bytes
    }
    else {
        $failures += 1
    }
}

Write-Host ""
Write-Host "Leftover files" -ForegroundColor Cyan
$junkFiles = [System.Collections.Generic.List[System.IO.FileInfo]]::new()
Find-JunkFiles -Folder $root -Found $junkFiles
if ($junkFiles.Count -eq 0) {
    Write-Host "  none" -ForegroundColor DarkGray
}
foreach ($eachFile in $junkFiles) {
    $name = $eachFile.FullName.Substring($root.Length + 1)
    if (Remove-Entry -Path $eachFile.FullName -Name $name -Bytes $eachFile.Length) {
        $freedBytes += $eachFile.Length
    }
    else {
        $failures += 1
    }
}

Write-Host ""
if ($DryRun) {
    Write-Host "Would free $(Format-Size $freedBytes). Run .\Cleanup.ps1 without -DryRun to delete." -ForegroundColor Green
}
else {
    Write-Host "Freed $(Format-Size $freedBytes). Run cargo build --release to build the exe again." -ForegroundColor Green
}
if ($failures -gt 0) {
    Write-Host "$failures item(s) could not be deleted; see the red lines above." -ForegroundColor Red
    exit 1
}
