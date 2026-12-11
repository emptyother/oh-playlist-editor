// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

// Never loaded. Lists QML modules that are only loaded by name at runtime
// (the desktop QQC2 style, components created with Qt.createComponent()), so
// that linuxdeploy-plugin-qt's qmlimportscanner bundles them in the AppImage.

import QtQuick
import org.kde.desktop
import org.kde.config
import org.kde.kirigamiaddons.formcard
import org.kde.kirigamiaddons.settings.private
import org.kde.kirigamiaddons.statefulapp.private

Item {}
