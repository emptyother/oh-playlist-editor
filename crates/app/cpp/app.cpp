// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

#include "app.h"

App::App(QObject *parent)
    : AbstractKirigamiApplication(parent)
{
    setupActions();
}

void App::setupActions()
{
    // Standard actions: About, Quit, Configure Keyboard Shortcuts, Command Bar.
    AbstractKirigamiApplication::setupActions();

    // Application actions (New, Open, Save, ...) are added here in M2.

    // Apply the user's configured shortcuts to everything set up above.
    readSettings();
}
