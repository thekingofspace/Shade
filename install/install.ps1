& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'

    $repo = 'thekingofspace/Shade'
    $root = Join-Path $env:LOCALAPPDATA 'Shade'
    $bin = Join-Path $root 'bin'
    $source = Join-Path $root 'source'
    $versionFile = Join-Path $root 'version'
    $gnu = 'x86_64-pc-windows-gnu'
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }
    $rustupDist = if ($env:SHADE_RUSTUP_DIST) { $env:SHADE_RUSTUP_DIST.TrimEnd('/') } else { 'https://static.rust-lang.org/rustup/dist' }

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

    $installRust = $null
    switch -Regex ("$env:SHADE_INSTALL_RUST") {
        '^(1|y|yes|true|on)$' { $installRust = $true }
        '^(0|n|no|false|off)$' { $installRust = $false }
        '^$' { }
        default { throw 'SHADE_INSTALL_RUST must be 1 (install Rust) or 0 (skip it).' }
    }
    $rustState = Get-RustState
    if ($null -eq $installRust) {
        if ($rustState -eq 'ready') {
            $installRust = $false
        } elseif ([Environment]::UserInteractive -and -not [Console]::IsInputRedirected) {
            $question = if ($rustState -eq 'target') { "Shade builds Windows games with the $gnu Rust target, which is missing. Add it with rustup now? [Y/n]" } else { "Shade compiles games with Rust (cargo), which was not found. Install Rust with rustup now (stable, $gnu, minimal profile)? [Y/n]" }
            $answer = Read-Host $question
            $installRust = -not ($answer -match '^\s*n')
        } else {
            Write-Host 'Rust (cargo) is not set up for Shade, so it will be installed with rustup. Set SHADE_INSTALL_RUST=0 to skip it.'
            $installRust = $true
        }
    }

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
    } elseif (-not $installRust -and $rustState -ne 'ready') {
        Write-Host 'Rust (cargo) is not set up. Shade Studio needs it to compile games: install it from https://rustup.rs or rerun this with $env:SHADE_INSTALL_RUST = "1".'
    }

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
