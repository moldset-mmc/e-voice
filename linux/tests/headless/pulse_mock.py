#!/usr/bin/python3
"""Test pactl and parec commands. Reads a WAV fixture, never an audio device."""
import fcntl
import os
from pathlib import Path
import struct
import sys
import termios
import time
import wave


def drain():
    # FIONREAD is the queued byte count for either end of a Linux pipe.
    while struct.unpack("i", fcntl.ioctl(1, termios.FIONREAD, bytes(4)))[0]:
        time.sleep(0.002)


def feed():
    device = os.environ["EV_DEVICE"]
    args = [s for s in sys.argv if s.startswith("--device=")]
    assert args == (["--device=" + device] if device else [])
    assert {"--raw", "--format=s16le", "--channels=1", "--rate=16000"}.issubset(sys.argv)
    with wave.open(os.environ["EV_WAV"], "rb") as wav:
        assert (wav.getsampwidth(), wav.getframerate(), wav.getnchannels()) == (2, 16000, 1)
        data = wav.readframes(wav.getnframes())

    # One split PCM16 sample, then odd-sized chunks shorter than PIPE_BUF.
    # Do not request a normal stop until the consumer has read the final byte.
    written = os.write(1, data[:1])
    assert written == 1
    drain()
    for i in range(1, len(data), 2051):
        chunk = data[i:i + 2051]
        written = os.write(1, chunk)
        assert written == len(chunk)
    drain()
    Path(os.environ["EV_READY"]).touch()
    time.sleep(6)  # The actual recording code must stop this subprocess.


if __name__ == "__main__":
    command = Path(sys.argv[0]).name
    if command == "pactl":
        assert sys.argv[1:] == ["list", "sources"]
        print("Source #1\n Name: out.monitor\n Description: speaker\n Monitor of Sink: 5")
        print("Source #2\n Name: mic.test-usb\n Description: Mic тестовый\n Monitor of Sink: n/a")
    elif command == "parec":
        feed()
    else:
        raise SystemExit("Use check_capture.py")
