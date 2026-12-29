#!/usr/bin/env bash
# Cek tiap 30 detik: kalau ada perubahan, commit lalu push. Jalankan sendiri, Ctrl+C untuk berhenti.
cd "$(dirname "$0")/.." || exit 1
while true; do
  git add -A
  git diff --cached --quiet || git commit -qm "auto: $(date '+%F %T')"
  # push di luar if commit, supaya push yang gagal dicoba lagi
  git rev-parse -q --verify HEAD >/dev/null && git push -q -u origin HEAD
  sleep 30
done
