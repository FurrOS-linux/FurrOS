#pragma once
static constexpr char MENU_STYLE[] = R"qss(
QMenu { background: #1E1218; color: #FFECEC; border: 3px solid #0E080B; border-radius: 12px; padding: 6px;
  font-size: 14px; font-weight: 700; }
QMenu::item { padding: 8px 18px; border-radius: 8px; }
QMenu::item:selected { background: #FF8CBE; color: #0E080B; }
QMenu::separator { height: 2px; background: #3A2430; margin: 5px 8px; }
)qss";
