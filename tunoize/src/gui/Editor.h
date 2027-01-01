#pragma once

#include <mutex>
#include <string>
#include <vector>

#include <cairo/cairo.h>

#include "NativeWindow.h"
#include "gui/gui.h"
#include "params.h"

namespace tunoize::gui {

struct Color {
   double r, g, b, a = 1.0;
   Color alpha(double x) const { return {r, g, b, x}; }
};

struct Box {
   double x = 0, y = 0, w = 0, h = 0;
   bool has(double px, double py) const { return px >= x && py >= y && px < x + w && py < y + h; }
   double right() const { return x + w; }
   double bottom() const { return y + h; }
   double cx() const { return x + w * 0.5; }
   double cy() const { return y + h * 0.5; }
};

// The radio's front. One class, because it is one picture: the cabinet and the
// printed dial are painted once into a surface, and everything that moves --
// needle, eye, mask, knobs -- is painted over it.
class Editor final : public Gui, private WindowListener {
public:
   static constexpr int kWidth = 1040;
   static constexpr int kHeight = 612;

   Editor(GuiDelegate &delegate, const RadioView &radio);
   ~Editor() override;

   // ---- Gui
   bool open() override { return true; }
   bool embed(uintptr_t parent) override;
   bool setTransientFor(uintptr_t) override { return false; }
   void setTitle(const char *) override {}
   void setScale(double scale) override;
   void size(uint32_t *w, uint32_t *h) const override;
   void designSize(uint32_t *w, uint32_t *h) const override;
   void fitSize(uint32_t *w, uint32_t *h) const override;
   bool resize(uint32_t w, uint32_t h) override;
   void show() override;
   void hide() override;
   void tick() override;

   // Without a window: for screenshots and for tests.
   void paintTo(cairo_t *cr, int physW, int physH) { onPaint(cr, physW, physH); }
   void press(float x, float y, int button = 1, unsigned mods = 0);
   void drag(float x, float y, unsigned mods = 0);
   void release(float x, float y);
   void wheel(float x, float y, float notches);
   void settle() { mEyeNow = mRadio.radioReception(); }
   bool type(const std::string &text, unsigned keysym = 0);

private:
   enum class Kind { Knob, Chip, Toggle };
   struct Control {
      Kind kind;
      uint32_t id;
      const char *label;
      Box box;
      double radius;
   };
   struct MenuItem {
      std::string text;
      int value = 0;
      bool checked = false;
      bool heading = false;
   };
   enum class MenuKind { None, Choice, Preset, Station };
   enum class EntryKind { None, Value, SavePreset };
   enum class Drag { None, Control, Tune, TuneKnob, StationMove, StationLeft, StationRight };

   // ---- WindowListener
   void onPaint(cairo_t *cr, int physW, int physH) override;
   void onMouseDown(const MouseEvent &e) override;
   void onMouseUp(const MouseEvent &e) override;
   void onMouseMove(const MouseEvent &e) override;
   void onMouseWheel(const MouseEvent &e) override;
   void onMouseLeave() override;
   bool onKey(const KeyEvent &e) override;

   void layout();
   double value(uint32_t id) const { return mDelegate.guiParamValue(id); }
   double real(uint32_t id) const { return paramToReal(paramTable()[id], value(id)); }
   int choice(uint32_t id) const { return static_cast<int>(value(id) + 0.5); }
   std::string text(uint32_t id) const;
   void change(uint32_t id, double raw); // one whole edit
   void stations(Station *out) const;
   double dialX(double pos) const { return mScale0.x + pos * mScale0.w; }
   double dialPos(double x) const;

   const Control *controlAt(double x, double y) const;
   int stationAt(double x, double y, Drag *part) const;
   std::string helpAt(double x, double y) const;
   void endDrag();

   void paintStatic(cairo_t *cr);
   void paintDial(cairo_t *cr);
   void paintMask(cairo_t *cr);
   void paintEmitters(cairo_t *cr);
   void paintNeedle(cairo_t *cr);
   void paintEye(cairo_t *cr);
   void paintKeys(cairo_t *cr);
   void paintControl(cairo_t *cr, const Control &c);
   void paintTuneKnob(cairo_t *cr);
   void paintHeader(cairo_t *cr);
   void paintHelp(cairo_t *cr);
   void paintMenu(cairo_t *cr);
   void paintEntry(cairo_t *cr);

   void openMenu(MenuKind kind, std::vector<MenuItem> items, double x, double y, double w);
   int menuItemAt(double x, double y) const;
   void chooseMenu(int item);
   void openPresetMenu();
   void stepPreset(int direction);
   void openEntry(EntryKind kind, uint32_t id, const Box &at, const std::string &initial);
   void commitEntry();

   GuiDelegate &mDelegate;
   const RadioView &mRadio;
   NativeWindow mWindow;
   mutable std::recursive_mutex mLock; // where the host has no timer, tick() is another thread

   double mZoom = 1.0;
   bool mDirty = true;
   std::vector<Control> mControls;
   Box mScale0;    // the printed scales: x and w are the whole dial's
   Box mGlass, mMask, mLane, mEye, mKeys[kNumBands], mTuneKnob;
   Box mPrev, mNext, mName, mSave, mEther;

   cairo_surface_t *mStatic = nullptr;
   int mStaticW = 0, mStaticH = 0, mStaticBand = -1;

   // What was last painted, to know when to paint again.
   std::vector<double> mShown;
   float mShownNeedle = -1.0f, mShownEye = -1.0f;
   float mEyeNow = 0.0f;
   int mShownPreset = -2;
   bool mShownEdited = false;

   Drag mDrag = Drag::None;
   uint32_t mDragId = 0;
   int mDragStation = -1;
   double mDragValue = 0.0, mDragOffset = 0.0;
   double mLastX = 0.0, mLastY = 0.0;
   double mMouseX = -1.0, mMouseY = -1.0;
   double mClickTime = -1.0, mClickX = 0.0, mClickY = 0.0;

   MenuKind mMenuKind = MenuKind::None;
   std::vector<MenuItem> mMenu;
   Box mMenuBox;
   int mMenuScroll = 0;
   uint32_t mMenuId = 0;

   EntryKind mEntryKind = EntryKind::None;
   uint32_t mEntryId = 0;
   Box mEntryBox;
   std::string mEntry, mEntryError;
   bool mEntryFresh = false; // the first key replaces what is there
};

} // namespace tunoize::gui
