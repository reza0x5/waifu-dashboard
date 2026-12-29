# Installs Whisper (listening) into .\tts (about 500 MB). Needs uv and curl.exe.
# Run: powershell -ExecutionPolicy Bypass -File setup-voice.ps1
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

# Native programs do not stop the script on failure by themselves.
function Check { if ($LASTEXITCODE -ne 0) { throw "Gagal (exit $LASTEXITCODE)" } }

if (-not (Get-Command uv -ErrorAction SilentlyContinue)) { throw 'uv tidak ditemukan. Pasang dulu: winget install astral-sh.uv, lalu buka PowerShell baru.' }
if (-not (Get-Command curl.exe -ErrorAction SilentlyContinue)) { throw 'curl.exe tidak ditemukan (bawaan Windows 10 1803 ke atas).' }

New-Item -ItemType Directory -Force tts\whisper | Out-Null
uv venv --clear --python 3.12 tts\venv; Check
uv pip install --python tts\venv\Scripts\python.exe faster-whisper==1.2.1 av==16.1.0; Check
foreach ($f in 'config.json', 'tokenizer.json', 'vocabulary.txt', 'model.bin') {
    curl.exe -fL --retry 5 -C - -o "tts\whisper\$f" "https://huggingface.co/Systran/faster-whisper-small/resolve/main/$f"; Check
}
