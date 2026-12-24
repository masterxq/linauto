#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Fetches the voices of linauto-speech, which are not part of the source tree:
#   <out>/<language>/voice.onnx, voice.onnx.json   voice in the format of Piper
#   <out>/<language>/MODEL_CARD                    origin and license, by its authors
#
# usage: build-voices.sh <out> <download dir>
# The files come from a fixed revision and are checked against their SHA-256;
# files already in the download directory are reused.
#
# Only voices whose whole training chain is free may be used here, see the
# "Training" section of the MODEL_CARD and
# https://github.com/OHF-Voice/piper1-gpl/blob/main/docs/COMMERCIAL_USE.md:
# older files of the same names were trained from recordings that are not.

set -eu
[ $# = 2 ] || { echo "usage: $0 <out> <download dir>" >&2; exit 2; }
OUT=$1
DL=$2
VOICES=https://huggingface.co/rhasspy/piper-voices/resolve/97f2183611472245675bc257b5849a85ad0e853e

fetch() { # fetch <path> <sha256> <target>
	f=$DL/$(basename "$1")
	if ! echo "$2  $f" | sha256sum -c --status 2>/dev/null; then
		mkdir -p "$DL"
		curl -fsSL --retry 3 -o "$f.part" "$VOICES/$1"
		mv "$f.part" "$f"
		echo "$2  $f" | sha256sum -c --status || { echo "checksum mismatch: $VOICES/$1" >&2; exit 1; }
	fi
	mkdir -p "$(dirname "$OUT/$3")"
	cp "$f" "$OUT/$3"
}

voice() { # voice <language> <directory> <name> <sha256 of .onnx> <of .onnx.json> <of MODEL_CARD>
	fetch "$2/$3.onnx" "$4" "$1/voice.onnx"
	fetch "$2/$3.onnx.json" "$5" "$1/voice.onnx.json"
	# The name in the download directory has to tell the voices apart.
	mkdir -p "$DL/$3"
	(DL=$DL/$3; fetch "$2/MODEL_CARD" "$6" "$1/MODEL_CARD")
}

voice de de/de_DE/thorsten/medium de_DE-thorsten-medium \
	fd270eb3d1ebf91d763f8a0f949b1b1bebdfefaea18c3aaf8577dd34536e064f \
	e5bb7410dcbbcc0be6f4544f6bc66612b315ab5cb3099ec44bb46d860bc7cca9 \
	c638118fb06eb07d59e60270097c250cf2de81a037320a8a6306fec652ad13b0
voice en en/en_US/joe/medium en_US-joe-medium \
	abf4b998e34045cbd00eaf050de2de620f81ded6eb8b85a24b022a1c2b3f08d2 \
	9b91a652090ffa8a49e36569afa9acc8ead2b3a22a950e8e6ca11914f3e85d56 \
	4b319248135916e8f5433ce7a9fe5271026b05cb598bab05807b22cb17fd129b
