// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <AbstractKirigamiApplication>

/// Holds the application's actions (QAction) with their configurable
/// shortcuts, and the standard ones from Kirigami Addons (About, Quit,
/// Configure Keyboard Shortcuts, Command Bar).
///
/// This is part of the thin C++ shim: Kirigami Addons only offers this as a
/// C++ class to subclass. Keep logic out of here; actions call into the Rust
/// QObjects from QML.
class App : public AbstractKirigamiApplication
{
    Q_OBJECT

public:
    explicit App(QObject *parent = nullptr);

protected:
    void setupActions() override;
};
