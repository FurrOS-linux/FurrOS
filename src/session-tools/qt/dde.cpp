#include <QApplication>
#include <QMessageBox>
#include <QPushButton>
#include <QScreen>

extern "C" int furros_dde_dialog(const char *const *labels) {
    int argc = 1;
    char name[] = "furros-dde-wm-guard";
    char *argv[] = {name, nullptr};
    QApplication app(argc, argv);
    QMessageBox box;
    box.setIcon(QMessageBox::Critical);
    box.setWindowTitle(QStringLiteral("FurrOS"));
    box.setText("<b>" + QString::fromUtf8(labels[0]) + "</b>");
    box.setInformativeText(QString::fromUtf8(labels[1]));
    auto *update = box.addButton(QString::fromUtf8(labels[2]), QMessageBox::AcceptRole);
    auto *logout = box.addButton(QString::fromUtf8(labels[3]), QMessageBox::DestructiveRole);
    box.addButton(QString::fromUtf8(labels[4]), QMessageBox::RejectRole);
    box.setWindowFlag(Qt::WindowStaysOnTopHint);
    box.adjustSize();
    if (auto *screen = app.primaryScreen())
        box.move(screen->availableGeometry().center() - box.rect().center());
    box.exec();
    if (box.clickedButton() == update)
        return 1;
    if (box.clickedButton() == logout)
        return 2;
    return 0;
}
