#pragma once
static constexpr char STYLE[] = R"qss(
QMainWindow, QDialog, QWidget#school, QTextBrowser, QTextEdit { background: #1e1218; color: #ffecec; }
QTreeWidget { background: #2a1a22; color: #ffecec; border: 1px solid #553241; border-radius: 8px; }
QTreeWidget::item { padding: 6px 2px; min-height: 18px; }
QTreeWidget::item:selected, QComboBox QAbstractItemView::item:selected { background: #6b304d; color: #fff1f6; }
QTextBrowser { border: 1px solid #553241; border-radius: 8px; padding: 8px; }
QLabel, QStatusBar { color: #ffecec; }
QLabel#brand { font-size: 23px; font-weight: bold; color: #ff8cbe; }
QLineEdit, QComboBox, QPushButton { background: #3a2430; color: #ffecec; padding: 6px 10px;
                                   border: 1px solid #6b304d; border-radius: 5px; }
QComboBox QAbstractItemView { background: #3a2430; color: #ffecec; }
QPushButton:focus, QComboBox:focus, QLineEdit:focus { border-color: #7ff0f0; }
QPushButton:hover { background: #593247; }
QScrollBar:vertical { width: 10px; background: #2a1a22; margin: 0; }
QScrollBar::handle:vertical { min-height: 28px; background: #75445d; border-radius: 4px; }
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }
QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical { background: transparent; }
)qss";
static constexpr char DOCUMENT_STYLE[] = R"qss(
body { color: #ffecec; } a { color: #7ff0f0; } h1 { color: #ff8cbe; font-size: 24pt; }
h2 { color: #ffbbd9; margin-top: 21px; } th { background-color: #3a2430; }
pre { background-color: #2a1a22; white-space: pre-wrap; }
.dim { color: #c8aab4; }
)qss";
