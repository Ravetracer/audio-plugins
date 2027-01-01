#pragma once

#include <string>

namespace tunoize::gui {

enum Modifier : unsigned { ModShift = 1, ModCtrl = 2, ModAlt = 4 };

struct MouseEvent {
   float x = 0, y = 0; // logical coordinates (window space)
   int button = 0;     // 1 left, 2 middle, 3 right
   unsigned mods = 0;
   float wheel = 0; // +1 up, -1 down (per notch)
   int clicks = 1;
};

struct KeyEvent {
   unsigned keysym = 0; // X11 keysym
   std::string text;    // UTF-8 text for printable keys
   unsigned mods = 0;
};

} // namespace tunoize::gui
