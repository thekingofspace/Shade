& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'

    $repo = 'thekingofspace/Shade'
    $root = Join-Path $env:LOCALAPPDATA 'Shade'
    $bin = Join-Path $root 'bin'
    $source = Join-Path $root 'source'
    $versionFile = Join-Path $root 'version'

    $release = Invoke-RestMethod "https://api.github.com/repos/$repo/releases/latest" -Headers @{ 'User-Agent' = 'shade-installer' }
    $tag = $release.tag_name
    $version = $tag.TrimStart('v')
    $asset = $release.assets | Where-Object { $_.name -eq "shade-$version-windows-x64.zip" } | Select-Object -First 1
    if (-not $asset) {
        throw "The $tag release has no Windows download."
    }

    $previous = if (Test-Path $versionFile) { (Get-Content $versionFile -Raw).Trim() } else { '' }

    $running = Get-Process -Name shade_studio -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($bin, [StringComparison]::OrdinalIgnoreCase) }
    if ($running) {
        throw 'Close Shade Studio and run this again.'
    }

    New-Item -ItemType Directory -Force -Path $root | Out-Null
    $work = Join-Path ([IO.Path]::GetTempPath()) ('shade-' + [guid]::NewGuid())
    New-Item -ItemType Directory -Force -Path $work | Out-Null

    try {
        if ($previous -eq $version -and (Test-Path (Join-Path $bin 'shade_studio.exe')) -and (Test-Path $source)) {
            Write-Host "Shade $version is already installed and up to date."
        } else {
            Write-Host "Downloading Shade $version..."
            $zip = Join-Path $work 'shade.zip'
            Invoke-WebRequest $asset.browser_download_url -OutFile $zip -UseBasicParsing
            if (Test-Path $bin) {
                Remove-Item $bin -Recurse -Force
            }
            Expand-Archive $zip -DestinationPath $bin -Force

            Write-Host 'Fetching the engine source...'
            if (Get-Command git -ErrorAction SilentlyContinue) {
                if (-not (Test-Path (Join-Path $source '.git'))) {
                    if (Test-Path $source) {
                        Remove-Item $source -Recurse -Force
                    }
                    git -c init.defaultBranch=main init --quiet $source
                    if ($LASTEXITCODE -ne 0) { throw 'git could not create the engine source folder.' }
                    git -C $source remote add origin "https://github.com/$repo.git"
                    if ($LASTEXITCODE -ne 0) { throw 'git could not set up the engine source.' }
                }
                git -C $source fetch --quiet --depth 1 origin "refs/tags/${tag}:refs/tags/${tag}"
                if ($LASTEXITCODE -ne 0) { throw 'git could not fetch the engine source.' }
                git -C $source -c advice.detachedHead=false checkout --quiet --force $tag
                if ($LASTEXITCODE -ne 0) { throw 'git could not check out the engine source.' }
            } else {
                $archive = Join-Path $work 'source.zip'
                Invoke-WebRequest "https://github.com/$repo/archive/refs/tags/$tag.zip" -OutFile $archive -UseBasicParsing
                $unpacked = Join-Path $work 'source'
                Expand-Archive $archive -DestinationPath $unpacked -Force
                if (Test-Path $source) {
                    Remove-Item $source -Recurse -Force
                }
                Move-Item (Get-ChildItem $unpacked | Select-Object -First 1).FullName $source
            }
            Set-Content -Path $versionFile -Value $version
        }

        $icon = Join-Path $root 'shade-studio.ico'
        try {
            Invoke-WebRequest "https://raw.githubusercontent.com/$repo/$tag/install/shade-studio.ico" -OutFile $icon -UseBasicParsing
        } catch {
            $icon = $null
        }
    } finally {
        Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
    }

    $shell = New-Object -ComObject WScript.Shell
    foreach ($folder in @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs'))) {
        $link = $shell.CreateShortcut((Join-Path $folder 'Shade Studio.lnk'))
        $link.TargetPath = Join-Path $bin 'shade_studio.exe'
        $link.WorkingDirectory = $bin
        $link.Description = 'Shade game engine editor'
        if ($icon -and (Test-Path $icon)) {
            $link.IconLocation = "$icon,0"
        }
        $link.Save()
    }

    if ($previous -and $previous -ne $version) {
        Write-Host "Updated Shade from $previous to $version."
    } else {
        Write-Host "Shade $version is installed."
    }
    Write-Host 'Open Shade Studio from the Start menu or your desktop.'
}
