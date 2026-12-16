#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
# SPDX-License-Identifier: CC0-1.0
#
# Regenerates the test fixtures: one second of silence per audio format, with
# tags, plus a Windows-1252 playlist that cannot be written by hand in a UTF-8
# editor. The output is committed; only rerun this to change the fixtures.
#
# Needs ffmpeg with libmp3lame, libvorbis and libopus.

set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

MUSIC=music
ALBUM="$MUSIC/Æsj Band/Første album"
OTHER="$MUSIC/Other Artist"
rm -rf "$MUSIC"
mkdir -p "$ALBUM" "$OTHER"

# encode OUTPUT CODEC_ARGS... -- METADATA_ARGS...
encode() {
    local output=$1
    shift
    ffmpeg -nostdin -loglevel error -y \
        -f lavfi -i "anullsrc=r=48000:cl=mono" -t 1 \
        -fflags +bitexact -flags:a +bitexact -map_metadata -1 \
        "$@" "$output"
}

encode "$ALBUM/01 - Blå bær.mp3" -c:a libmp3lame -b:a 32k -id3v2_version 4 \
    -metadata artist="Æsj Band" -metadata title="Blå bær" -metadata album="Første album" \
    -metadata album_artist="Æsj Band" -metadata track=1 -metadata disc=1 -metadata date=2024

encode "$ALBUM/02 - Søt ørret.flac" -c:a flac \
    -metadata artist="Æsj Band" -metadata title="Søt ørret" -metadata album="Første album" \
    -metadata album_artist="Æsj Band" -metadata track=2 -metadata disc=1 -metadata date=2024

encode "$OTHER/Single.ogg" -c:a libvorbis -q:a 0 \
    -metadata artist="Other Artist" -metadata title="Single" -metadata date=2019

encode "$OTHER/Space Song.opus" -c:a libopus -b:a 16k \
    -metadata artist="Other Artist" -metadata title="Space Song"

encode "$OTHER/Disc Two.m4a" -c:a aac -b:a 32k \
    -metadata artist="Other Artist" -metadata title="Disc Two" -metadata album="Double" \
    -metadata track=3 -metadata disc=2

# An ID3v2.4 date in day.month.year order (TDRC=18.06.2025), as some
# taggers write it. The rest of the tag must still be read.
encode "$OTHER/Bad Date.mp3" -c:a libmp3lame -b:a 32k -id3v2_version 4 \
    -metadata artist="Other Artist" -metadata title="Bad Date" -metadata album="Broken Tags" \
    -metadata date=18.06.2025

# A plain .m3u in Windows-1252 with CRLF line endings and backslashes, as
# written by old Windows tools.
printf '%s\r\n' \
    '#EXTM3U' \
    '#EXTINF:1,Æsj Band - Blå bær' \
    '..\music\Æsj Band\Første album\01 - Blå bær.mp3' \
    '#EXTINF:1,Æsj Band - Søt ørret' \
    '..\music\Æsj Band\Første album\02 - Søt ørret.flac' |
    iconv -f UTF-8 -t WINDOWS-1252 >playlists/windows-1252.m3u

echo "Fixtures regenerated:"
find "$MUSIC" playlists -type f | sort
