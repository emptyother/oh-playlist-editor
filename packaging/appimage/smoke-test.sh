#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Starts the AppImage without a display (Qt's "offscreen" platform) and checks
# that it keeps running and reports no errors. This catches missing
# libraries, QML modules and plugins, which otherwise only show up when a user
# starts the AppImage.
#
# Usage: packaging/appimage/smoke-test.sh path/to/Plaister-*.AppImage

set -euo pipefail

APPIMAGE=$(realpath "$1")
RUN_SECONDS=15
LOG=$(mktemp)
RUNTIME_DIR=$(mktemp -d)
trap 'rm -rf "$LOG" "$RUNTIME_DIR"' EXIT

# The AppImage gets a bare environment, like a CI container's: no session
# bus, display or desktop variables, so a local run tests what CI tests.
# APPIMAGE_EXTRACT_AND_RUN: containers have no FUSE. LANG: CI containers
# default to the C locale, which Qt warns about.
status=0
env -i \
    PATH="$PATH" \
    HOME="$HOME" \
    APPIMAGE_EXTRACT_AND_RUN=1 \
    QT_QPA_PLATFORM=offscreen \
    LANG=C.UTF-8 \
    XDG_RUNTIME_DIR="$RUNTIME_DIR" \
    timeout --kill-after=5 "$RUN_SECONDS" "$APPIMAGE" >"$LOG" 2>&1 || status=$?

echo "---- AppImage output ----"
cat "$LOG"
echo "-------------------------"

# 124: still running when the timeout stopped it, which is what we want.
if [[ $status -ne 124 ]]; then
    echo "error: the AppImage exited after less than ${RUN_SECONDS} s (status $status)" >&2
    exit 1
fi
if grep -iqE 'error|fail|not installed|cannot|could not|unable to' "$LOG"; then
    echo "error: the AppImage reported problems (see output above)" >&2
    exit 1
fi
echo "OK: the AppImage ran for ${RUN_SECONDS} s without errors."
