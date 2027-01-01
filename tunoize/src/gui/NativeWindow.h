#pragma once

// The window-system backend for this platform, copied from Aurum's. Both have
// the same interface; the editor only ever names NativeWindow.
#if defined(_WIN32)
#   include "Win32Window.h"
namespace tunoize::gui {
using NativeWindow = Win32Window;
}
#else
#   include "X11Window.h"
namespace tunoize::gui {
using NativeWindow = X11Window;
}
#endif
