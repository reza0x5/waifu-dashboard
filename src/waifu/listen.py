"""Transcribes the recording on stdin (any format the browser records) to text on stdout."""
import io, sys
from faster_whisper import WhisperModel

model = WhisperModel("tts/whisper", device="cpu", compute_type="int8", cpu_threads=6, local_files_only=True)
# vad_filter drops silence, which Whisper otherwise turns into made-up sentences
parts, _ = model.transcribe(io.BytesIO(sys.stdin.buffer.read()), language="id", beam_size=3, vad_filter=True)
print(" ".join(p.text.strip() for p in parts))
