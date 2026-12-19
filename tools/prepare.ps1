$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot\.."
New-Item .local -ItemType Directory -Force | Out-Null
if (!(Test-Path .local\flow.zip)) {
    Invoke-WebRequest 'https://github.com/Flowseal/zapret-discord-youtube/releases/download/2.0.0/zapret-discord-youtube-2.0.0.zip' -OutFile .local\flow.zip -UseBasicParsing
}
if ((Get-FileHash .local\flow.zip).Hash -ne 'd684dd566ff286a4c4fc5615e06455058859f01e98142e2853468a9509ac3d70') {
    throw 'Unexpected Flowseal 2.0.0 SHA-256'
}
function Get-VerifiedAsset($Name, $Url, $Sha256) {
    $file = Join-Path .local $Name
    if (!(Test-Path -LiteralPath $file)) {
        Invoke-WebRequest $Url -OutFile $file -UseBasicParsing
    }
    if ((Get-FileHash -LiteralPath $file).Hash -ne $Sha256) {
        throw "Unexpected SHA-256 for $Name"
    }
}
Get-VerifiedAsset Xray-core.zip 'https://github.com/XTLS/Xray-core/releases/download/v26.11.9/Xray-windows-64.zip' '1262522266337b824f07beb8e1375786b437683b3890105469088f8e17e0a69d'
Get-VerifiedAsset mihomo.zip 'https://github.com/MetaCubeX/mihomo/releases/download/v1.19.35/mihomo-windows-amd64-v1-v1.19.35.zip' '41c6bb95874d4975a4438e7afbebbb148cfc3167bf81d421a7243ceb9a338962'
Get-VerifiedAsset mihomo-license.txt 'https://raw.githubusercontent.com/MetaCubeX/mihomo/v1.19.35/LICENSE' '3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986'
Get-VerifiedAsset flow-route.zip 'https://codeload.github.com/Flowseal/zapret-discord-youtube/zip/25e5ea9d7ac0938bbfbce8e13537cb15f14d227e' 'd78cf31e08256e69fa30f0977defabe3fbabbfc51dd3f6ec24baa9bb5f9e75a4'
