// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

// What `--trial` (trial.rs) asks of Qt: whether this version can draw and
// build its main window here, with nothing shown.
#include "app_helpers.h"

#include <QtCore/QCoreApplication>
#include <QtCore/QElapsedTimer>
#include <QtCore/QUrl>
#include <QtQml/QQmlApplicationEngine>
#include <QtQuick/QQuickRenderControl>
#include <QtQuick/QQuickWindow>

#include <memory>

bool graphics_work()
{
    auto control = std::make_unique<QQuickRenderControl>();
    auto window = std::make_unique<QQuickWindow>(control.get());
    // Loads the graphics driver, or Windows' own renderer without one, as the
    // first window the app shows does.
    const bool works = control->initialize();
    // It frees the scene graph's resources, which the window has to be there for.
    control.reset();
    return works;
}

bool loads_hidden(QQmlApplicationEngine &engine, rust::Str url)
{
    engine.load(QUrl(QString::fromUtf8(url.data(), static_cast<qsizetype>(url.size()))));
    // What it loads behind the first pass, such as a page.
    QElapsedTimer since;
    since.start();
    while (since.elapsed() < 1000)
        QCoreApplication::processEvents(QEventLoop::AllEvents, 50);
    return !engine.rootObjects().isEmpty();
}
