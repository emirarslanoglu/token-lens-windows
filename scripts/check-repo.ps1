# Looks for private data before it becomes public: in the tracked files and in
# every commit that is not on GitHub yet. -History checks all commits (CI).
# Personal words of this computer can be listed in private/blocked-words.txt,
# one per line. That file is never published.
param([switch]$History)

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Set-Location (Join-Path $PSScriptRoot '..')
$script:failures = 0

function Write-Failure($message) {
    Write-Host "FAIL  $message"
    $script:failures++
}

function Invoke-Git {
    $output = & git -c core.quotepath=off @args
    if ($LASTEXITCODE -ne 0) { throw "git $args failed" }
    $output
}

$patterns = [ordered]@{
    'Windows home folder' = '[A-Za-z]:[\\/]+Users[\\/]+(?!(you|example|public|runneradmin)\b)[\w.-]+'
    'macOS home folder'   = '(?<![\w.])/Users/(?!(you|example)\b)[\w.-]+'
    'API key or token'    = '\b(sk-[A-Za-z0-9_-]{20,}|gh[a-z]_[A-Za-z0-9]{20,}|github_pat_\w{20,}|AKIA[A-Z0-9]{16}|AIza[\w-]{30,}|eyJ[\w-]{20,}\.[\w-]{20,})'
    'private key'         = '-----BEGIN [A-Z ]*PRIVATE KEY'
}
$email = '[\w.+-]+@[\w-]+(\.[\w-]+)*\.[A-Za-z]{2,}'
$allowedEmail = '(@users\.noreply\.github\.com|^noreply@(github|anthropic)\.com|@example\.(com|org))$'

$words = @()
if (Test-Path 'private/blocked-words.txt') {
    $words = @(Get-Content 'private/blocked-words.txt' -Encoding UTF8 |
        ForEach-Object { $_.Trim() } | Where-Object { $_ -and -not $_.StartsWith('#') })
}

# Names the kind of finding and its place, never the value: CI logs are public.
function Test-Line($line, $place) {
    foreach ($name in $patterns.Keys) {
        if ($line -match $patterns[$name]) { Write-Failure "$name in $place" }
    }
    foreach ($match in [regex]::Matches($line, $email)) {
        if ($match.Value -notmatch $allowedEmail) { Write-Failure "email address in $place" }
    }
    foreach ($word in $words) {
        if ($line.IndexOf($word, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            Write-Failure "blocked word in $place"
        }
    }
}

function Test-Path-Allowed($path, $place) {
    if ($path -match '^private/|\.(jsonl|zst|sqlite\w*|db|pfx|snk)$|(^|/)\.env') {
        Write-Failure "file that must stay private in ${place}: $path"
    }
}

# 1. Tracked files
foreach ($file in @(Invoke-Git ls-files)) {
    Test-Path-Allowed $file 'the index'
    if (-not (Test-Path -LiteralPath $file)) { continue }
    if ((Get-Item -LiteralPath $file -Force).Length -gt 1MB) { Write-Failure "larger than 1 MB: $file" }
    if ($file -match '\.(png|ico|jpg)$') { continue }
    $number = 0
    foreach ($line in [IO.File]::ReadAllLines((Join-Path $PWD $file))) {
        $number++
        Test-Line $line "${file}:$number"
    }
}

# 2. Commits: authors, messages, file names and every added line
$range = @('--all')
if (-not $History) { $range = @('HEAD', '--branches', '--tags', '--not', '--remotes') }
& git rev-parse -q --verify HEAD *> $null
if ($LASTEXITCODE -eq 0) {
    $commits = @(Invoke-Git rev-list @range)
    foreach ($commit in $commits) {
        $short = $commit.Substring(0, 7)
        foreach ($line in @(Invoke-Git show -s '--format=%an <%ae>%n%cn <%ce>%n%B' $commit)) {
            Test-Line $line "the message or author of $short"
        }
        foreach ($path in @(Invoke-Git show -m '--format=' --name-only $commit)) {
            if ($path) { Test-Path-Allowed $path $short }
        }
        foreach ($line in @(Invoke-Git show -m '--format=' --unified=0 --no-color $commit)) {
            if ($line.StartsWith('+') -and -not $line.StartsWith('+++')) { Test-Line $line.Substring(1) "a line added in $short" }
        }
    }
    Write-Host "Checked $($commits.Count) commits."
}

if ($script:failures) {
    Write-Host "$script:failures problem(s). Nothing should be pushed."
    exit 1
}
Write-Host 'No private data found.'
exit 0
