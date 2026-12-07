$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$out = "$PSScriptRoot\out"
New-Item -ItemType Directory -Force $out | Out-Null
Push-Location $root
cargo build --release
Pop-Location
$setup = "$out\SoundCloud_${version}_x64-setup.exe"
$nsis = Join-Path $env:LOCALAPPDATA 'tauri\NSIS-3.13\makensis.exe'
& $nsis "/DOUTFILE=$setup" "/DBINARY=$root\target\release\soundcloud.exe" "/DVERSION=$version" "$PSScriptRoot\installer.nsi"
npx --yes @tauri-apps/cli@2.13.0 signer sign --app-version $version $setup
$signature = (Get-Content "$setup.sig" -Raw).Trim()
$name = Split-Path $setup -Leaf
$feed = [ordered]@{
  version = $version
  notes = "SoundCloud $version"
  pub_date = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
  platforms = [ordered]@{
    'windows-x86_64' = [ordered]@{
      signature = $signature
      url = "https://github.com/aowshie/soundcloud-awe/releases/download/v$version/$name"
    }
    'windows-x86_64-nsis' = [ordered]@{
      signature = $signature
      url = "https://github.com/aowshie/soundcloud-awe/releases/download/v$version/$name"
    }
  }
}
[IO.File]::WriteAllText("$out\latest.json", ($feed | ConvertTo-Json -Depth 5), (New-Object System.Text.UTF8Encoding $false))
Write-Host "Ready: $setup and latest.json in $out"
