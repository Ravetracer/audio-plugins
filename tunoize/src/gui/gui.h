#pragma once

// Tunoize's window: the front of an old radio. It is its own (gui/Editor.cpp)
// and not the shared one, which is made of panels of knobs and has no dial.

#include "plugincore/gui/gui.h"

namespace tunoize {

using plugincore::Gui;
using plugincore::GuiDelegate;
using plugincore::GuiPreset;

// What the window shows that is not a parameter, written by the audio thread.
class RadioView {
public:
   virtual ~RadioView() = default;
   virtual float radioNeedle() const = 0;    // where the needle really is, 0..1
   virtual float radioReception() const = 0; // how much of the track comes through
};

Gui *createGui(GuiDelegate &delegate, const RadioView &radio);

} // namespace tunoize
