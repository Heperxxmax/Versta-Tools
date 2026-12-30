& {
    try {
        Import-Module PSReadLine -ErrorAction Stop
        $readLineOptions = Get-Command Set-PSReadLineOption -ErrorAction Stop
        $tokenColors = @{
            Command   = 'DarkCyan'
            Parameter = 'DarkBlue'
            String    = 'DarkGreen'
            Variable  = 'DarkMagenta'
            Number    = 'DarkYellow'
            Operator  = 'Gray'
            Keyword   = 'DarkBlue'
            Comment   = 'DarkGray'
        }

        if ($readLineOptions.Parameters.ContainsKey('Colors')) {
            $tokenColors['Error'] = 'DarkRed'
            Set-PSReadLineOption -Colors $tokenColors -ErrorAction Stop
        } elseif ($readLineOptions.Parameters.ContainsKey('TokenKind')) {
            foreach ($token in $tokenColors.GetEnumerator()) {
                Set-PSReadLineOption -TokenKind $token.Key -ForegroundColor $token.Value -ErrorAction Stop
            }
        }
    } catch {
        Write-Verbose "Versta could not configure syntax highlighting: $_"
    }

    $verstaTemplate = @'
    $application = Get-Command '__VERSTA_PROGRAM__' -CommandType Application -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if (!$application) {
        Write-Error '__VERSTA_PROGRAM__ was not found on PATH.'
        $global:LASTEXITCODE = 127
        return
    }

    if ($MyInvocation.ExpectingInput) {
        $input | & $application.Source @args
    } elseif ($args.Count -eq 0) {
        & $application.Source
    } else {
        & $env:VERSTA_TERMINAL_HELPER run $application.Source @args
    }
'@

    foreach ($verstaProgram in @('python', 'python3', 'py', 'node', 'go', 'cargo')) {
        $existing = Get-Command $verstaProgram -ErrorAction SilentlyContinue | Select-Object -First 1
        if (!$existing -or $existing.CommandType -eq 'Application') {
            $verstaFunction = [ScriptBlock]::Create($verstaTemplate.Replace('__VERSTA_PROGRAM__', $verstaProgram))
            Set-Item -Path "Function:\global:$verstaProgram" -Value $verstaFunction
        }
    }
}
