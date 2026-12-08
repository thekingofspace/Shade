& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'

    $repo = if ($env:SHADE_UPDATE_REPO) { $env:SHADE_UPDATE_REPO } else { 'thekingofspace/Shade' }
    $api = if ($env:SHADE_UPDATE_API) { $env:SHADE_UPDATE_API.TrimEnd('/') } else { 'https://api.github.com' }
    $web = if ($env:SHADE_UPDATE_WEB) { $env:SHADE_UPDATE_WEB.TrimEnd('/') } else { 'https://github.com' }
    $root = if ($env:SHADE_INSTALL_DIR) { $env:SHADE_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'Shade' }
    $config = if ($env:SHADE_INSTALLER_CONFIG) { $env:SHADE_INSTALLER_CONFIG } else { Join-Path $env:APPDATA 'ShadeInstaller' }
    $bin = Join-Path $root 'bin'
    $cli = Join-Path $root 'cli'
    $studioExe = Join-Path $bin 'shade_studio.exe'
    $sarExe = Join-Path $cli 'shade-sar.exe'
    $sarAsset = 'shade-sar-windows-x64.exe'
    $source = Join-Path $root 'source'
    $versionFile = Join-Path $root 'version'
    $recordFile = Join-Path $root 'install.json'
    $gnu = 'x86_64-pc-windows-gnu'
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }
    $rustupDist = if ($env:SHADE_RUSTUP_DIST) { $env:SHADE_RUSTUP_DIST.TrimEnd('/') } else { 'https://static.rust-lang.org/rustup/dist' }
    $utf8 = New-Object Text.UTF8Encoding $false

    function Find-RustTool($name) {
        $found = Get-Command $name -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($found) {
            return $found.Path
        }
        $local = Join-Path $cargoHome "bin\$name.exe"
        if (Test-Path $local) {
            return $local
        }
        return $null
    }

    function Get-RustState {
        $ErrorActionPreference = 'Continue'
        $previousAuto = $env:RUSTUP_AUTO_INSTALL
        $env:RUSTUP_AUTO_INSTALL = '0'
        try {
            $cargo = Find-RustTool 'cargo'
            $rustc = Find-RustTool 'rustc'
            if (-not $cargo -or -not $rustc) {
                return 'missing'
            }
            & $cargo --version *> $null
            if ($LASTEXITCODE -ne 0) {
                return 'missing'
            }
            $sysroot = (& $rustc --print sysroot 2> $null | Select-Object -First 1)
            if ($LASTEXITCODE -ne 0 -or -not $sysroot) {
                return 'missing'
            }
            $rustlib = Join-Path $sysroot.Trim() 'lib\rustlib'
            if ((Test-Path $rustlib) -and -not (Test-Path (Join-Path $rustlib "$gnu\lib"))) {
                return 'target'
            }
            return 'ready'
        } finally {
            $env:RUSTUP_AUTO_INSTALL = $previousAuto
        }
    }

    function Read-Choice($name) {
        $value = "$([Environment]::GetEnvironmentVariable($name))".Trim()
        if ($value -match '^(1|y|yes|true|on)$') { return $true }
        if ($value -match '^(0|n|no|false|off)$') { return $false }
        if ($value -eq '') { return $null }
        throw "$name must be 1 (install it) or 0 (skip it)."
    }

    function Ask($question, $default) {
        $answer = Read-Host $question
        if ($answer -match '^\s*y') { return $true }
        if ($answer -match '^\s*n') { return $false }
        return $default
    }

    function Read-Record {
        if (Test-Path $recordFile) {
            try {
                return ([IO.File]::ReadAllText($recordFile).TrimStart([char]0xFEFF) | ConvertFrom-Json)
            } catch {
            }
        }
        $legacy = if (Test-Path $versionFile) { (Get-Content $versionFile -Raw).Trim() } else { '' }
        return [pscustomobject]@{ version = $legacy; tag = $(if ($legacy) { "v$legacy" } else { '' }); studio = $null; sar = $false; sar_version = '' }
    }

    function Set-Field($record, $name, $value) {
        $record | Add-Member -NotePropertyName $name -NotePropertyValue $value -Force
    }

    function Get-JsonText($text) {
        return '"' + "$text".Replace('\', '\\').Replace('"', '\"') + '"'
    }

    function Save-Record($record) {
        New-Item -ItemType Directory -Force -Path $root | Out-Null
        [int64]$installed = 0
        [void][int64]::TryParse("$($record.installed_at)", [ref]$installed)
        $shortcuts = @($record.shortcuts | Where-Object { $_ } | ForEach-Object { '    ' + (Get-JsonText $_) })
        $shortcutText = if ($shortcuts.Count -gt 0) { "[`n" + ($shortcuts -join ",`n") + "`n  ]" } else { '[]' }
        $studio = if ($null -eq $record.studio) { Test-Path $studioExe } else { [bool]$record.studio }
        $lines = @(
            '{',
            ('  "version": ' + (Get-JsonText $record.version) + ','),
            ('  "tag": ' + (Get-JsonText $record.tag) + ','),
            ('  "installed_at": ' + $installed + ','),
            ('  "source": ' + (Get-JsonText $record.source) + ','),
            ('  "shortcuts": ' + $shortcutText + ','),
            ('  "studio": ' + "$studio".ToLowerInvariant() + ','),
            ('  "sar": ' + "$([bool]$record.sar)".ToLowerInvariant() + ','),
            ('  "sar_version": ' + (Get-JsonText $record.sar_version)),
            '}'
        )
        [IO.File]::WriteAllText($recordFile, (($lines -join "`n") + "`n"), $utf8)
    }

    function Send-EnvironmentChange {
        try {
            if (-not ('ShadeInstaller.NativeMethods' -as [type])) {
                Add-Type -Namespace ShadeInstaller -Name NativeMethods -MemberDefinition '[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessageTimeout(IntPtr window, uint message, UIntPtr wParam, string lParam, uint flags, uint timeout, out UIntPtr result);'
            }
            $result = [UIntPtr]::Zero
            [ShadeInstaller.NativeMethods]::SendMessageTimeout([IntPtr]0xffff, 0x1A, [UIntPtr]::Zero, 'Environment', 2, 5000, [ref]$result) | Out-Null
        } catch {
            [Environment]::SetEnvironmentVariable('SHADE_PATH_REFRESH', '1', 'User')
            [Environment]::SetEnvironmentVariable('SHADE_PATH_REFRESH', $null, 'User')
        }
    }

    function Test-PathEntry($value, $folder) {
        $wanted = [Environment]::ExpandEnvironmentVariables($folder).Trim().Trim('"').Replace('/', '\').TrimEnd('\').ToLowerInvariant()
        foreach ($entry in ("$value" -split ';')) {
            $item = [Environment]::ExpandEnvironmentVariables($entry.Trim().Trim('"')).Replace('/', '\').TrimEnd('\').ToLowerInvariant()
            if ($item -and $item -eq $wanted) {
                return $true
            }
        }
        return $false
    }

    function Add-UserPath($folder) {
        if ($env:SHADE_PATH_FILE) {
            $value = if (Test-Path $env:SHADE_PATH_FILE) { [IO.File]::ReadAllText($env:SHADE_PATH_FILE).TrimEnd("`r", "`n") } else { '' }
            if (Test-PathEntry $value $folder) {
                return
            }
            $updated = if (-not $value -or $value.EndsWith(';')) { "$value$folder" } else { "$value;$folder" }
            [IO.File]::WriteAllText($env:SHADE_PATH_FILE, $updated, $utf8)
        } else {
            $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
            try {
                $value = [string]$key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
                if (Test-PathEntry $value $folder) {
                    return
                }
                $updated = if (-not $value -or $value.EndsWith(';')) { "$value$folder" } else { "$value;$folder" }
                $key.SetValue('Path', $updated, [Microsoft.Win32.RegistryValueKind]::ExpandString)
            } finally {
                $key.Close()
            }
            Send-EnvironmentChange
        }
        Write-Host "Added $folder to your user PATH. Open a new terminal to use the shade-sar command."
    }

    $record = Read-Record
    $studioInstalled = (Test-Path $studioExe) -and ($record.studio -ne $false)
    $sarInstalled = (Test-Path $sarExe) -and (($record.sar -eq $true) -or -not (Test-Path $recordFile))
    $interactive = [Environment]::UserInteractive -and -not [Console]::IsInputRedirected

    $installStudio = Read-Choice 'SHADE_INSTALL_STUDIO'
    $installSar = Read-Choice 'SHADE_INSTALL_SAR'
    $installRust = Read-Choice 'SHADE_INSTALL_RUST'
    if ($null -eq $installStudio) {
        if ($studioInstalled) {
            $installStudio = $true
        } elseif ($interactive) {
            $installStudio = Ask 'Install Shade Studio (the editor, player, server and engine source)? [Y/n]' $true
        } else {
            $installStudio = $true
        }
    }
    if ($null -eq $installSar) {
        if ($sarInstalled) {
            $installSar = $true
        } elseif ($interactive) {
            $installSar = Ask 'Also install shade-sar, the command that builds .sar mods from a folder? [y/N]' $false
        } else {
            $installSar = $false
        }
    }
    $rustState = Get-RustState
    if ($null -eq $installRust) {
        if ($rustState -eq 'ready') {
            $installRust = $false
        } elseif ($interactive -and $installStudio) {
            $question = if ($rustState -eq 'target') { "Shade builds Windows games with the $gnu Rust target, which is missing. Add it with rustup now? [Y/n]" } else { "Shade compiles games with Rust (cargo), which was not found. Install Rust with rustup now (stable, $gnu, minimal profile)? [Y/n]" }
            $installRust = Ask $question $true
        } elseif ($interactive) {
            $installRust = Ask 'Rust (cargo) is not set up. Install it with rustup now? [y/N]' $false
        } elseif ($installStudio) {
            Write-Host 'Rust (cargo) is not set up for Shade, so it will be installed with rustup. Set SHADE_INSTALL_RUST=0 to skip it.'
            $installRust = $true
        } else {
            $installRust = $false
        }
    }
    if (-not $installStudio -and -not $installSar -and -not $installRust) {
        Write-Host 'Nothing to install: Shade Studio, shade-sar and Rust were all left out.'
        return
    }

    if ($installStudio -or $installSar) {
        $release = Invoke-RestMethod "$api/repos/$repo/releases/latest" -Headers @{ 'User-Agent' = 'shade-installer' }
        $tag = $release.tag_name
        $version = $tag.TrimStart('v')
        New-Item -ItemType Directory -Force -Path $root | Out-Null
    }

    if ($installStudio) {
        $asset = $release.assets | Where-Object { $_.name -eq "shade-$version-windows-x64.zip" } | Select-Object -First 1
        if (-not $asset) {
            throw "The $tag release has no Windows download."
        }

        $previous = if (Test-Path $versionFile) { (Get-Content $versionFile -Raw).Trim() } else { '' }

        $running = Get-Process -Name shade_studio -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($bin, [StringComparison]::OrdinalIgnoreCase) }
        if ($running) {
            throw 'Close Shade Studio and run this again.'
        }

        $work = Join-Path ([IO.Path]::GetTempPath()) ('shade-' + [guid]::NewGuid())
        New-Item -ItemType Directory -Force -Path $work | Out-Null

        try {
            if ($previous -eq $version -and (Test-Path $studioExe) -and (Test-Path $source)) {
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
                if ((Get-Command git -ErrorAction SilentlyContinue) -and -not $env:SHADE_UPDATE_NO_GIT) {
                    if (-not (Test-Path (Join-Path $source '.git'))) {
                        if (Test-Path $source) {
                            Remove-Item $source -Recurse -Force
                        }
                        git -c init.defaultBranch=main init --quiet $source
                        if ($LASTEXITCODE -ne 0) { throw 'git could not create the engine source folder.' }
                        git -C $source remote add origin "$web/$repo.git"
                        if ($LASTEXITCODE -ne 0) { throw 'git could not set up the engine source.' }
                    }
                    git -C $source fetch --quiet --depth 1 origin "refs/tags/${tag}:refs/tags/${tag}"
                    if ($LASTEXITCODE -ne 0) { throw 'git could not fetch the engine source.' }
                    git -C $source -c advice.detachedHead=false checkout --quiet --force $tag
                    if ($LASTEXITCODE -ne 0) { throw 'git could not check out the engine source.' }
                } else {
                    $archive = Join-Path $work 'source.zip'
                    Invoke-WebRequest "$web/$repo/archive/refs/tags/$tag.zip" -OutFile $archive -UseBasicParsing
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

        $record = Read-Record
        Set-Field $record 'version' $version
        Set-Field $record 'tag' $tag
        Set-Field $record 'studio' $true
        Save-Record $record

        $desktop = if ($env:SHADE_DESKTOP_DIR) { New-Item -ItemType Directory -Force -Path $env:SHADE_DESKTOP_DIR | Out-Null; $env:SHADE_DESKTOP_DIR } else { [Environment]::GetFolderPath('Desktop') }
        $programs = if ($env:SHADE_MENU_DIR) { New-Item -ItemType Directory -Force -Path $env:SHADE_MENU_DIR | Out-Null; $env:SHADE_MENU_DIR } else { [Environment]::GetFolderPath('Programs') }
        $shell = New-Object -ComObject WScript.Shell
        foreach ($folder in @($desktop, $programs)) {
            $link = $shell.CreateShortcut((Join-Path $folder 'Shade Studio.lnk'))
            $link.TargetPath = $studioExe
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
    }

    $sarFailed = $false
    if ($installSar) {
        $record = Read-Record
        $sarDownload = $release.assets | Where-Object { $_.name -eq $sarAsset } | Select-Object -First 1
        if (-not $sarDownload) {
            if (Test-Path $sarExe) {
                Write-Host "The $tag release has no shade-sar download, so the installed shade-sar was kept."
            } else {
                Write-Warning "The $tag release has no shade-sar download, so shade-sar was not installed."
                $sarFailed = $true
            }
        } elseif ((Test-Path $sarExe) -and "$($record.sar_version)" -eq $version) {
            Write-Host "shade-sar $version is already installed."
        } else {
            $sarWork = Join-Path ([IO.Path]::GetTempPath()) ('shade-sar-' + [guid]::NewGuid())
            New-Item -ItemType Directory -Force -Path $sarWork | Out-Null
            try {
                $sums = $release.assets | Where-Object { $_.name -eq 'SHA256SUMS' } | Select-Object -First 1
                if (-not $sums) {
                    throw "The $tag release has no SHA256SUMS, so shade-sar can't be checked."
                }
                Write-Host "Downloading shade-sar $version..."
                $sumsFile = Join-Path $sarWork 'SHA256SUMS'
                $download = Join-Path $sarWork 'shade-sar.exe'
                Invoke-WebRequest $sums.browser_download_url -OutFile $sumsFile -UseBasicParsing
                Invoke-WebRequest $sarDownload.browser_download_url -OutFile $download -UseBasicParsing
                $expected = $null
                foreach ($line in (Get-Content $sumsFile)) {
                    $parts = $line.Trim() -split '\s+', 2
                    if ($parts.Count -eq 2 -and $parts[1].TrimStart('*') -eq $sarAsset) {
                        $expected = $parts[0].ToLowerInvariant()
                    }
                }
                $actual = (Get-FileHash $download -Algorithm SHA256).Hash.ToLowerInvariant()
                if (-not $expected -or $expected -ne $actual) {
                    throw "shade-sar failed its SHA-256 check ($actual, expected $expected), so it was not installed."
                }
                $digest = "$($sarDownload.digest)"
                if ($digest -and $digest.ToLowerInvariant() -ne "sha256:$actual") {
                    throw 'SHA256SUMS and GitHub disagree about the checksum of shade-sar, so it was not installed.'
                }
                New-Item -ItemType Directory -Force -Path $cli | Out-Null
                if (Test-Path $sarExe) {
                    $trash = Join-Path $root '.trash'
                    New-Item -ItemType Directory -Force -Path $trash | Out-Null
                    Move-Item $sarExe (Join-Path $trash ('shade-sar-' + [guid]::NewGuid() + '.exe.old')) -Force
                }
                Move-Item $download $sarExe -Force
                Set-Field $record 'sar' $true
                Set-Field $record 'sar_version' $version
                if (-not (Test-Path $studioExe)) {
                    Set-Field $record 'studio' $false
                }
                Save-Record $record
                Write-Host "shade-sar $version is installed in $sarExe."
            } catch {
                Write-Warning "$_"
                $sarFailed = $true
            } finally {
                Remove-Item $sarWork -Recurse -Force -ErrorAction SilentlyContinue
            }
        }
        if (Test-Path $sarExe) {
            try {
                Add-UserPath $cli
            } catch {
                Write-Warning "Could not add $cli to your user PATH ($_). Add it yourself, or run $sarExe directly."
            }
        }
        if ($sarFailed) {
            Write-Warning 'shade-sar was not installed. Rerun this with $env:SHADE_INSTALL_SAR = "1" to try again.'
        }
    }

    $rustFailed = $false
    if ($installRust -and $rustState -eq 'ready') {
        Write-Host 'Rust is already installed.'
    } elseif ($installRust -and $rustState -eq 'target') {
        $rustup = Find-RustTool 'rustup'
        if ($rustup) {
            Write-Host "Adding the $gnu target..."
            & $rustup target add $gnu
            if ($LASTEXITCODE -ne 0) { $rustFailed = $true }
        } else {
            Write-Warning "Your Rust has no $gnu target and isn't managed by rustup. Install Rust with rustup (https://rustup.rs) or add that target to it."
            $rustFailed = $true
        }
    } elseif ($installRust) {
        $rustWork = Join-Path ([IO.Path]::GetTempPath()) ('shade-rustup-' + [guid]::NewGuid())
        New-Item -ItemType Directory -Force -Path $rustWork | Out-Null
        $fresh = -not (Test-Path $cargoHome) -and -not (Test-Path $rustupHome)
        try {
            $init = Join-Path $rustWork 'rustup-init.exe'
            $url = "$rustupDist/$gnu/rustup-init.exe"
            Write-Host 'Downloading rustup-init...'
            Invoke-WebRequest "$url.sha256" -OutFile "$init.sha256" -UseBasicParsing
            Invoke-WebRequest $url -OutFile $init -UseBasicParsing
            $expected = ((Get-Content "$init.sha256" -Raw).Trim() -split '\s+')[0].ToLowerInvariant()
            $actual = (Get-FileHash $init -Algorithm SHA256).Hash.ToLowerInvariant()
            if (-not $expected -or $expected -ne $actual) {
                throw "rustup-init.exe failed its SHA-256 check ($actual, expected $expected), so it was not run."
            }
            $arguments = @('-y', '--default-host', $gnu, '--profile', 'minimal', '--default-toolchain', 'stable')
            if (-not $fresh) {
                $arguments += '--no-modify-path'
            }
            Write-Host 'Installing Rust with rustup...'
            $env:RUSTUP_INIT_SKIP_PATH_CHECK = 'yes'
            & $init @arguments
            $code = $LASTEXITCODE
            Remove-Item Env:RUSTUP_INIT_SKIP_PATH_CHECK -ErrorAction SilentlyContinue
            if ($code -ne 0) {
                throw "rustup-init failed (exit code $code)."
            }
            if ($fresh) {
                try {
                    New-Item -ItemType Directory -Force -Path $config | Out-Null
                    $rustRecord = [ordered]@{ cargo_home = $cargoHome; rustup_home = $rustupHome; installed_at = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds() }
                    [IO.File]::WriteAllText((Join-Path $config 'rust.json'), ($rustRecord | ConvertTo-Json), $utf8)
                } catch {
                }
                Write-Host 'Open a new terminal to use cargo there; Shade Studio finds it either way.'
            } else {
                Write-Host "$cargoHome\bin was not added to PATH because $cargoHome already existed. Shade Studio finds cargo there."
            }
        } catch {
            Write-Warning "$_"
            if ($fresh) {
                $rustup = Join-Path $cargoHome 'bin\rustup.exe'
                if (Test-Path $rustup) {
                    & {
                        $ErrorActionPreference = 'Continue'
                        & $rustup self uninstall -y *> $null
                    }
                }
                Remove-Item $cargoHome, $rustupHome -Recurse -Force -ErrorAction SilentlyContinue
            }
            $rustFailed = $true
        } finally {
            Remove-Item $rustWork -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
    if ($rustFailed) {
        Write-Warning 'Rust was not set up. Shade Studio needs it to compile games: install it from https://rustup.rs or rerun this with $env:SHADE_INSTALL_RUST = "1".'
    } elseif (-not $installRust -and $rustState -ne 'ready' -and $installStudio) {
        Write-Host 'Rust (cargo) is not set up. Shade Studio needs it to compile games: install it from https://rustup.rs or rerun this with $env:SHADE_INSTALL_RUST = "1".'
    }

    if ($installStudio) {
        $mingw = Get-Command gcc, x86_64-w64-mingw32-gcc -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if (-not $mingw -and -not (Test-Path 'C:\msys64\mingw64\bin\gcc.exe')) {
            Write-Host ''
            Write-Host "Compiling Windows games also needs MinGW-w64 (gcc and g++), which the $gnu Rust toolchain uses:"
            Write-Host '  1. Install MSYS2 from https://www.msys2.org'
            Write-Host '  2. In the "MSYS2 MINGW64" shell, run: pacman -S --needed mingw-w64-x86_64-gcc'
            Write-Host '  3. Add C:\msys64\mingw64\bin to your PATH (Shade Studio also finds it there on its own).'
        }
        Write-Host 'Open Shade Studio from the Start menu or your desktop.'
    }
}
