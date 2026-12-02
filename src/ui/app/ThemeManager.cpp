/**
 * @file ui/app/theme_manager.cpp
 * @brief Hiện thực lớp ThemeManager áp dụng giao diện hiện đại chuẩn Enterprise
 * Vault.
 * @author Hai Pham Ngoc <ngochai285nd@gmail.com>
 * @copyright (c) 2026 Hephaestus Developers. All rights reserved.
 */

#include "ui/app/ThemeManager.hpp"
#include "ui/app/SettingsManager.hpp"

#include "core/LogCategories.hpp"
#include <QApplication>
#include <QDebug>
#include <QDirIterator>
#include <QElapsedTimer>
#include <QFile>
#include <QRegularExpression>
#include <QWidget>

namespace svm::app {

ThemeManager &ThemeManager::instance() {
  static ThemeManager s_instance;
  return s_instance;
}

ThemeManager::ThemeManager() = default;

void ThemeManager::initialize() {
  if (m_initialized) {
    return;
  }
  m_currentMode = SettingsManager::instance().themeMode();

  ensureStylesheetsLoaded();
  prewarmIcons();
  m_initialized = true;
}

void ThemeManager::ensureStylesheetsLoaded() {
  if (!m_darkQss.isEmpty() && !m_lightQss.isEmpty()) {
    return;
  }
  QFile file(QStringLiteral(":/styles/theme.qss"));
  if (!file.open(QIODevice::ReadOnly | QIODevice::Text)) {
    qWarning() << "[ThemeManager] Failed to read :/styles/theme.qss";
    return;
  }
  const QString source = QString::fromUtf8(file.readAll());
  m_darkQss = renderStylesheet(source, ThemeMode::Dark);
  m_lightQss = renderStylesheet(source, ThemeMode::Light);
}

QString ThemeManager::renderStylesheet(const QString &source, ThemeMode mode) {
  const ThemePalette &p = paletteFor(mode);
  const QHash<QString, QColor> colors{
      {QStringLiteral("background"), p.background},
      {QStringLiteral("border"), p.border},
      {QStringLiteral("borderFocus"), p.borderFocus},
      {QStringLiteral("borderInput"), p.borderInput},
      {QStringLiteral("borderStrong"), p.borderStrong},
      {QStringLiteral("chrome"), p.chrome},
      {QStringLiteral("danger"), p.danger},
      {QStringLiteral("dangerBg"), p.dangerBg},
      {QStringLiteral("dangerBorder"), p.dangerBorder},
      {QStringLiteral("dangerForeground"), p.dangerForeground},
      {QStringLiteral("disabledBg"), p.disabledBg},
      {QStringLiteral("disabledForeground"), p.disabledForeground},
      {QStringLiteral("field"), p.field},
      {QStringLiteral("foreground"), p.foreground},
      {QStringLiteral("hover1"), p.hover1},
      {QStringLiteral("hover2"), p.hover2},
      {QStringLiteral("hover3"), p.hover3},
      {QStringLiteral("info"), p.info},
      {QStringLiteral("infoBg"), p.infoBg},
      {QStringLiteral("infoBorder"), p.infoBorder},
      {QStringLiteral("infoForeground"), p.infoForeground},
      {QStringLiteral("infoHover"), p.infoHover},
      {QStringLiteral("infoPressed"), p.infoPressed},
      {QStringLiteral("mutedForeground"), p.mutedForeground},
      {QStringLiteral("neutralBg"), p.neutralBg},
      {QStringLiteral("neutralBorder"), p.neutralBorder},
      {QStringLiteral("selection"), p.selection},
      {QStringLiteral("success"), p.success},
      {QStringLiteral("successBg"), p.successBg},
      {QStringLiteral("successBorder"), p.successBorder},
      {QStringLiteral("surface"), p.surface},
      {QStringLiteral("surfaceOverlay"), p.surfaceOverlay},
      {QStringLiteral("warning"), p.warning},
      {QStringLiteral("warningBg"), p.warningBg},
      {QStringLiteral("warningBorder"), p.warningBorder},
  };

  static const QRegularExpression token(QStringLiteral("@([A-Za-z0-9]+)"));
  QString out;
  out.reserve(source.size() * 2);
  qsizetype last = 0;
  auto it = token.globalMatch(source);
  while (it.hasNext()) {
    const auto match = it.next();
    out += QStringView(source).sliced(last, match.capturedStart() - last);
    last = match.capturedEnd();
    const QString name = match.captured(1);
    if (name == QLatin1String("iconSuffix")) {
      out += mode == ThemeMode::Dark ? QLatin1String("dark")
                                     : QLatin1String("light");
    } else if (const auto c = colors.constFind(name); c != colors.constEnd()) {
      out += c->alpha() == 255 ? c->name()
                               : QStringLiteral("rgba(%1, %2, %3, %4)")
                                     .arg(c->red())
                                     .arg(c->green())
                                     .arg(c->blue())
                                     .arg(c->alpha());
    } else {
      // Chỉ phần chú thích đầu tệp mới có token không phải màu.
      out += match.captured(0);
    }
  }
  out += QStringView(source).sliced(last);
  return out;
}

void ThemeManager::prewarmIcons() {
  const QString commonIcons[] = {
      QStringLiteral("category_settings"),
      QStringLiteral("shield_check"),
      QStringLiteral("folder_open"),
      QStringLiteral("folder_empty"),
      QStringLiteral("category_server"),
      QStringLiteral("category_ssh"),
      QStringLiteral("trash"),
      QStringLiteral("win_close"),
      QStringLiteral("win_min"),
      QStringLiteral("win_max"),
      QStringLiteral("win_restore"),
      QStringLiteral("eye"),
      QStringLiteral("eye_off"),
      QStringLiteral("search"),
      QStringLiteral("plus"),
      QStringLiteral("copy"),
      QStringLiteral("chevron_down"),
      QStringLiteral("chevron_left"),
      QStringLiteral("chevron_right"),
      QStringLiteral("lock"),
      QStringLiteral("lock_neutral"),
      QStringLiteral("unlock"),
      QStringLiteral("star"),
      QStringLiteral("star_filled"),
      QStringLiteral("edit"),
      QStringLiteral("category_login"),
      QStringLiteral("category_passkey"),
      QStringLiteral("category_card"),
      QStringLiteral("category_identity"),
      QStringLiteral("category_note"),
      QStringLiteral("category_database"),
      QStringLiteral("category_wifi"),
      QStringLiteral("category_all"),
      QStringLiteral("category_trash"),
      QStringLiteral("sidebar_collapse"),
      QStringLiteral("sidebar_expand"),
      QStringLiteral("vault_personal"),
      QStringLiteral("vault_work"),
      QStringLiteral("vault_home"),
      QStringLiteral("vault_shield"),
      QStringLiteral("vault_safe"),
      QStringLiteral("vault_finance"),
      QStringLiteral("vault_cloud"),
      QStringLiteral("vault_team"),
  };

  const ThemeMode originalMode = m_currentMode;

  for (const auto mode : {ThemeMode::Dark, ThemeMode::Light}) {
    m_currentMode = mode;
    for (const auto &name : commonIcons) {
      (void)icon(name);
    }
  }

  m_currentMode = originalMode;
}

void ThemeManager::applyTheme(ThemeMode mode) {
  SVM_ACTION_SCOPE_DETAIL("ThemeManager", "applyTheme",
                          mode == ThemeMode::Dark ? QStringLiteral("Dark")
                                                  : QStringLiteral("Light"));
  if (m_appliedOnce && m_currentMode == mode) {
    return;
  }
  m_appliedOnce = true;
  m_currentMode = mode;
  ensureStylesheetsLoaded();

  QElapsedTimer timer;
  timer.start();

  // 1. Tạm dừng vẽ trên các cửa sổ đỉnh (Freeze GUI - loại bỏ layout thrashing
  // và flicker)
  const auto topWidgets = QApplication::topLevelWidgets();
  for (QWidget *w : topWidgets) {
    if (w && w->isVisible()) {
      w->setUpdatesEnabled(false);
    }
  }

  // 2. Nạp QSS từ chuỗi đã cache sẵn trong RAM
  if (qApp) {
    qApp->setStyleSheet(mode == ThemeMode::Dark ? m_darkQss : m_lightQss);
  }

  // 3. Thông báo cho các widget cập nhật icon / trạng thái
  emit themeChanged(mode);

  // 4. Mở khóa và vẽ lại 1 lần đồng nhất (Atomic Repaint)
  for (QWidget *w : topWidgets) {
    if (w && w->isVisible()) {
      w->setUpdatesEnabled(true);
      w->update();
    }
  }

  const qint64 elapsedMs = timer.elapsed();
  qInfo().noquote() << QStringLiteral(
                           "[ThemeManager] Theme switched to %1 in %2 ms")
                           .arg(mode == ThemeMode::Dark
                                    ? QStringLiteral("Dark")
                                    : QStringLiteral("Light"))
                           .arg(elapsedMs);
}

ThemeMode ThemeManager::currentMode() const { return m_currentMode; }

const ThemePalette &ThemeManager::palette() const {
  return paletteFor(m_currentMode);
}

const ThemePalette &ThemeManager::paletteFor(ThemeMode mode) {
  // Xám slate theo logo két sắt; xanh petrol chỉ dành cho hành động và lựa
  // chọn.
  static const ThemePalette kLightPalette{
      QColor(0xf3, 0xf5, 0xf7),       // background
      QColor(0xe8, 0xec, 0xf0),       // chrome
      QColor(0xff, 0xff, 0xff),       // surface
      QColor(0xf6, 0xf8, 0xfa),       // field
      QColor(0xff, 0xff, 0xff),       // surfaceOverlay
      QColor(0x17, 0x21, 0x2b),       // foreground
      QColor(0x52, 0x60, 0x70),       // mutedForeground
      QColor(0xdc, 0xe2, 0xe8),       // border
      QColor(0xc6, 0xcf, 0xd8),       // borderStrong
      QColor(0x7a, 0x88, 0x96),       // borderInput
      QColor(0x0b, 0x6b, 0x75),       // borderFocus
      QColor(0x17, 0x21, 0x2b, 0x1a), // tabRail
      QColor(0x17, 0x21, 0x2b),       // primary
      QColor(0x2b, 0x38, 0x45),       // primaryHover
      QColor(0xff, 0xff, 0xff),       // primaryForeground
      QColor(0x0b, 0x6b, 0x75, 0x33), // selection
      QColor(0x17, 0x21, 0x2b, 0x0d), // hover1
      QColor(0x17, 0x21, 0x2b, 0x17), // hover2
      QColor(0x17, 0x21, 0x2b, 0x24), // hover3
      QColor(0x17, 0x21, 0x2b, 0x0f), // disabledBg
      QColor(0x17, 0x21, 0x2b, 0x73), // disabledForeground
      QColor(0xb4, 0x23, 0x35),       // danger
      QColor(0xfd, 0xee, 0xee),       // dangerBg
      QColor(0xf2, 0xc4, 0xc8),       // dangerBorder
      QColor(0xff, 0xff, 0xff),       // dangerForeground
      QColor(0x1b, 0x7a, 0x3d),       // success
      QColor(0xea, 0xf6, 0xee),       // successBg
      QColor(0xb5, 0xdc, 0xc2),       // successBorder
      QColor(0x8f, 0x54, 0x00),       // warning
      QColor(0xfd, 0xf4, 0xe3),       // warningBg
      QColor(0xec, 0xd3, 0xa0),       // warningBorder
      QColor(0x0b, 0x6b, 0x75),       // info
      QColor(0x09, 0x58, 0x61),       // infoHover
      QColor(0x07, 0x47, 0x4e),       // infoPressed
      QColor(0xe1, 0xf0, 0xf1),       // infoBg
      QColor(0xa9, 0xd2, 0xd6),       // infoBorder
      QColor(0xff, 0xff, 0xff),       // infoForeground
      QColor(0x52, 0x60, 0x70),       // neutral
      QColor(0xee, 0xf1, 0xf4),       // neutralBg
      QColor(0xd5, 0xdc, 0xe3),       // neutralBorder
      QColor(0x1f, 0x5f, 0xa8),       // cat1
      QColor(0x0b, 0x6b, 0x75),       // cat2
      QColor(0x6a, 0x4b, 0xb5),       // cat3
      QColor(0x9a, 0x3b, 0x8f),       // cat4
      QColor(0x8f, 0x54, 0x00),       // cat5
      QColor(0xb2, 0x45, 0x3a),       // cat6
  };

  static const ThemePalette kDarkPalette{
      QColor(0x14, 0x1a, 0x21),       // background
      QColor(0x0f, 0x14, 0x19),       // chrome
      QColor(0x1b, 0x23, 0x2c),       // surface
      QColor(0x14, 0x1b, 0x23),       // field
      QColor(0x23, 0x2d, 0x38),       // surfaceOverlay
      QColor(0xe4, 0xea, 0xf0),       // foreground
      QColor(0x97, 0xa5, 0xb3),       // mutedForeground
      QColor(0x2a, 0x35, 0x40),       // border
      QColor(0x37, 0x45, 0x53),       // borderStrong
      QColor(0x6b, 0x7b, 0x8b),       // borderInput
      QColor(0x5e, 0xc4, 0xcc),       // borderFocus
      QColor(0xe4, 0xea, 0xf0, 0x1a), // tabRail
      QColor(0xe4, 0xea, 0xf0),       // primary
      QColor(0xcb, 0xd4, 0xdd),       // primaryHover
      QColor(0x0f, 0x14, 0x19),       // primaryForeground
      QColor(0x5e, 0xc4, 0xcc, 0x40), // selection
      QColor(0xff, 0xff, 0xff, 0x0d), // hover1
      QColor(0xff, 0xff, 0xff, 0x17), // hover2
      QColor(0xff, 0xff, 0xff, 0x24), // hover3
      QColor(0xff, 0xff, 0xff, 0x0f), // disabledBg
      QColor(0xe4, 0xea, 0xf0, 0x6b), // disabledForeground
      QColor(0xff, 0x8a, 0x8f),       // danger
      QColor(0xff, 0x8a, 0x8f, 0x1f), // dangerBg
      QColor(0xff, 0x8a, 0x8f, 0x52), // dangerBorder
      QColor(0x2a, 0x06, 0x08),       // dangerForeground
      QColor(0x6f, 0xcf, 0x8e),       // success
      QColor(0x6f, 0xcf, 0x8e, 0x1f), // successBg
      QColor(0x6f, 0xcf, 0x8e, 0x4d), // successBorder
      QColor(0xf0, 0xb3, 0x5a),       // warning
      QColor(0xf0, 0xb3, 0x5a, 0x1f), // warningBg
      QColor(0xf0, 0xb3, 0x5a, 0x4d), // warningBorder
      QColor(0x5e, 0xc4, 0xcc),       // info
      QColor(0x82, 0xd6, 0xdc),       // infoHover
      QColor(0x3f, 0xa7, 0xb0),       // infoPressed
      QColor(0x5e, 0xc4, 0xcc, 0x1f), // infoBg
      QColor(0x5e, 0xc4, 0xcc, 0x52), // infoBorder
      QColor(0x06, 0x18, 0x1a),       // infoForeground
      QColor(0x97, 0xa5, 0xb3),       // neutral
      QColor(0x97, 0xa5, 0xb3, 0x1f), // neutralBg
      QColor(0x97, 0xa5, 0xb3, 0x47), // neutralBorder
      QColor(0x7f, 0xb4, 0xee),       // cat1
      QColor(0x5e, 0xc4, 0xcc),       // cat2
      QColor(0xb3, 0xa0, 0xf0),       // cat3
      QColor(0xe0, 0x9a, 0xd6),       // cat4
      QColor(0xf0, 0xb3, 0x5a),       // cat5
      QColor(0xf2, 0x9a, 0x8c),       // cat6
  };

  return mode == ThemeMode::Dark ? kDarkPalette : kLightPalette;
}

QString ThemeManager::iconPath(const QString &baseName) const {
  const QString key =
      baseName + ((m_currentMode == ThemeMode::Dark) ? QStringLiteral(":d")
                                                     : QStringLiteral(":l"));
  auto it = m_resolvedPathCache.constFind(key);
  if (it != m_resolvedPathCache.constEnd()) {
    return it.value();
  }

  if (m_iconFileIndex.isEmpty()) {
    QDirIterator dit(QStringLiteral(":/icons"), {QStringLiteral("*.svg")},
                     QDir::Files, QDirIterator::Subdirectories);
    while (dit.hasNext()) {
      const QString fullPath = dit.next();
      const QString fileName = dit.fileName();
      if (!m_iconFileIndex.contains(fileName)) {
        m_iconFileIndex.insert(fileName, fullPath);
      }
    }
  }

  const QString suffix = (m_currentMode == ThemeMode::Dark)
                             ? QStringLiteral("_dark.svg")
                             : QStringLiteral("_light.svg");
  QString resolved;

  if (baseName.contains(QLatin1Char('/'))) {
    const QString themed = QStringLiteral(":/icons/") + baseName + suffix;
    if (QFile::exists(themed)) {
      resolved = themed;
    } else {
      const QString fallback =
          QStringLiteral(":/icons/") + baseName + QStringLiteral(".svg");
      if (QFile::exists(fallback)) {
        resolved = fallback;
      }
    }
  } else {
    resolved = m_iconFileIndex.value(baseName + suffix);
    if (resolved.isEmpty()) {
      resolved = m_iconFileIndex.value(baseName + QStringLiteral(".svg"));
    }
  }

  m_resolvedPathCache.insert(key, resolved);
  return resolved;
}

QIcon ThemeManager::icon(const QString &baseName) const {
  const QString key =
      baseName + ((m_currentMode == ThemeMode::Dark) ? QStringLiteral(":d")
                                                     : QStringLiteral(":l"));
  auto it = m_iconCache.constFind(key);
  if (it != m_iconCache.constEnd()) {
    return it.value();
  }

  const QString path = iconPath(baseName);
  QIcon ico;
  if (!path.isEmpty()) {
    ico = QIcon(path);
  }
  m_iconCache.insert(key, ico);
  return ico;
}

void ThemeManager::clearIconCache() {
  m_iconCache.clear();
  m_resolvedPathCache.clear();
}

} // namespace svm::app
