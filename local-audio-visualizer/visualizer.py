#!/usr/bin/env python3
"""
Local audio-reactive visualizer for arcobocconotto.

Captures whatever's playing on this VM (PipeWire monitor of the current
default sink), does a cheap 3-band FFT split (bass/mid/treble -> R/G/B),
scales by overall RMS amplitude for brightness, and streams the result to
the arcobocconotto API's live-push endpoint (POST /api/direct), which
applies it to every zone in real time via the audio_push effect.

Requires: pw-record (pipewire-bin), numpy. Starts the audio_push effect on
the controller automatically if it isn't already running.
"""
import hashlib
import hmac
import json
import subprocess
import sys
import time
import urllib.error
import urllib.request

import os
from pathlib import Path
import numpy as np

BASE = os.environ.get("ARCOBOCCONOTTO_URL", "http://127.0.0.1:8000").rstrip("/")
KEY_ID = os.environ.get("ARCOBOCCONOTTO_KEY_ID", "local-cli")

RATE = 44100
CHUNK_SAMPLES = 2048          # ~46ms per chunk at 44100Hz
PUSH_EVERY_N_CHUNKS = 2       # ~10-11 pushes/sec -- gentle on the ARGB hardware
BASS_HZ = (20, 250)
MID_HZ = (250, 2000)
TREBLE_HZ = (2000, 12000)
GAIN = 3.0                    # overall sensitivity


def get_api_secret():
    env_sec = os.environ.get("ARCOBOCCONOTTO_API_SECRET", "").strip()
    if env_sec:
        return env_sec
    secrets_path = Path.home() / ".config" / "arcobocconotto" / "secrets.json"
    if secrets_path.is_file():
        data = json.loads(secrets_path.read_text(encoding="utf-8"))
        entry = (data.get("api_keys") or {}).get(KEY_ID)
        if isinstance(entry, dict) and entry.get("secret"):
            return entry["secret"]
        legacy = (data.get("api_secrets") or {}).get(KEY_ID)
        if legacy:
            return legacy
    raise RuntimeError(
        "No API secret found. Set ARCOBOCCONOTTO_API_SECRET or run the daemon once "
        "to create ~/.config/arcobocconotto/secrets.json."
    )


def call(secret, method, path, body: bytes):
    ts = str(int(time.time()))
    body_hash = hashlib.sha512(body).hexdigest()
    to_sign = f"{ts}\n{method}\n{path}\n{body_hash}".encode()
    sig = hmac.new(secret.encode(), to_sign, hashlib.sha512).hexdigest()
    req = urllib.request.Request(
        BASE + path, data=body, method=method,
        headers={"X-Api-Key-Id": KEY_ID, "X-Timestamp": ts, "X-Signature": sig,
                 "Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=5) as r:
        return r.status, r.read().decode()


def default_monitor():
    sink = subprocess.run(["pactl", "get-default-sink"], capture_output=True,
                           text=True, check=True).stdout.strip()
    return f"{sink}.monitor"


def band_energy(mags, freqs, lo, hi):
    mask = (freqs >= lo) & (freqs < hi)
    if not mask.any():
        return 0.0
    return float(mags[mask].mean())


def main():
    secret = get_api_secret()
    monitor = default_monitor()
    print(f"[visualizer] capturing {monitor} @ {RATE}Hz, chunk={CHUNK_SAMPLES}")

    status, body = call(secret, "POST", "/api/effect/audio_push", b"")
    print(f"[visualizer] audio_push effect: {status} {body}")
    # Fleet() init on the controller sets Direct mode on every device over
    # both SSH tunnels before the effect's listener socket comes up -- give
    # it real time, not just a token pause.
    time.sleep(5)

    proc = subprocess.Popen(
        ["pw-record", "--target", monitor, "--rate", str(RATE),
         "--channels", "1", "--format", "s16", "-"],
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        bufsize=CHUNK_SAMPLES * 2,
    )

    bytes_per_chunk = CHUNK_SAMPLES * 2  # s16 mono
    freqs = np.fft.rfftfreq(CHUNK_SAMPLES, d=1.0 / RATE)
    window = np.hanning(CHUNK_SAMPLES)
    chunk_count = 0
    seq = 0

    try:
        while True:
            raw = proc.stdout.read(bytes_per_chunk)
            if len(raw) < bytes_per_chunk:
                if proc.poll() is not None:
                    print("[visualizer] pw-record exited, stopping")
                    break
                continue

            samples = np.frombuffer(raw, dtype=np.int16).astype(np.float32) / 32768.0
            rms = float(np.sqrt(np.mean(samples**2)))

            chunk_count += 1
            if chunk_count % PUSH_EVERY_N_CHUNKS != 0:
                continue

            spectrum = np.abs(np.fft.rfft(samples * window))
            bass = band_energy(spectrum, freqs, *BASS_HZ)
            mid = band_energy(spectrum, freqs, *MID_HZ)
            treble = band_energy(spectrum, freqs, *TREBLE_HZ)

            peak = max(bass, mid, treble, 1e-6)
            brightness = min(1.0, rms * GAIN)

            r = int(min(255, (bass / peak) * 255 * brightness))
            g = int(min(255, (mid / peak) * 255 * brightness))
            b = int(min(255, (treble / peak) * 255 * brightness))
            color = f"{r:02X}{g:02X}{b:02X}"

            seq += 1
            try:
                # "seq" keeps every push's signed body unique even when the
                # color repeats (e.g. silence) -- otherwise identical bodies
                # in the same second look like a replay and get rejected.
                call(secret, "POST", "/api/direct",
                     json.dumps({"color": color, "seq": seq}).encode())
            except urllib.error.URLError as e:
                print(f"[visualizer] push failed: {e}", file=sys.stderr)

    except KeyboardInterrupt:
        pass
    finally:
        proc.terminate()
        print("[visualizer] stopped capture (lights hold last color -- `rgbctl stop` to release)")


if __name__ == "__main__":
    main()
