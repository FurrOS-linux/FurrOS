#pragma once
static constexpr char STYLE[] = R"qss(
QMainWindow, QDialog, QWidget#school, QTextBrowser, QTextEdit, QScrollArea, QScrollArea > QWidget > QWidget {
    background: #1e1218; color: #ffecec;
}
QWidget#sidebar { background: #0e080b; border-right: 3px solid #781c2c; }
QWidget#compactBar { background: #0e080b; border-bottom: 2px solid #781c2c; }
QLabel, QStatusBar, QTreeWidget, QComboBox, QPushButton { color: #ffecec; font-family: "Nunito"; }
QLabel#brand { font-size: 21px; font-weight: 900; }
QLabel#subtitle { color: #7ff0f0; font-size: 13px; font-weight: 800; }
QLabel#muted { color: #ceb2bc; font-size: 14px; font-weight: 500; }
QLabel#eyebrow { color: #ff8cbe; font-size: 13px; font-weight: 900; letter-spacing: 1px; }
QLabel#sectionHeading { font-size: 25px; font-weight: 900; }
QProgressBar { background: #2a1a22; border: 1px solid #0e080b; border-radius: 5px; }
QProgressBar::chunk {
    background: qlineargradient(x1:0, y1:0, x2:1, y2:0, stop:0 #7ff0f0, stop:1 #ff8cbe);
    border-radius: 4px;
}
QToolButton#teacher {
    background: #2a1a22; border: 2px solid #2a1a22; border-radius: 12px; padding: 1px;
}
QToolButton#teacher:checked { border-color: #ff8cbe; background: #65243b; }
QToolButton#teacher:focus, QToolButton#teacher:hover { border-color: #7ff0f0; }
QTreeWidget {
    background: #0e080b; color: #d7bec7; border: none; outline: 0;
    font-size: 15px; font-weight: 700; padding: 0;
}
QTreeWidget::item {
    padding: 6px 4px; min-height: 28px; border: 1px solid transparent;
    border-radius: 11px; margin: 1px 3px 1px 0;
}
QTreeWidget::item:hover { background: #2a1a22; color: #ffecec; }
QTreeWidget::item:selected, QComboBox QAbstractItemView::item:selected {
    background: #781c2c; color: #fff1f6;
}
QTreeWidget::item:focus { border-color: #7ff0f0; }
QTextBrowser { border: 0; padding: 0; selection-background-color: #781c2c; }
QTextEdit, QLineEdit { padding: 8px; border: 1px solid #553241; border-radius: 9px; }
QLineEdit, QComboBox, QPushButton {
    background: #3a2430; color: #ffecec; padding: 7px 12px;
    font-size: 15px; font-weight: 800; border: 2px solid #0e080b; border-radius: 11px;
}
QComboBox { background: #2a1a22; border-color: #3a2430; }
QComboBox QAbstractItemView { background: #3a2430; color: #ffecec; }
QPushButton#primary, QPushButton#secondary {
    padding: 10px 16px; font-weight: 900; font-size: 16px; border-radius: 13px;
}
QPushButton#primary { color: #0e080b; background: #7ff0f0; }
QPushButton#primary:hover { background: #a4fcfc; }
QPushButton:hover, QPushButton#secondary:hover { background: #593247; }
QPushButton:focus, QPushButton#secondary:focus, QComboBox:focus, QLineEdit:focus { border-color: #7ff0f0; }
QPushButton#primary:focus { border-color: #ff8cbe; }
QPushButton:pressed, QPushButton#primary:pressed, QPushButton#secondary:pressed { background: #ff8cbe; color: #0e080b; }
QScrollBar:vertical { width: 9px; background: transparent; margin: 0; }
QScrollBar::handle:vertical { min-height: 28px; background: #624050; border-radius: 4px; }
QScrollBar::handle:vertical:hover { background: #9c5974; }
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }
QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical { background: transparent; }
)qss";
static constexpr char DOCUMENT_STYLE[] = R"qss(
body { color: #ffecec; font-family: Nunito; font-size: 17px; }
a { color: #7ff0f0; text-decoration: none; font-weight: 800; }
p { line-height: 145%; margin: 6px 0 11px; }
h1 { color: #ffecec; font-size: 32px; font-weight: 900; margin: 0 0 8px; }
h2 { color: #ffecec; font-size: 24px; font-weight: 900; margin: 26px 0 10px; }
h3 { color: #ff8cbe; font-size: 19px; font-weight: 800; margin: 18px 0 6px; }
th { background-color: #3a2430; color: #ffbbd9; }
pre { background-color: #140c11; white-space: pre-wrap; color: #7ff0f0; }
code, kbd { background-color: #3a2430; color: #ffd2e6; }
.dim { color: #c8aab4; }
)qss";
