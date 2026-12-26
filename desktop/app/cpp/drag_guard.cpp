// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#include "app_helpers_internal.h"

namespace {
// A picture dragged with its file. Targets that want PNG bytes get them made
// when they ask, so a drag starts at once and most never need them.
class PictureMimeData final : public QMimeData {
public:
    explicit PictureMimeData(const QImage &image)
        : m_image(image)
    {
    }

    QStringList formats() const override
    {
        QStringList all = QMimeData::formats();
        if (!all.contains(pngType()))
            all.append(pngType());
        return all;
    }

protected:
    QVariant retrieveData(const QString &type, QMetaType wanted) const override
    {
        if (type != pngType())
            return QMimeData::retrieveData(type, wanted);
        if (m_png.isEmpty()) {
            QBuffer buffer(&m_png);
            if (!buffer.open(QIODevice::WriteOnly) || !m_image.save(&buffer, "PNG"))
                m_png.clear();
        }
        return m_png;
    }

private:
    static QString pngType() { return QStringLiteral("image/png"); }

    QImage m_image;
    mutable QByteArray m_png;
};

// QDrag::exec runs a nested OS event loop; one drag at a time, whichever
// function started it, so a second drag cannot tear down Qt's active
// QDragManager (#1143).
bool &externalDragActive()
{
    static bool active = false;
    return active;
}

struct ExternalDragGuard {
    bool &flag;
    ~ExternalDragGuard() { flag = false; }
};
} // namespace

bool start_external_drag(rust::Str file_path, rust::Str text_fallback)
{
    QGuiApplication *app = qobject_cast<QGuiApplication *>(QCoreApplication::instance());
    if (!app || QThread::currentThread() != app->thread())
        return false;
    bool &inDrag = externalDragActive();
    if (inDrag)
        return false;
    inDrag = true;
    ExternalDragGuard guard { inDrag };

    const QString path = QString::fromUtf8(file_path.data(), static_cast<qsizetype>(file_path.size()));
    const QString text = QString::fromUtf8(text_fallback.data(), static_cast<qsizetype>(text_fallback.size()));
    if (path.isEmpty() && text.isEmpty())
        return false;

    QMimeData *mime = nullptr;
    QPixmap dragPixmap;
    bool isFile = false;
    if (!path.isEmpty() && QFileInfo::exists(path)) {
        isFile = true;
        QImage picture;
        // Targets that take only image data (an image editor, a chat box)
        // get the picture too, decoded once at a bounded size rather than a
        // full multi-megapixel camera image on the GUI thread; the preview
        // under the pointer is scaled from it. Targets that take files get
        // the original through its URL.
        constexpr int kImageSide = 2048;
        constexpr qint64 kMaxSourcePixels = 64LL * 1000 * 1000;
        constexpr int kPreviewSide = 96;
        QImageReader reader(path);
        reader.setAutoTransform(true);
        const QSize srcSize = reader.size();
        // A square bound, so it doesn't matter whether the size is before
        // or after the photo's EXIF rotation.
        if (srcSize.isValid() && qint64(srcSize.width()) * srcSize.height() <= kMaxSourcePixels) {
            if (srcSize.width() > kImageSide || srcSize.height() > kImageSide)
                reader.setScaledSize(srcSize.scaled(kImageSide, kImageSide, Qt::KeepAspectRatio));
            QImage image = reader.read();
            if (!image.isNull()) {
                if (image.width() > kImageSide || image.height() > kImageSide)
                    image = image.scaled(kImageSide, kImageSide, Qt::KeepAspectRatio, Qt::SmoothTransformation);
                dragPixmap = QPixmap::fromImage(
                    image.scaled(kPreviewSide, kPreviewSide, Qt::KeepAspectRatio, Qt::SmoothTransformation));
                picture = image;
            }
        }
        // The file first: targets that take both go by the order.
        mime = picture.isNull() ? new QMimeData() : new PictureMimeData(picture);
        mime->setUrls({QUrl::fromLocalFile(path)});
        if (!picture.isNull())
            mime->setImageData(picture);
    } else if (!text.isEmpty()) {
        // Plain text in all forms browsers look for (#1295): Qt's text/plain
        // (mapped to CF_UNICODETEXT and CF_TEXT on Windows), explicit UTF-8
        // plain text (Wayland/X11/browsers), and Gecko's text/unicode.
        mime = new QMimeData();
        mime->setText(text);
        mime->setData(QStringLiteral("text/plain;charset=utf-8"), text.toUtf8());
        const QByteArray utf16(
            reinterpret_cast<const char *>(text.utf16()),
            text.size() * static_cast<qsizetype>(sizeof(char16_t)));
        mime->setData(QStringLiteral("text/unicode"), utf16);
    } else {
        return false;
    }

    // On the heap and owned by the application, which outlives the drag:
    // a window can close during exec's nested event loop, and as the parent
    // it would delete a QDrag still in use. Qt deletes the drag (and with
    // it the mime data) once it's over; it isn't touched after exec.
    auto *drag = new QDrag(app);
    drag->setMimeData(mime);
    if (!dragPixmap.isNull())
        drag->setPixmap(dragPixmap);
    // Files stay Copy-only so Explorer never moves them out of place. Text
    // offers Copy and Move (defaulting to Copy) so browsers and web editors
    // that request a move drop effect still accept the drop (#1295).
    const Qt::DropActions actions = isFile
        ? Qt::CopyAction
        : (Qt::CopyAction | Qt::MoveAction);
    return drag->exec(actions, Qt::CopyAction) != Qt::IgnoreAction;
}

bool start_external_drag_files(rust::Slice<const rust::String> paths)
{
    QGuiApplication *app = qobject_cast<QGuiApplication *>(QCoreApplication::instance());
    if (!app || QThread::currentThread() != app->thread())
        return false;
    bool &inDrag = externalDragActive();
    if (inDrag)
        return false;
    QList<QUrl> urls;
    for (const rust::String &p : paths) {
        const QString path = QString::fromUtf8(p.data(), static_cast<qsizetype>(p.size()));
        if (!path.isEmpty() && QFileInfo::exists(path))
            urls.append(QUrl::fromLocalFile(path));
    }
    if (urls.isEmpty())
        return false;
    inDrag = true;
    ExternalDragGuard guard { inDrag };

    auto *mime = new QMimeData();
    mime->setUrls(urls);
    // Owned by the application, as in start_external_drag: a window can
    // close during exec's nested event loop.
    auto *drag = new QDrag(app);
    drag->setMimeData(mime);
    // Copy only, as for one file, so Explorer never moves them out of place.
    return drag->exec(Qt::CopyAction, Qt::CopyAction) != Qt::IgnoreAction;
}
