$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$exe = Join-Path $repo 'target\debug\hryuk.exe'
if (-not (Test-Path -LiteralPath $exe)) { throw "Build the CLI first: cargo build -p hryuk" }
$project = Join-Path $env:TEMP ("hryuk-extension-smoke-" + [guid]::NewGuid().ToString('N'))

try {
    & $exe init $project
    if ($LASTEXITCODE -ne 0) { throw 'hryuk init failed' }

    $source = Join-Path $project 'src\main.hryk'
    Set-Content -LiteralPath $source -Encoding utf8 -Value @('ЧЕЛ имя = "Вася"', 'КРИК "Привет, " + имя')

    & $exe check $source
    if ($LASTEXITCODE -ne 0) { throw 'hryuk check failed' }
    & $exe run $source
    if ($LASTEXITCODE -ne 0) { throw 'hryuk run failed' }
    & $exe compile $source
    if ($LASTEXITCODE -ne 0) { throw 'hryuk compile failed' }

    $aliasSource = Join-Path $project 'src\alias.hry'
    Set-Content -LiteralPath $aliasSource -Encoding utf8 -Value @('ЧЕЛ имя = "ХРЮК"', 'КРИК имя')
    & $exe check $aliasSource
    if ($LASTEXITCODE -ne 0) { throw 'hryuk check rejected .hry alias' }
    & $exe run $aliasSource
    if ($LASTEXITCODE -ne 0) { throw 'hryuk run rejected .hry alias' }

    $bytecode = [IO.Path]::ChangeExtension($source, '.hbc')
    if (-not (Test-Path -LiteralPath $bytecode)) { throw 'compile did not create .hbc' }
    & $exe run $bytecode
    if ($LASTEXITCODE -ne 0) { throw 'running .hbc failed' }

    & $exe build $project
    if ($LASTEXITCODE -ne 0) { throw 'hryuk build failed' }
    & $exe run $project
    if ($LASTEXITCODE -ne 0) { throw 'running project failed' }

    $errorSource = Join-Path $project 'src\error.hryk'
    Set-Content -LiteralPath $errorSource -Encoding utf8 -Value 'ПЕРЕПОЛОХ "контрольная ошибка"'
    & $exe run $errorSource
    if ($LASTEXITCODE -eq 0) { throw 'runtime error returned success' }

    Write-Output 'CLI integration checks passed: init, Cyrillic source, check, run, compile, run .hbc, project build/run, runtime error.'
}
finally {
    if (Test-Path -LiteralPath $project) { Remove-Item -LiteralPath $project -Recurse -Force }
}
