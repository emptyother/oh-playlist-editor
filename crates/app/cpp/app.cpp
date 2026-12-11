// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

#include "app.h"

#include <QAction>
#include <QIcon>

#include <KLocalizedString>
#include <KStandardActions>

using namespace Qt::StringLiterals;

App::App(QObject *parent)
    : AbstractKirigamiApplication(parent)
{
    setupActions();
}

void App::setupActions()
{
    // Standard actions: About, Quit, Configure Keyboard Shortcuts, Command Bar.
    AbstractKirigamiApplication::setupActions();

    // The actions only carry text, icon and shortcut; QML connects to their
    // triggered() signal and does the work. Standard actions get KDE's usual
    // names, texts, icons and (user-configurable) shortcuts.
    auto collection = mainCollection();

    // The built-in Quit calls QCoreApplication::exit(), which skips the
    // window's close handling and with it the "Save changes?" prompt.
    // Replace it with one that QML handles by closing the window.
    if (auto builtInQuit = collection->action(KStandardActions::name(KStandardActions::Quit))) {
        collection->removeAction(builtInQuit);
    }

    const auto standard = [this, collection](KStandardActions::StandardAction id) {
        collection->addAction(id, KStandardActions::name(id), this, [] { });
    };
    standard(KStandardActions::Quit);
    standard(KStandardActions::New);
    standard(KStandardActions::Open);
    standard(KStandardActions::Save);
    standard(KStandardActions::SaveAs);
    standard(KStandardActions::Undo);
    standard(KStandardActions::Redo);
    standard(KStandardActions::SelectAll);
    standard(KStandardActions::Find);
    // Opens the preferences page (Main.qml); not AbstractKirigamiApplication's
    // configurationView, which is only looked at when the actions are set up.
    standard(KStandardActions::Preferences);

    const auto custom = [collection](const QString &name, const QString &text, const QString &icon, const QKeySequence &shortcut) {
        auto action = collection->addAction(name, new QAction(QIcon::fromTheme(icon), text, collection));
        if (!shortcut.isEmpty()) {
            KirigamiActionCollection::setDefaultShortcut(action, shortcut);
        }
    };
    custom(u"edit_add_files"_s, i18nc("@action", "Add Files…"), u"list-add"_s, {});
    custom(u"edit_add_folder"_s, i18nc("@action", "Add Folder…"), u"folder-add"_s, {});
    custom(u"edit_remove_tracks"_s, i18nc("@action", "Remove"), u"list-remove"_s, QKeySequence(Qt::Key_Delete));
    custom(u"edit_move_up"_s, i18nc("@action", "Move Up"), u"go-up"_s, QKeySequence(Qt::ALT | Qt::Key_Up));
    custom(u"edit_move_down"_s, i18nc("@action", "Move Down"), u"go-down"_s, QKeySequence(Qt::ALT | Qt::Key_Down));
    custom(u"edit_refresh_metadata"_s, i18nc("@action", "Refresh Metadata from File"), u"tag"_s, {});
    custom(u"edit_locate"_s, i18nc("@action", "Locate File…"), u"document-open-folder"_s, {});
    custom(u"edit_find_missing"_s, i18nc("@action", "Find Missing Files…"), u"system-search"_s, {});
    custom(u"edit_make_relative"_s, i18nc("@action", "Make Path Relative"), {}, {});
    custom(u"edit_make_absolute"_s, i18nc("@action", "Make Path Absolute"), {}, {});
    custom(u"view_check_files"_s, i18nc("@action", "Check Files Again"), u"view-refresh"_s, QKeySequence(Qt::Key_F5));

    // Apply the user's configured shortcuts to everything set up above.
    readSettings();
}
