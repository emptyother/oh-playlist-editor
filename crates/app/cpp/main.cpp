// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

#include <QApplication>
#include <QCommandLineParser>
#include <QDir>
#include <QIcon>
#include <QQmlApplicationEngine>
#include <QUrl>

#include <KAboutData>
#include <KLocalizedQmlContext>
#include <KLocalizedString>
#include <KirigamiAppDefaults>

#include "app.h"

using namespace Qt::StringLiterals;

namespace
{
// Keep in sync with data/*.desktop, data/*.metainfo.xml and the icon name.
constexpr auto APP_ID = "io.github.emptyother.oh_playlist_editor";
// QML module defined by the Rust crate (crates/app/build.rs).
constexpr auto QML_URI = "io.github.emptyother.oh_playlist_editor";
}

int main(int argc, char *argv[])
{
    // QApplication rather than QGuiApplication: the desktop QQC2 style
    // (org.kde.desktop) is built on QStyle.
    QApplication app(argc, argv);
    KirigamiAppDefaults::apply(&app);

    // The AppImage chooses the portal platform theme for this process only
    // (packaging/appimage/build-appimage.sh). Qt has read it by now, so give
    // applications started from the row menu ("Open With") the old value.
    if (qEnvironmentVariableIsSet("PLAISTER_HOST_PLATFORMTHEME")) {
        const QByteArray theme = qgetenv("PLAISTER_HOST_PLATFORMTHEME");
        if (theme.isEmpty()) {
            qunsetenv("QT_QPA_PLATFORMTHEME");
        } else {
            qputenv("QT_QPA_PLATFORMTHEME", theme);
        }
        qunsetenv("PLAISTER_HOST_PLATFORMTHEME");
    }

    // The UI is English only. Pin the language so KDE libraries do not fall
    // back to another language from $LANGUAGE (e.g. "en_US:nb"). Number and
    // date formats still follow the system locale.
    KLocalizedString::setLanguages({u"en_US"_s});
    KLocalizedString::setApplicationDomain("oh-playlist-editor");

    KAboutData about(u"oh-playlist-editor"_s,
                     u"Plaister"_s,
                     QStringLiteral(OHPE_VERSION),
                     i18nc("@info", "Edit music playlist files in place"),
                     KAboutLicense::GPL_V3,
                     i18nc("@info:credit", "© 2026 Tom André Vibeto"),
                     QString(),
                     u"https://github.com/emptyother/oh-playlist-editor"_s,
                     // Without this, KAboutData points bug reports at KDE's bugzilla.
                     u"https://github.com/emptyother/oh-playlist-editor/issues"_s);
    about.setLicense(KAboutLicense::GPL_V3, KAboutLicense::OrLaterVersions);
    about.addAuthor(u"Tom André Vibeto"_s, i18nc("@info:credit", "Author"), QString(), u"https://github.com/emptyother"_s);
    about.setDesktopFileName(QString::fromLatin1(APP_ID));
    KAboutData::setApplicationData(about);
    QApplication::setWindowIcon(QIcon::fromTheme(QString::fromLatin1(APP_ID), QIcon::fromTheme(u"view-media-playlist"_s)));

    QCommandLineParser parser;
    about.setupCommandLine(&parser);
    parser.addPositionalArgument(u"file"_s, i18nc("@info:shell", "Playlist file to open"), u"[file]"_s);
    parser.process(app);
    about.processCommandLine(&parser);

    // One playlist per window: only the first file is opened.
    QUrl initialUrl;
    if (const QStringList files = parser.positionalArguments(); !files.isEmpty()) {
        initialUrl = QUrl::fromUserInput(files.first(), QDir::currentPath(), QUrl::AssumeLocalFile);
    }

    App application;

    QQmlApplicationEngine engine;
    KLocalization::setupLocalizedContext(&engine);
    engine.setInitialProperties({
        {u"application"_s, QVariant::fromValue(&application)},
        {u"initialUrl"_s, initialUrl},
    });
    engine.loadFromModule(QML_URI, "Main");
    if (engine.rootObjects().isEmpty()) {
        return 1;
    }

    return app.exec();
}
