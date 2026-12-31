#pragma once
static constexpr char TOUR_STYLE[] = R"qss(
#card { background: #1E1218; border: 3px solid #0E080B; border-radius: 22px; }
QLabel { color: #FFECEC; }
#title { font-size: 26px; font-weight: 900; }
#text { font-size: 16px; color: #F2DCE2; }
#help { font-size: 14px; color: #C8AAB4; }
#dot { background: #3A2430; border-radius: 5px; }
#dot[on="true"] { background: #FF8CBE; }
QPushButton { font-size: 15px; font-weight: 800; border: 3px solid #0E080B; border-radius: 14px; padding: 8px 20px;
  background: #3A2430; color: #FFECEC; }
QPushButton:hover { background: #4A2E3C; }
QPushButton#primary { background: #7FF0F0; color: #0E080B; }
QPushButton#primary:hover { background: #A6F6F6; }
QPushButton#skip { background: transparent; border: 0; color: #C8AAB4; padding: 4px 8px; }
QPushButton#skip:hover { color: #FFECEC; }
)qss";
