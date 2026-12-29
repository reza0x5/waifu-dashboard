#!/bin/sh
# Installs Whisper (listening) into ./tts (about 500 MB). Needs uv and curl.
set -e
cd "$(dirname "$0")"
mkdir -p tts/whisper
uv venv --clear --python 3.12 tts/venv
uv pip install --python tts/venv/bin/python faster-whisper==1.2.1 av==16.1.0
for f in config.json tokenizer.json vocabulary.txt model.bin; do
  curl -fL --retry 5 -C - -o "tts/whisper/$f" "https://huggingface.co/Systran/faster-whisper-small/resolve/main/$f"
done
