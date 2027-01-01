// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#include "app_helpers_internal.h"

namespace {
// The translators installed now, replaced when the language changes.
QPointer<QTranslator> &qtTranslator()
{
    static QPointer<QTranslator> t;
    return t;
}
QPointer<QTranslator> &appTranslator()
{
    static QPointer<QTranslator> t;
    return t;
}

void drop(QPointer<QTranslator> &translator)
{
    if (translator) {
        QCoreApplication::removeTranslator(translator);
        delete translator.data();
    }
    translator = nullptr;
}
} // namespace

rust::Vec<rust::String> system_ui_languages()
{
    rust::Vec<rust::String> out;
    for (const QString &tag : QLocale::system().uiLanguages())
        out.push_back(rust::String(tag.toStdString()));
    return out;
}

// The app's fonts (Figtree, Segoe UI Variable) have no Chinese, Japanese or
// Korean, and on Windows Qt's own fallback for them was often SimSun, a serif
// that's hard to read (#390). Windows' UI fonts come first instead, the one
// for the app's language before the others, since the same characters look
// different in each.
//
// Linux and macOS pick a fallback by the system's language, so with the app
// in Chinese on an English system the same characters could take their
// Japanese forms (#857). There, while the app is in Chinese, Japanese or
// Korean, the fonts for its language come first, out of those installed;
// in any other language (or with none of them installed) the system picks,
// as before.
static void use_cjk_fonts(const QLocale &locale)
{
#if defined(_WIN32)
    const QStringList simplified{QStringLiteral("Microsoft YaHei UI"), QStringLiteral("Microsoft YaHei")};
    const QStringList traditional{QStringLiteral("Microsoft JhengHei UI"), QStringLiteral("Microsoft JhengHei")};
    const QStringList japanese{QStringLiteral("Yu Gothic UI"), QStringLiteral("Meiryo UI")};
    const QStringList korean{QStringLiteral("Malgun Gothic")};
#elif defined(__APPLE__)
    const QStringList simplified{QStringLiteral("PingFang SC")};
    const QStringList traditional{QStringLiteral("PingFang TC"), QStringLiteral("PingFang HK")};
    const QStringList japanese{QStringLiteral("Hiragino Sans"), QStringLiteral("Hiragino Kaku Gothic ProN")};
    const QStringList korean{QStringLiteral("Apple SD Gothic Neo")};
#else
    const QStringList simplified{QStringLiteral("Noto Sans CJK SC"), QStringLiteral("Noto Sans SC"),
                                 QStringLiteral("Source Han Sans SC"), QStringLiteral("WenQuanYi Micro Hei")};
    const QStringList traditional{QStringLiteral("Noto Sans CJK TC"), QStringLiteral("Noto Sans TC"),
                                  QStringLiteral("Source Han Sans TC")};
    const QStringList japanese{QStringLiteral("Noto Sans CJK JP"), QStringLiteral("Noto Sans JP"),
                               QStringLiteral("Source Han Sans JP")};
    const QStringList korean{QStringLiteral("Noto Sans CJK KR"), QStringLiteral("Noto Sans KR"),
                             QStringLiteral("Source Han Sans KR")};
#endif
    const bool isJapanese = locale.language() == QLocale::Japanese;
    const bool isKorean = locale.language() == QLocale::Korean;
    const bool isTraditional = locale.language() == QLocale::Chinese && locale.script() == QLocale::TraditionalHanScript;
    QStringList han;
    if (isJapanese)
        han = japanese + simplified + traditional;
    else if (isTraditional)
        han = traditional + simplified + japanese;
    else
        han = simplified + traditional + japanese;
    QStringList kana = japanese + han;
    QStringList hangul = korean;
#if !defined(_WIN32)
    const bool cjkApp = locale.language() == QLocale::Chinese || isJapanese || isKorean;
    if (cjkApp) {
        const QStringList installed = QFontDatabase::families();
        const auto onlyInstalled = [&installed](const QStringList &names) {
            QStringList out;
            for (const QString &name : names) {
                if (installed.contains(name) && !out.contains(name))
                    out.append(name);
            }
            return out;
        };
        han = onlyInstalled(isKorean ? korean + han : han);
        kana = onlyInstalled(kana);
        hangul = onlyInstalled(hangul);
    } else {
        // Back to the system's choice after a switch away from these languages.
        han.clear();
        kana.clear();
        hangul.clear();
    }
#else
    Q_UNUSED(isKorean);
#endif
    QFontDatabase::setApplicationFallbackFontFamilies(QChar::Script_Han, han);
    QFontDatabase::setApplicationFallbackFontFamilies(QChar::Script_Hiragana, kana);
    QFontDatabase::setApplicationFallbackFontFamilies(QChar::Script_Katakana, kana);
    QFontDatabase::setApplicationFallbackFontFamilies(QChar::Script_Hangul, hangul);
}

// The app's fonts have no Arabic or Persian letters either, and each system
// drew them in another font. They come from the bundled Vazirmatn, in every
// language of the app: a message or a song can be Persian in an English one
// (#1914). That's for whatever the font in use doesn't have: Latin letters, and
// a font picked in Settings with Arabic letters of its own, stay as they are.
// Only a system in Urdu keeps its own, which has the slanted letters read there.
// Digits and punctuation count as Common, not Arabic, when they stand alone;
// those change only with the app in Arabic or Persian.
static void use_arabic_font(const QLocale &locale)
{
    const bool arabic = locale.language() == QLocale::Arabic || locale.language() == QLocale::Persian;
    const bool urdu = !arabic && QLocale::system().language() == QLocale::Urdu;
    const QStringList font{QStringLiteral("Vazirmatn NL")};
    QFontDatabase::setApplicationFallbackFontFamilies(QChar::Script_Arabic, urdu ? QStringList{} : font);
    QFontDatabase::setApplicationFallbackFontFamilies(QChar::Script_Common, arabic ? font : QStringList{});
}

bool install_translator(rust::Str dir, rust::Str language)
{
    const QString folder = QString::fromUtf8(dir.data(), static_cast<qsizetype>(dir.size()));
    const QString chosen = QString::fromUtf8(language.data(), static_cast<qsizetype>(language.size()));
    const QLocale locale = chosen.isEmpty() ? QLocale::system() : QLocale(chosen);
    QLocale::setDefault(locale);
    use_cjk_fonts(locale);
    use_arabic_font(locale);
    drop(qtTranslator());
    drop(appTranslator());

    // Qt's own strings: file dialogs, context menus, the standard buttons.
    // windeployqt stages a merged `qt_<locale>.qm` in `translations/` beside the
    // executable, while a build from source finds `qtbase_<locale>.qm` in Qt's
    // own folder, so try both names in both places.
    const QStringList qtDirs{
        folder + QStringLiteral("/translations"),
        QLibraryInfo::path(QLibraryInfo::TranslationsPath),
    };
    for (const QString &qtDir : qtDirs) {
        for (const char *name : {"qtbase", "qt"}) {
            auto *qt = new QTranslator(QCoreApplication::instance());
            if (qt->load(locale, QString::fromLatin1(name), QStringLiteral("_"), qtDir)) {
                QCoreApplication::installTranslator(qt);
                qtTranslator() = qt;
                break;
            }
            delete qt;
        }
        if (qtTranslator())
            break;
    }

    // NectarLink's own strings, staged beside the executable. A locale with no
    // translation (`nectarlink_es_ES.qm` missing), or English, stays English.
    bool installed = false;
    auto *app = new QTranslator(QCoreApplication::instance());
    if (app->load(locale, QStringLiteral("nectarlink"), QStringLiteral("_"), folder)) {
        installed = QCoreApplication::installTranslator(app);
        appTranslator() = app;
    } else {
        delete app;
    }

    // Windows already open show the new language at once.
    for (const QPointer<QQmlEngine> &engine : allEngines()) {
        if (engine)
            engine->retranslate();
    }
    return installed;
}

rust::String translate(rust::Str context, rust::Str text)
{
    const std::string c(context.data(), context.size());
    const std::string t(text.data(), text.size());
    return rust::String(QCoreApplication::translate(c.c_str(), t.c_str()).toStdString());
}

bool app_layout_right_to_left()
{
    return QGuiApplication::layoutDirection() == Qt::RightToLeft;
}

void set_app_layout_right_to_left(bool right_to_left)
{
    QGuiApplication::setLayoutDirection(right_to_left ? Qt::RightToLeft : Qt::LeftToRight);
}

std::unique_ptr<ImageBytes> empty_image_bytes()
{
    return std::make_unique<ImageBytes>();
}

std::unique_ptr<ImageBytes> decode_image(rust::Slice<const uint8_t> bytes)
{
    if (bytes.empty())
        return empty_image_bytes();
    QByteArray source(reinterpret_cast<const char *>(bytes.data()), static_cast<qsizetype>(bytes.size()));
    QBuffer input(&source);
    if (!input.open(QIODevice::ReadOnly))
        return empty_image_bytes();
    QImageReader reader(&input);
    const QSize size = reader.size();
    // A compressed image can describe far more pixels than its bytes suggest.
    // Refuse what Linux's decoders refuse too: over 100 MP (400 MB of pixels).
    // A format that can't say its size up front still decodes, within Qt's own
    // allocation limit.
    constexpr qint64 MAX_PIXELS = 100000000;
    if (size.isValid() && static_cast<qint64>(size.width()) * size.height() > MAX_PIXELS)
        return empty_image_bytes();
    QImage img = reader.read();
    if (img.isNull())
        return empty_image_bytes();
    return std::make_unique<ImageBytes>(img);
}

std::unique_ptr<ImageBytes> encode_image(
    rust::Slice<const uint8_t> bgra, uint32_t width, uint32_t height, bool jpeg, int32_t quality)
{
    constexpr uint64_t MAX_SIDE = 1u << 24;
    if (width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE
        || uint64_t { width } * height * 4 > bgra.size())
        return empty_image_bytes();
    // Reads the caller's pixels where they are. In memory ARGB32 is B, G, R, A.
    const QImage image(bgra.data(), static_cast<int>(width), static_cast<int>(height),
        static_cast<qsizetype>(width) * 4, jpeg ? QImage::Format_RGB32 : QImage::Format_ARGB32);
    QByteArray encoded;
    QBuffer output(&encoded);
    // For a PNG, Qt takes the quality for how little to compress: 80 is zlib's
    // level 1, several times faster than its usual one and nearly as small.
    if (!output.open(QIODevice::WriteOnly) || !image.save(&output, jpeg ? "JPEG" : "PNG", jpeg ? quality : 80))
        return empty_image_bytes();
    return std::make_unique<ImageBytes>(encoded);
}

std::unique_ptr<ImageBytes> shrink_image_jpeg(rust::Slice<const uint8_t> bytes, int32_t max_side, int32_t quality)
{
    if (bytes.empty() || max_side <= 0)
        return empty_image_bytes();
    QByteArray source(reinterpret_cast<const char *>(bytes.data()), static_cast<qsizetype>(bytes.size()));
    QBuffer input(&source);
    if (!input.open(QIODevice::ReadOnly))
        return empty_image_bytes();
    QImageReader reader(&input);
    // A photo's orientation is in its metadata; the copy has none, so apply it.
    reader.setAutoTransform(true);
    constexpr qint64 MAX_PIXELS = 100000000;
    const QSize size = reader.size();
    if (size.isEmpty() || static_cast<qint64>(size.width()) * size.height() > MAX_PIXELS)
        return empty_image_bytes();
    if (size.width() > max_side || size.height() > max_side)
        reader.setScaledSize(size.scaled(max_side, max_side, Qt::KeepAspectRatio));
    QImage image = reader.read();
    if (image.isNull())
        return empty_image_bytes();
    if (image.width() > max_side || image.height() > max_side)
        image = image.scaled(max_side, max_side, Qt::KeepAspectRatio, Qt::SmoothTransformation);
    if (image.hasAlphaChannel()) {
        // JPEG has no transparency: lay the picture on white.
        QImage flat(image.size(), QImage::Format_RGB32);
        flat.fill(Qt::white);
        QPainter painter(&flat);
        painter.drawImage(0, 0, image);
        painter.end();
        image = flat;
    }
    QByteArray encoded;
    QBuffer output(&encoded);
    if (!output.open(QIODevice::WriteOnly) || !image.save(&output, "JPEG", quality))
        return empty_image_bytes();
    return std::make_unique<ImageBytes>(encoded);
}

std::unique_ptr<ImageBytes> cover_image_jpeg(rust::Slice<const uint8_t> bytes, int32_t width, int32_t height, int32_t quality)
{
    if (bytes.empty() || width <= 0 || height <= 0)
        return empty_image_bytes();
    QByteArray source(reinterpret_cast<const char *>(bytes.data()), static_cast<qsizetype>(bytes.size()));
    QBuffer input(&source);
    if (!input.open(QIODevice::ReadOnly))
        return empty_image_bytes();
    QImageReader reader(&input);
    // A photo's orientation is in its metadata; the copy has none, so apply it.
    reader.setAutoTransform(true);
    // As decode_image: a compressed picture can describe far more pixels than
    // its bytes suggest.
    constexpr qint64 MAX_PIXELS = 100000000;
    const QSize size = reader.size();
    if (size.isValid() && static_cast<qint64>(size.width()) * size.height() > MAX_PIXELS)
        return empty_image_bytes();
    QImage image = reader.read();
    if (image.isNull())
        return empty_image_bytes();
    // Scaled so it covers the frame, then its middle cut out.
    image = image.scaled(width, height, Qt::KeepAspectRatioByExpanding, Qt::SmoothTransformation);
    const int x = qMax(0, (image.width() - width) / 2);
    const int y = qMax(0, (image.height() - height) / 2);
    image = image.copy(x, y, width, height);
    if (image.hasAlphaChannel()) {
        QImage flat(image.size(), QImage::Format_RGB32);
        flat.fill(Qt::black);
        QPainter painter(&flat);
        painter.drawImage(0, 0, image);
        painter.end();
        image = flat;
    }
    QByteArray encoded;
    QBuffer output(&encoded);
    if (!output.open(QIODevice::WriteOnly) || !image.save(&output, "JPEG", quality))
        return empty_image_bytes();
    return std::make_unique<ImageBytes>(encoded);
}

rust::Vec<rust::String> readable_image_formats()
{
    rust::Vec<rust::String> out;
    for (const QByteArray &format : QImageReader::supportedImageFormats())
        out.push_back(rust::String(format.toLower().toStdString()));
    return out;
}
