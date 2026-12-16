// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <AbstractKirigamiApplication>

#include <QUrl>
#include <QVariantList>

/// Holds the application's actions (QAction) with their configurable
/// shortcuts, and the standard ones from Kirigami Addons (About, Quit,
/// Configure Keyboard Shortcuts, Command Bar).
///
/// It also wraps the KIO calls of the row menu ("Show in Folder", "Open
/// With"), which have no Rust bindings. What they act on and whether they
/// are enabled comes from `Document` (core's `validate::file_actions`).
///
/// This is part of the thin C++ shim: Kirigami Addons only offers this as a
/// C++ class to subclass. Keep logic out of here; actions call into the Rust
/// QObjects from QML.
class App : public AbstractKirigamiApplication
{
    Q_OBJECT

public:
    explicit App(QObject *parent = nullptr);

    /// Opens the folder of `url` in the file manager with `url` selected
    /// (`select`), or opens the folder `url` itself.
    Q_INVOKABLE void showInFileManager(const QUrl &url, bool select);
    /// The applications registered for the MIME type of the file `url`,
    /// preferred first: objects with `id` (for `openWith`), `name` and
    /// `icon` (an icon name or file path).
    Q_INVOKABLE QVariantList applicationsFor(const QUrl &url) const;
    /// Opens the file `url` with the application `id` from `applicationsFor`.
    Q_INVOKABLE void openWith(const QString &id, const QUrl &url);

Q_SIGNALS:
    /// Starting an application or the file manager failed; `message` is
    /// KIO's description of the error.
    void launchFailed(const QString &message);

protected:
    void setupActions() override;
};
