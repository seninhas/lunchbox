# Checks a Gemini API key directly against Google: lists the text models it can use and
# sends a one-line test prompt to each model given. The key is read without echo and never printed.
param([string[]]$Models = @("gemini-4-neon"))
$ErrorActionPreference = "Stop"

$Secure = Read-Host "Paste your Gemini API key (input hidden)" -AsSecureString
$Key = [System.Net.NetworkCredential]::new("", $Secure).Password
if (-not $Key) { Write-Error "No key entered."; exit 1 }
$Headers = @{ "x-goog-api-key" = $Key }
$Base = "https://generativelanguage.googleapis.com/v1beta"

function Show-ApiError($Err) {
    $Body = $Err.ErrorDetails.Message
    try { $J = $Body | ConvertFrom-Json; "  HTTP $($J.error.code) $($J.error.status): $($J.error.message)" }
    catch { "  $($Err.Exception.Message)" }
}

Write-Host "`n== Text models this key can call ==" -ForegroundColor Cyan
try {
    $List = Invoke-RestMethod -Uri "$Base/models?pageSize=200" -Headers $Headers
    $Text = $List.models | Where-Object {
        $_.supportedGenerationMethods -contains "generateContent" -and $_.name -notmatch "tts|image|embedding|audio|live"
    } | ForEach-Object { $_.name -replace '^models/', '' }
    $Text | Sort-Object | ForEach-Object { "  $_" }
} catch { Write-Host "Listing models failed:"; Show-ApiError $_; exit 1 }

$Body = @{ contents = @(@{ parts = @(@{ text = "Reply with exactly: key works" }) }) } | ConvertTo-Json -Depth 5
foreach ($M in $Models) {
    Write-Host "`n== Test prompt to $M ==" -ForegroundColor Cyan
    try {
        $R = Invoke-RestMethod -Method Post -Uri "$Base/models/${M}:generateContent" -Headers $Headers -ContentType "application/json" -Body $Body
        "  OK: " + $R.candidates[0].content.parts[0].text.Trim()
    } catch { Show-ApiError $_ }
}
$Key = $null
