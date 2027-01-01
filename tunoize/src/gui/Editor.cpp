#include "gui/Editor.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>

#include "Keys.h"
#include "dsp/dial.h"
#include "tunoize.h"

#ifndef M_PI
#   define M_PI 3.14159265358979323846
#endif

namespace tunoize::gui {

namespace {

// ------------------------------------------------------------------ the paint

constexpr Color hex(unsigned v, double a = 1.0) {
   return {((v >> 16) & 255) / 255.0, ((v >> 8) & 255) / 255.0, (v & 255) / 255.0, a};
}
// Walnut, brass, bakelite, and a lamp behind brown glass. The needle is the
// only red thing on the radio.
constexpr Color kBrass = hex(0xC8A25C), kBrassDark = hex(0x6E5228), kBrassLight = hex(0xF0D9A0);
constexpr Color kPrint = hex(0xF4E6C4), kLamp = hex(0xFFC46B), kNeedle = hex(0xFF452B);
constexpr Color kPlate = hex(0x1D1612), kCream = hex(0xE9DCBE), kEyeGreen = hex(0x74FFB4);

constexpr const char *kStationNames[kNumStations] = {"BERLIN", "PARIS", "ROMA",   "LONDON",
                                                     "OSLO",   "PRAHA", "LISBOA", "WIEN"};
constexpr const char *kBandKeys[kNumBands] = {"AM", "SW", "FM", "DIGITAL"};

double now() {
   using namespace std::chrono;
   return duration<double>(steady_clock::now().time_since_epoch()).count();
}

void set(cairo_t *cr, const Color &c) { cairo_set_source_rgba(cr, c.r, c.g, c.b, c.a); }

void rounded(cairo_t *cr, const Box &b, double r) {
   cairo_new_sub_path(cr);
   cairo_arc(cr, b.right() - r, b.y + r, r, -0.5 * M_PI, 0.0);
   cairo_arc(cr, b.right() - r, b.bottom() - r, r, 0.0, 0.5 * M_PI);
   cairo_arc(cr, b.x + r, b.bottom() - r, r, 0.5 * M_PI, M_PI);
   cairo_arc(cr, b.x + r, b.y + r, r, M_PI, 1.5 * M_PI);
   cairo_close_path(cr);
}

void stop(cairo_pattern_t *p, double at, const Color &c) {
   cairo_pattern_add_color_stop_rgba(p, at, c.r, c.g, c.b, c.a);
}
void fillWith(cairo_t *cr, cairo_pattern_t *p, bool keep = false) {
   cairo_set_source(cr, p);
   keep ? cairo_fill_preserve(cr) : cairo_fill(cr);
   cairo_pattern_destroy(p);
}

enum class Font { Sans, Bold, Serif, SerifItalic };
enum class At { Left, Center, Right };

void font(cairo_t *cr, Font f, double size) {
   // Resolved once: selecting a face by name on every call is slow. Cairo's
   // win32 backend draws a missing family badly, so each system gets its own.
#if defined(_WIN32)
   constexpr const char *sans = "Segoe UI", *serif = "Georgia";
#elif defined(__APPLE__)
   constexpr const char *sans = "Helvetica Neue", *serif = "Georgia";
#else
   constexpr const char *sans = "sans-serif", *serif = "serif";
#endif
   static cairo_font_face_t *const faces[4] = {
      cairo_toy_font_face_create(sans, CAIRO_FONT_SLANT_NORMAL, CAIRO_FONT_WEIGHT_NORMAL),
      cairo_toy_font_face_create(sans, CAIRO_FONT_SLANT_NORMAL, CAIRO_FONT_WEIGHT_BOLD),
      cairo_toy_font_face_create(serif, CAIRO_FONT_SLANT_NORMAL, CAIRO_FONT_WEIGHT_BOLD),
      cairo_toy_font_face_create(serif, CAIRO_FONT_SLANT_ITALIC, CAIRO_FONT_WEIGHT_BOLD)};
   cairo_set_font_face(cr, faces[static_cast<int>(f)]);
   cairo_set_font_size(cr, size);
}

double widthOf(cairo_t *cr, const std::string &s) {
   cairo_text_extents_t e;
   cairo_text_extents(cr, s.c_str(), &e);
   return e.x_advance;
}

void write(cairo_t *cr, Font f, double size, const std::string &s, double x, double baseline, At at,
           const Color &c) {
   font(cr, f, size);
   if (at != At::Left)
      x -= widthOf(cr, s) * (at == At::Center ? 0.5 : 1.0);
   set(cr, c);
   cairo_move_to(cr, x, baseline);
   cairo_show_text(cr, s.c_str());
   cairo_new_path(cr);
}

// As much of it as fits.
std::string fitted(cairo_t *cr, Font f, double size, std::string s, double w) {
   font(cr, f, size);
   if (widthOf(cr, s) <= w)
      return s;
   while (!s.empty() && widthOf(cr, s + "...") > w) {
      while (!s.empty() && (s.back() & 0xC0) == 0x80)
         s.pop_back();
      if (!s.empty())
         s.pop_back();
   }
   return s + "...";
}

std::string caps(std::string s) {
   for (char &c : s)
      c = c >= 'a' && c <= 'z' ? static_cast<char>(c - 32) : c;
   return s;
}

void line(cairo_t *cr, double x0, double y0, double x1, double y1, double w, const Color &c) {
   set(cr, c);
   cairo_set_line_width(cr, w);
   cairo_move_to(cr, x0, y0);
   cairo_line_to(cr, x1, y1);
   cairo_stroke(cr);
}

void disc(cairo_t *cr, double x, double y, double r, const Color &c) {
   cairo_arc(cr, x, y, r, 0, 2 * M_PI);
   set(cr, c);
   cairo_fill(cr);
}

constexpr double kMenuRow = 20.0;
constexpr int kMenuRows = 20;

} // namespace

// --------------------------------------------------------------------- layout

Editor::Editor(GuiDelegate &delegate, const RadioView &radio)
   : mDelegate(delegate), mRadio(radio), mWindow(this) {
   layout();
}

Editor::~Editor() {
   std::lock_guard<std::recursive_mutex> lock(mLock);
   endDrag();
   mWindow.destroy();
   if (mStatic)
      cairo_surface_destroy(mStatic);
}

void Editor::layout() {
   mGlass = {20, 50, 880, 262};
   mScale0 = {mGlass.x + 78, mGlass.y + 8, mGlass.w - 78 - 44, 108};
   mMask = {mGlass.x + 8, mGlass.y + 126, mGlass.w - 16, 92};
   mLane = {mGlass.x + 8, mMask.bottom() + 5, mGlass.w - 16, 34};
   mEye = {912, 92, 108, 108};
   mEther = {912, 236, 108, 54};

   mPrev = {330, 12, 24, 26};
   mName = {356, 12, 300, 26};
   mNext = {658, 12, 24, 26};
   mSave = {690, 12, 52, 26};

   const double top = 326;
   for (int i = 0; i < kNumBands; ++i)
      mKeys[i] = {182 + i * 72.0, top + 14, 68, 40};
   mTuneKnob = {876, top + 14, 140, 140};

   auto knob = [&](uint32_t id, const char *label, double x, double y, double w = 62, double r = 17) {
      mControls.push_back({Kind::Knob, id, label, {x, y, w, 2 * r + 34}, r});
   };
   auto chip = [&](uint32_t id, const char *label, double x, double y, double w) {
      mControls.push_back({Kind::Chip, id, label, {x, y, w, 40}, 0});
   };
   knob(kParamMix, "MIX", 30, top + 10, 124, 46);
   knob(kParamMusic, "MUSIC", 26, top + 156, 66);
   knob(kParamOutput, "RADIO", 92, top + 156, 66);

   chip(kParamScanMode, "SCAN", 490, top + 12, 104);
   chip(kParamScanSync, "SCAN SYNC", 600, top + 12, 72);
   knob(kParamScanTime, "TIME", 676, top + 7, 58, 13);
   knob(kParamScanRange, "RANGE", 734, top + 7, 58, 13);
   knob(kParamFlywheel, "FLYWHEEL", 792, top + 7, 66, 13);

   static constexpr struct {
      uint32_t id;
      const char *label;
   } kNoise[] = {{kParamStatic, "STATIC"}, {kParamCrackle, "CRACKLE"}, {kParamWhistle, "WHISTLE"},
                 {kParamMorse, "MORSE"},   {kParamData, "DATA"},       {kParamBuzz, "BUZZ"},
                 {kParamHum, "HUM"},       {kParamDial, "DIAL"}},
     kReception[] = {{kParamSelectivity, "SELECTIVITY"}, {kParamInterference, "INTERFER."},
                     {kParamFading, "FADING"},           {kParamBandwidth, "BANDWIDTH"},
                     {kParamStereo, "STEREO"},           {kParamDrive, "DRIVE"}};
   for (int i = 0; i < 8; ++i)
      knob(kNoise[i].id, kNoise[i].label, 190 + i * 82.0, top + 82);
   for (int i = 0; i < 6; ++i)
      knob(kReception[i].id, kReception[i].label, 190 + i * 82.0, top + 166);
   chip(kParamSpeaker, "SPEAKER", 690, top + 174, 104);
   mControls.push_back({Kind::Toggle, kParamIdle, "NOISE WHEN STOPPED", {804, top + 174, 54, 40}, 0});
}

// ------------------------------------------------------------------ Gui calls

bool Editor::embed(uintptr_t parent) {
   std::lock_guard<std::recursive_mutex> lock(mLock);
   uint32_t w = 0, h = 0;
   size(&w, &h);
   mWindow.setScale(mZoom);
   return mWindow.attach(parent, static_cast<int>(w), static_cast<int>(h));
}

void Editor::setScale(double scale) {
   std::lock_guard<std::recursive_mutex> lock(mLock);
   mZoom = std::min(4.0, std::max(0.5, scale));
   uint32_t w = 0, h = 0;
   size(&w, &h);
   mWindow.setScale(mZoom);
   mWindow.setSize(static_cast<int>(w), static_cast<int>(h));
   mDirty = true;
}

void Editor::size(uint32_t *w, uint32_t *h) const {
   *w = static_cast<uint32_t>(kWidth * mZoom + 0.5);
   *h = static_cast<uint32_t>(kHeight * mZoom + 0.5);
}

void Editor::designSize(uint32_t *w, uint32_t *h) const {
   *w = kWidth;
   *h = kHeight;
}

void Editor::fitSize(uint32_t *w, uint32_t *h) const {
   const double s =
      std::min(4.0, std::max(0.5, std::min(*w / static_cast<double>(kWidth), *h / static_cast<double>(kHeight))));
   *w = static_cast<uint32_t>(kWidth * s + 0.5);
   *h = static_cast<uint32_t>(kHeight * s + 0.5);
}

bool Editor::resize(uint32_t w, uint32_t h) {
   setScale(std::min(w / static_cast<double>(kWidth), h / static_cast<double>(kHeight)));
   return true;
}

void Editor::show() {
   std::lock_guard<std::recursive_mutex> lock(mLock);
   mWindow.show();
   mDirty = true;
}

void Editor::hide() {
   std::lock_guard<std::recursive_mutex> lock(mLock);
   mWindow.hide();
}

void Editor::tick() {
   std::lock_guard<std::recursive_mutex> lock(mLock);
   if (!mWindow.isOpen())
      return;
   mWindow.processEvents();

   // The eye is a tube: quick to close, slower to open.
   const float want = mRadio.radioReception();
   mEyeNow += (want > mEyeNow ? 0.5f : 0.25f) * (want - mEyeNow);
   if (std::fabs(mRadio.radioNeedle() - mShownNeedle) > 0.0003f || std::fabs(mEyeNow - mShownEye) > 0.006f ||
       mDelegate.guiCurrentPreset() != mShownPreset || mDelegate.guiPresetEdited() != mShownEdited)
      mDirty = true;
   mShown.resize(kNumParams, -1.0e9);
   for (uint32_t i = 0; i < kNumParams && !mDirty; ++i)
      mDirty = mShown[i] != value(i);
   if (mDirty)
      mWindow.render();
}

// --------------------------------------------------------------------- values

std::string Editor::text(uint32_t id) const {
   char out[64] = "";
   if (id == kParamTune)
      formatFrequency(choice(kParamBand), value(id), out, sizeof(out));
   else
      paramValueToText(paramTable()[id], value(id), out, sizeof(out));
   return out;
}

void Editor::change(uint32_t id, double raw) {
   mDelegate.guiBeginEdit(id);
   mDelegate.guiSetParam(id, raw);
   mDelegate.guiEndEdit(id);
   mDirty = true;
}

void Editor::stations(Station *out) const {
   for (int i = 0; i < kNumStations; ++i) {
      out[i].pos = static_cast<float>(real(stationPosParam(i)));
      out[i].width = static_cast<float>(real(stationWidthParam(i)) * 0.01);
      out[i].level = static_cast<float>(real(stationLevelParam(i)));
   }
}

double Editor::dialPos(double x) const { return std::min(1.0, std::max(0.0, (x - mScale0.x) / mScale0.w)); }

// -------------------------------------------------------------------- finding

const Editor::Control *Editor::controlAt(double x, double y) const {
   for (const Control &c : mControls)
      if (c.box.has(x, y))
         return &c;
   return nullptr;
}

int Editor::stationAt(double x, double y, Drag *part) const {
   if (!mMask.has(x, y))
      return -1;
   Station st[kNumStations];
   stations(st);
   int best = -1;
   double nearest = 1.0e9;
   for (int i = 0; i < kNumStations; ++i) {
      if (st[i].level <= 0.0f)
         continue;
      const double c = dialX(st[i].pos), half = 0.5 * st[i].width * mScale0.w;
      const double d = std::fabs(x - c);
      if (d < std::max(half, 8.0) + 5.0 && d < nearest) {
         nearest = d;
         best = i;
         if (part)
            *part = half > 9.0 && d > half - 5.0 ? (x < c ? Drag::StationLeft : Drag::StationRight)
                                                : Drag::StationMove;
      }
   }
   return best;
}

std::string Editor::helpAt(double x, double y) const {
   if (mDrag == Drag::Control) {
      const ParamDesc &d = paramTable()[mDragId];
      return std::string(d.name) + "  " + text(mDragId) + "   " + d.tip;
   }
   if (mDragStation >= 0 || stationAt(x, y, nullptr) >= 0) {
      const int s = mDragStation >= 0 ? mDragStation : stationAt(x, y, nullptr);
      char where[32];
      formatFrequency(choice(kParamBand), value(stationPosParam(s)), where, sizeof(where));
      return std::string(kStationNames[s]) + "  " + where + ", " + text(stationLevelParam(s)) + " of the track, " +
             text(stationWidthParam(s)) +
             " wide.   Drag to move, up and down for the level, the edges or the wheel for the width. Right-click for more.";
   }
   if (const Control *c = controlAt(x, y)) {
      const ParamDesc &d = paramTable()[c->id];
      return std::string(d.name) + "  " + text(c->id) + "   " + d.tip;
   }
   if (mMask.has(x, y))
      return "The mask: bright is where the track is heard. Double-click to add a station, drag to tune.";
   if (mGlass.has(x, y) || mTuneKnob.has(x, y))
      return std::string("Tune  ") + text(kParamTune) + "   " + paramTable()[kParamTune].tip;
   for (const Box &k : mKeys)
      if (k.has(x, y))
         return std::string("Band   ") + paramTable()[kParamBand].tip;
   if (mEther.has(x, y))
      return std::string("Ether  ") + text(kParamSeed) + "   " + paramTable()[kParamSeed].tip +
             " Click for another, drag or scroll to choose.";
   if (mEye.has(x, y))
      return "The magic eye closes as the track comes through.";
   if (mName.has(x, y)) {
      const int p = mDelegate.guiCurrentPreset();
      if (p >= 0 && p < static_cast<int>(mDelegate.guiPresets().size()))
         return mDelegate.guiPresets()[static_cast<size_t>(p)].description;
      return "Presets";
   }
   if (mSave.has(x, y))
      return "Save this radio as a preset. \"Folder/Name\" puts it in a folder.";
   return "Drag a knob up or down, hold Shift for fine steps. Double-click to type a value, Ctrl-click to reset.";
}

// ------------------------------------------------------------------- painting

void Editor::onPaint(cairo_t *cr, int physW, int physH) {
   const int band = choice(kParamBand);
   if (!mStatic || mStaticW != physW || mStaticH != physH || mStaticBand != band) {
      if (mStatic)
         cairo_surface_destroy(mStatic);
      mStatic = cairo_image_surface_create(CAIRO_FORMAT_RGB24, std::max(1, physW), std::max(1, physH));
      mStaticW = physW;
      mStaticH = physH;
      mStaticBand = band;
      cairo_t *s = cairo_create(mStatic);
      cairo_scale(s, physW / static_cast<double>(kWidth), physH / static_cast<double>(kHeight));
      paintStatic(s);
      paintDial(s);
      cairo_destroy(s);
   }
   cairo_save(cr);
   cairo_identity_matrix(cr);
   cairo_set_source_surface(cr, mStatic, 0, 0);
   cairo_paint(cr);
   cairo_restore(cr);

   paintMask(cr);
   paintEmitters(cr);
   paintNeedle(cr);
   paintEye(cr);
   paintKeys(cr);
   for (const Control &c : mControls)
      paintControl(cr, c);
   paintTuneKnob(cr);
   paintHeader(cr);
   paintHelp(cr);
   paintMenu(cr);
   paintEntry(cr);

   mShown.resize(kNumParams);
   for (uint32_t i = 0; i < kNumParams; ++i)
      mShown[i] = value(i);
   mShownNeedle = mRadio.radioNeedle();
   mShownEye = mEyeNow;
   mShownPreset = mDelegate.guiCurrentPreset();
   mShownEdited = mDelegate.guiPresetEdited();
   mDirty = false;
}

void Editor::paintStatic(cairo_t *cr) {
   // The cabinet: walnut, with its grain running along.
   cairo_pattern_t *p = cairo_pattern_create_linear(0, 0, 0, kHeight);
   stop(p, 0.0, hex(0x6B3F22));
   stop(p, 0.45, hex(0x54301A));
   stop(p, 1.0, hex(0x341C0F));
   cairo_rectangle(cr, 0, 0, kWidth, kHeight);
   fillWith(cr, p);
   for (int i = 0; i < 150; ++i) {
      const uint32_t h = static_cast<uint32_t>(i) * 17u + 3u;
      const double y = hash01(h) * kHeight;
      const double a = 3.0 + 9.0 * hash01(h + 1), f = 0.002 + 0.004 * hash01(h + 2), ph = 6.3 * hash01(h + 3);
      cairo_move_to(cr, 0, y + a * std::sin(ph));
      for (double x = 26; x <= kWidth + 26; x += 26)
         cairo_line_to(cr, x, y + a * std::sin(ph + x * f) + 1.5 * std::sin(x * 0.021 + ph * 3));
      set(cr, hash01(h + 4) < 0.6 ? hex(0x1E0E06, 0.10 + 0.22 * hash01(h + 5)) : hex(0xB87943, 0.05 + 0.08 * hash01(h + 5)));
      cairo_set_line_width(cr, 0.6 + 1.8 * hash01(h + 6));
      cairo_stroke(cr);
   }

   auto plate = [&](const Box &b, double r) {
      rounded(cr, {b.x - 3, b.y - 3, b.w + 6, b.h + 6}, r + 3);
      cairo_pattern_t *g = cairo_pattern_create_linear(b.x, b.y, b.x, b.bottom());
      stop(g, 0, kBrassLight);
      stop(g, 0.25, kBrass);
      stop(g, 1, kBrassDark);
      fillWith(cr, g);
      rounded(cr, b, r);
   };

   // The lower plate, where the knobs are.
   const Box panel = {20, 326, 1000, 252};
   plate(panel, 8);
   p = cairo_pattern_create_linear(0, panel.y, 0, panel.bottom());
   stop(p, 0, hex(0x2A201A));
   stop(p, 1, kPlate);
   fillWith(cr, p);
   for (double x : {168.0, 868.0})
      line(cr, x, panel.y + 12, x, panel.bottom() - 12, 1, kBrass.alpha(0.28));
   for (double y : {400.0, 485.0})
      line(cr, 180, y, 858, y, 1, kBrass.alpha(0.18));

   // The eye's escutcheon.
   disc(cr, mEye.cx(), mEye.cy(), 54, kBrassDark);
   disc(cr, mEye.cx(), mEye.cy(), 52, kBrass);
   disc(cr, mEye.cx(), mEye.cy(), 46, hex(0x0B0E0A));
   write(cr, Font::Bold, 8.5, "SIGNAL", mEye.cx(), mEye.bottom() + 13, At::Center, kBrassLight.alpha(0.75));

   write(cr, Font::SerifItalic, 29, "Tunoize", 24, 35, At::Left, hex(0x180B04, 0.8));
   write(cr, Font::SerifItalic, 29, "Tunoize", 23, 33.5, At::Left, kBrassLight);
   write(cr, Font::Sans, 9, std::string("RADIO EFFECT  ") + kPluginVersion, kWidth - 22, 30, At::Right,
         kBrassLight.alpha(0.6));
}

void Editor::paintDial(cairo_t *cr) {
   const int band = choice(kParamBand);
   // The glass: dark brown, lit from below and behind.
   rounded(cr, {mGlass.x - 4, mGlass.y - 4, mGlass.w + 8, mGlass.h + 8}, 12);
   cairo_pattern_t *p = cairo_pattern_create_linear(0, mGlass.y, 0, mGlass.bottom());
   stop(p, 0, kBrassLight);
   stop(p, 0.2, kBrass);
   stop(p, 1, kBrassDark);
   fillWith(cr, p);
   rounded(cr, mGlass, 9);
   cairo_save(cr);
   cairo_clip_preserve(cr);
   p = cairo_pattern_create_linear(0, mGlass.y, 0, mGlass.bottom());
   stop(p, 0, hex(0x23130A));
   stop(p, 0.45, hex(0x2C180B));
   stop(p, 1, hex(0x120905));
   fillWith(cr, p);
   for (double at : {0.22, 0.78}) {
      const double x = mGlass.x + at * mGlass.w;
      p = cairo_pattern_create_radial(x, mScale0.cy(), 10, x, mScale0.cy(), 330);
      stop(p, 0, kLamp.alpha(0.22));
      stop(p, 1, kLamp.alpha(0.0));
      cairo_rectangle(cr, mGlass.x, mGlass.y, mGlass.w, mGlass.h);
      fillWith(cr, p);
   }

   // Four printed scales. Only the one in use is lit.
   static constexpr struct {
      double first, step;
      int minor, decimals;
   } kTicks[kNumBands] = {{600, 100, 5, 0}, {6, 1, 5, 0}, {88, 2, 4, 0}, {175, 5, 5, 0}};
   const double row = mScale0.h / kNumBands;
   for (int b = 0; b < kNumBands; ++b) {
      const bool on = b == band;
      const double y = mScale0.y + row * b + row * 0.72;
      const Color ink = on ? hex(0xFFE3A8) : kPrint.alpha(0.34);
      if (on) {
         p = cairo_pattern_create_linear(0, y - 21, 0, y + 9);
         stop(p, 0, kLamp.alpha(0));
         stop(p, 0.6, kLamp.alpha(0.20));
         stop(p, 1, kLamp.alpha(0));
         cairo_rectangle(cr, mGlass.x, y - 21, mGlass.w, 30);
         fillWith(cr, p);
      }
      write(cr, Font::Bold, 11, kBandKeys[b], mGlass.x + 14, y, At::Left, ink);
      line(cr, dialX(0), y + 3.5, dialX(1), y + 3.5, 1, ink.alpha(on ? 0.9 : 0.25));
      const double lo = dialFrequency(b, 0), hi = dialFrequency(b, 1);
      const double minor = kTicks[b].step / kTicks[b].minor;
      for (int i = static_cast<int>(std::ceil((lo - kTicks[b].first) / minor - 1e-6));; ++i) {
         const double f = kTicks[b].first + i * minor;
         if (f > hi + 1e-6)
            break;
         const double x = dialX((f - lo) / (hi - lo));
         const bool major = i % kTicks[b].minor == 0;
         line(cr, x, y + 3.5, x, y - (major ? 2.5 : 0.0), major ? 1.3 : 0.8, ink.alpha(on ? 0.95 : 0.3));
         if (major) {
            char n[16];
            std::snprintf(n, sizeof(n), "%.0f", f);
            write(cr, Font::Serif, on ? 11.5 : 10.5, n, x, y - 5, At::Center, ink);
         }
      }
      write(cr, Font::Sans, 8, dialUnit(b), mGlass.right() - 6, y, At::Right, ink.alpha(on ? 0.8 : 0.28));
   }

   // The mask's own strip, unlit.
   rounded(cr, mMask, 5);
   set(cr, hex(0x080402, 0.8));
   cairo_fill_preserve(cr);
   set(cr, kBrass.alpha(0.25));
   cairo_set_line_width(cr, 1);
   cairo_stroke(cr);
   cairo_restore(cr);
}

void Editor::paintMask(cairo_t *cr) {
   Station st[kNumStations];
   stations(st);
   const float sel = static_cast<float>(real(kParamSelectivity));
   const double base = mMask.bottom() - 15, tall = mMask.h - 33;

   cairo_save(cr);
   rounded(cr, mMask, 5);
   cairo_clip(cr);
   // Brightness and height both say how much of the track comes through.
   constexpr double kStep = 2.0;
   for (double x = dialX(0); x < dialX(1); x += kStep) {
      const double a = receptionAt(st, static_cast<float>(dialPos(x + kStep * 0.5)), sel).amount;
      if (a < 0.004)
         continue;
      cairo_rectangle(cr, x, mMask.y, kStep + 0.3, mMask.h);
      set(cr, kLamp.alpha(0.13 * a));
      cairo_fill(cr);
      cairo_rectangle(cr, x, base - tall * a, kStep + 0.3, tall * a);
      set(cr, {1.0, 0.80 + 0.12 * a, 0.46 + 0.34 * a, 0.25 + 0.72 * a});
      cairo_fill(cr);
   }
   line(cr, mMask.x, base + 0.5, mMask.right(), base + 0.5, 1, kBrass.alpha(0.35));

   Drag part = Drag::None;
   const int over = mDragStation >= 0 ? mDragStation : mMenuKind == MenuKind::None ? stationAt(mMouseX, mMouseY, &part) : -1;
   for (int i = 0; i < kNumStations; ++i) {
      if (st[i].level <= 0.0f)
         continue;
      const double x = dialX(st[i].pos), top = base - tall * st[i].level;
      const bool lit = i == over;
      font(cr, Font::Serif, 9.5);
      const double half = 0.5 * widthOf(cr, kStationNames[i]);
      const double tx = std::min(mMask.right() - half - 4, std::max(mMask.x + half + 4, x));
      write(cr, Font::Serif, 9.5, kStationNames[i], tx, mMask.bottom() - 4, At::Center,
            lit ? hex(0xFFFFFF) : hex(0xFFE3A8).alpha(0.55 + 0.45 * st[i].level));
      disc(cr, x, top, lit ? 5.0 : 3.6, lit ? hex(0xFFFFFF) : hex(0x3A1E0C));
      cairo_arc(cr, x, top, lit ? 5.0 : 3.6, 0, 2 * M_PI);
      set(cr, hex(0xFFF2D0));
      cairo_set_line_width(cr, 1.4);
      cairo_stroke(cr);
      if (lit) {
         const double w = 0.5 * st[i].width * mScale0.w;
         for (double e : {x - w, x + w})
            line(cr, e, mMask.y + 5, e, base, 1.4, hex(0xFFFFFF, 0.55));
      }
   }
   cairo_restore(cr);
}

// Who else is on the air, in the strip under the mask.
void Editor::paintEmitters(cairo_t *cr) {
   Emitter e[kNumEmitters];
   makeEmitters(static_cast<uint32_t>(choice(kParamSeed)), choice(kParamBand), e);
   static constexpr uint32_t kLevelOf[kNumEmitterKinds] = {kParamMorse, kParamData, kParamWhistle, kParamBuzz};
   for (const Emitter &m : e) {
      const double level = real(kLevelOf[m.kind]);
      if (level <= 0.001)
         continue;
      const double x = dialX(m.pos);
      // Two rows, so neighbours stay legible: what talks, and what disturbs.
      const double y = mLane.y + (m.kind == kEmitMorse || m.kind == kEmitData ? 9 : 25);
      const Color c = kPrint.alpha(0.2 + 0.65 * level);
      set(cr, c);
      cairo_set_line_width(cr, 1.5);
      switch (m.kind) {
      case kEmitMorse:
         cairo_rectangle(cr, x - 8, y - 1, 2.2, 2.2);
         cairo_rectangle(cr, x - 3.5, y - 1, 7, 2.2);
         cairo_rectangle(cr, x + 6, y - 1, 2.2, 2.2);
         cairo_fill(cr);
         break;
      case kEmitData:
         for (int i = 0; i < 5; ++i)
            cairo_rectangle(cr, x - 7 + i * 3, y - ((m.seed >> i) & 1u ? 5 : 0), 2.2, 5);
         cairo_fill(cr);
         break;
      case kEmitWhistle: // the pitch as the needle crosses it
         cairo_move_to(cr, x - 7, y - 5);
         cairo_line_to(cr, x, y + 5);
         cairo_line_to(cr, x + 7, y - 5);
         cairo_stroke(cr);
         break;
      default:
         cairo_move_to(cr, x - 7, y + 3);
         for (int i = 0; i < 7; ++i)
            cairo_line_to(cr, x - 5.5 + i * 2, y + (i & 1 ? 4 : -4));
         cairo_stroke(cr);
         break;
      }
   }
}

void Editor::paintNeedle(cairo_t *cr) {
   const double x = dialX(mRadio.radioNeedle());
   const double top = mGlass.y + 3, bottom = mGlass.bottom() - 3;
   cairo_save(cr);
   rounded(cr, mGlass, 9);
   cairo_clip(cr);
   // Where it is going, when it is not there yet.
   const double aim = dialX(value(kParamTune));
   if (std::fabs(aim - x) > 1.5)
      line(cr, aim, mGlass.y + 3, aim, mGlass.y + 12, 2, kNeedle.alpha(0.7));
   cairo_pattern_t *p = cairo_pattern_create_linear(x - 15, 0, x + 15, 0);
   stop(p, 0, kNeedle.alpha(0));
   stop(p, 0.5, kNeedle.alpha(0.34));
   stop(p, 1, kNeedle.alpha(0));
   cairo_rectangle(cr, x - 15, top, 30, bottom - top);
   fillWith(cr, p);
   line(cr, x + 2, top, x + 2, bottom, 2, hex(0x000000, 0.45));
   line(cr, x, top, x, bottom, 2.4, kNeedle);
   line(cr, x - 0.5, top, x - 0.5, bottom, 0.8, hex(0xFFC9B8, 0.9));

   // The lamp's reflection in the glass.
   cairo_move_to(cr, mGlass.x + 90, mGlass.y);
   cairo_line_to(cr, mGlass.x + 330, mGlass.y);
   cairo_line_to(cr, mGlass.x + 190, mGlass.bottom());
   cairo_line_to(cr, mGlass.x - 50, mGlass.bottom());
   cairo_close_path(cr);
   set(cr, hex(0xFFFFFF, 0.025));
   cairo_fill(cr);
   cairo_restore(cr);
}

void Editor::paintEye(cairo_t *cr) {
   const double x = mEye.cx(), y = mEye.cy();
   constexpr double kOuter = 43.0, kInner = 13.0;
   const double shut = std::min(1.0f, std::max(0.0f, mEyeNow));
   cairo_pattern_t *p = cairo_pattern_create_radial(x, y, kInner, x, y, kOuter);
   stop(p, 0, kEyeGreen.alpha(0.95));
   stop(p, 0.7, hex(0x2FC97C, 0.85));
   stop(p, 1, hex(0x0F6B3D, 0.75));
   cairo_arc(cr, x, y, kOuter, 0, 2 * M_PI);
   fillWith(cr, p);
   // Two shadows that close as the signal grows.
   const double open = (1.0 - shut) * 0.42 * M_PI;
   if (open > 0.01)
      for (double at : {0.5 * M_PI, -0.5 * M_PI}) {
         cairo_move_to(cr, x, y);
         cairo_arc(cr, x, y, kOuter + 0.5, at - open, at + open);
         cairo_close_path(cr);
         set(cr, hex(0x06140C, 0.86));
         cairo_fill(cr);
      }
   disc(cr, x, y, kInner, hex(0x0A0C0A));
   disc(cr, x - 4, y - 4, 3, hex(0xFFFFFF, 0.14));
}

void Editor::paintKeys(cairo_t *cr) {
   const int band = choice(kParamBand);
   for (int i = 0; i < kNumBands; ++i) {
      const bool down = i == band;
      Box k = mKeys[i];
      rounded(cr, {k.x - 1.5, k.y - 1.5, k.w + 3, k.h + 4}, 4);
      set(cr, hex(0x080504));
      cairo_fill(cr);
      if (down)
         k.y += 3, k.h -= 3;
      rounded(cr, k, 3);
      cairo_pattern_t *p = cairo_pattern_create_linear(0, k.y, 0, k.bottom());
      stop(p, 0, down ? hex(0xC9B893) : hex(0xFFF7E2));
      stop(p, 0.15, down ? hex(0xCFBF9C) : kCream);
      stop(p, 1, down ? hex(0xB5A37D) : hex(0xC4B38D));
      fillWith(cr, p);
      write(cr, Font::Bold, 11.5, kBandKeys[i], k.cx(), k.cy() + 6, At::Center, hex(0x33211A));
      disc(cr, k.cx(), k.y + 7, 2.6, down ? kNeedle : hex(0x6A5742, 0.6));
   }
}

void Editor::paintControl(cairo_t *cr, const Control &c) {
   const ParamDesc &d = paramTable()[c.id];
   const bool hot = mMenuKind == MenuKind::None && mEntryKind == EntryKind::None &&
                    (mDrag == Drag::Control ? mDragId == c.id : mDrag == Drag::None && c.box.has(mMouseX, mMouseY));
   // Scan Time rules only a free scan, and nothing else of it a dial at rest.
   const bool idle = (c.id == kParamScanTime && (choice(kParamScanSync) != 0 || choice(kParamScanMode) == kScanOff)) ||
                     (c.id == kParamScanSync && choice(kParamScanMode) == kScanOff) ||
                     (c.id == kParamScanRange && (choice(kParamScanMode) == kScanOff || choice(kParamScanMode) == kScanSeek));
   const double alpha = idle ? 0.35 : 1.0;
   const double cx = c.box.cx();

   if (c.kind != Kind::Knob) {
      const Box b = {c.box.x, c.box.y + 15, c.box.w, 23};
      const bool on = c.kind == Kind::Toggle && choice(c.id) != 0;
      rounded(cr, b, 4);
      set(cr, on ? kLamp.alpha(0.24) : hex(0x0D0907, 0.9));
      cairo_fill_preserve(cr);
      set(cr, (hot ? kBrassLight : kBrass).alpha(hot ? 0.9 : 0.5 * alpha));
      cairo_set_line_width(cr, 1);
      cairo_stroke(cr);
      const bool menu = c.kind == Kind::Chip;
      write(cr, Font::Bold, 10.5, text(c.id), menu ? b.x + 8 : b.cx(), b.cy() + 4, menu ? At::Left : At::Center,
            kPrint.alpha(alpha));
      if (menu) {
         const double x = b.right() - 11, y = b.cy();
         cairo_move_to(cr, x - 4, y - 2);
         cairo_line_to(cr, x + 4, y - 2);
         cairo_line_to(cr, x, y + 3);
         set(cr, kBrass.alpha(alpha));
         cairo_fill(cr);
      }
      if (c.kind == Kind::Toggle) { // two lines: the label is longer than the switch
         write(cr, Font::Sans, 7.5, "NOISE WHEN", cx, c.box.y + 2, At::Center, kPrint.alpha(0.7));
         write(cr, Font::Sans, 7.5, "STOPPED", cx, c.box.y + 11, At::Center, kPrint.alpha(0.7));
      } else {
         write(cr, Font::Sans, 8.5, c.label, b.x + 1, c.box.y + 10, At::Left, kPrint.alpha(0.7 * alpha));
      }
      return;
   }

   const double r = c.radius, cy = c.box.y + 7 + r;
   const double t = (value(c.id) - d.min) / (d.max - d.min);
   constexpr double kFrom = 0.75 * M_PI, kSpan = 1.5 * M_PI;
   const double angle = kFrom + kSpan * t, zero = d.min < 0.0 ? kFrom + 0.5 * kSpan : kFrom;
   cairo_set_line_cap(cr, CAIRO_LINE_CAP_ROUND);
   cairo_set_line_width(cr, r > 30 ? 4 : 2.6);
   cairo_arc(cr, cx, cy, r + (r > 30 ? 6 : 4), kFrom, kFrom + kSpan);
   set(cr, kPrint.alpha(0.13 * alpha));
   cairo_stroke(cr);
   if (std::fabs(angle - zero) > 0.01) {
      cairo_arc(cr, cx, cy, r + (r > 30 ? 6 : 4), std::min(zero, angle), std::max(zero, angle));
      set(cr, kLamp.alpha((hot ? 1.0 : 0.85) * alpha));
      cairo_stroke(cr);
   }
   cairo_set_line_cap(cr, CAIRO_LINE_CAP_BUTT);
   disc(cr, cx, cy + 2, r, hex(0x000000, 0.45 * alpha));
   cairo_pattern_t *p = cairo_pattern_create_radial(cx - r * 0.4, cy - r * 0.5, r * 0.1, cx, cy, r);
   stop(p, 0, (r > 30 ? hex(0xFFF9E8) : hex(0x7A5A42)).alpha(alpha));
   stop(p, 1, (r > 30 ? hex(0xC9B791) : hex(0x2E1E15)).alpha(alpha));
   cairo_arc(cr, cx, cy, r, 0, 2 * M_PI);
   fillWith(cr, p);
   cairo_arc(cr, cx, cy, r - 0.5, 0, 2 * M_PI);
   set(cr, (hot ? kBrassLight : kBrass).alpha(0.8 * alpha));
   cairo_set_line_width(cr, 1);
   cairo_stroke(cr);
   line(cr, cx + std::cos(angle) * r * 0.42, cy + std::sin(angle) * r * 0.42, cx + std::cos(angle) * r * 0.86,
        cy + std::sin(angle) * r * 0.86, r > 30 ? 4 : 2.2, (r > 30 ? hex(0x4A2C1B) : kPrint).alpha(alpha));
   if (r > 30)
      write(cr, Font::Bold, 13, text(c.id), cx, cy + 5, At::Center, hex(0x33211A));
   const double below = cy + r + (r > 30 ? 22 : 15);
   write(cr, Font::Sans, r > 30 ? 11 : 8.5, hot && r <= 30 ? text(c.id) : c.label, cx, below, At::Center,
         (hot ? hex(0xFFE3A8) : kPrint.alpha(0.78)).alpha(hot ? 1.0 : 0.78 * alpha));
   if (r > 30) {
      write(cr, Font::Sans, 8, "TRACK", c.box.x + 4, below, At::Left, kPrint.alpha(0.5));
      write(cr, Font::Sans, 8, "RADIO", c.box.right() - 4, below, At::Right, kPrint.alpha(0.5));
   }
}

void Editor::paintTuneKnob(cairo_t *cr) {
   const double x = mTuneKnob.cx(), y = mTuneKnob.cy(), r = 62;
   disc(cr, x, y + 4, r, hex(0x000000, 0.5));
   cairo_pattern_t *p = cairo_pattern_create_linear(x - r, y - r, x + r, y + r);
   stop(p, 0, kBrassLight);
   stop(p, 0.5, kBrass);
   stop(p, 1, kBrassDark);
   cairo_arc(cr, x, y, r, 0, 2 * M_PI);
   fillWith(cr, p);
   // The knurl turns with the needle: three times round for the whole dial.
   const double turn = mRadio.radioNeedle() * 6.0 * M_PI;
   for (int i = 0; i < 72; ++i) {
      const double a = turn + i * 2 * M_PI / 72;
      line(cr, x + std::cos(a) * (r - 7), y + std::sin(a) * (r - 7), x + std::cos(a) * (r - 0.5),
           y + std::sin(a) * (r - 0.5), 1.1, hex(0x2C1B0B, 0.55));
   }
   p = cairo_pattern_create_radial(x - 18, y - 24, 4, x, y, r - 8);
   stop(p, 0, hex(0xFFFAEC));
   stop(p, 1, hex(0xC6B48D));
   cairo_arc(cr, x, y, r - 8, 0, 2 * M_PI);
   fillWith(cr, p);
   disc(cr, x + std::cos(turn - 0.5 * M_PI) * (r - 22), y + std::sin(turn - 0.5 * M_PI) * (r - 22), 7.5, hex(0x9C8659));
   disc(cr, x + std::cos(turn - 0.5 * M_PI) * (r - 22) + 0.8, y + std::sin(turn - 0.5 * M_PI) * (r - 22) + 1.2, 6.4,
        hex(0xD9C9A4));
   write(cr, Font::Sans, 11, "TUNING", x, mTuneKnob.bottom() + 14, At::Center, kPrint.alpha(0.78));

   const Box f = {x - 62, mTuneKnob.bottom() + 24, 124, 30};
   rounded(cr, f, 4);
   set(cr, hex(0x0D0907, 0.9));
   cairo_fill_preserve(cr);
   set(cr, kBrass.alpha(0.4));
   cairo_set_line_width(cr, 1);
   cairo_stroke(cr);
   char out[32];
   formatFrequency(choice(kParamBand), mRadio.radioNeedle(), out, sizeof(out));
   write(cr, Font::Serif, 15, out, f.cx(), f.cy() + 5.5, At::Center, hex(0xFFD58A));
}

void Editor::paintHeader(cairo_t *cr) {
   auto button = [&](const Box &b) {
      const bool hot = mMenuKind == MenuKind::None && b.has(mMouseX, mMouseY);
      rounded(cr, b, 4);
      set(cr, hex(0x140B06, hot ? 0.95 : 0.75));
      cairo_fill_preserve(cr);
      set(cr, kBrass.alpha(hot ? 0.95 : 0.5));
      cairo_set_line_width(cr, 1);
      cairo_stroke(cr);
   };
   for (const Box *b : {&mPrev, &mNext}) {
      button(*b);
      const double s = b == &mPrev ? -1 : 1;
      cairo_move_to(cr, b->cx() - 3 * s, b->cy() - 5);
      cairo_line_to(cr, b->cx() + 4 * s, b->cy());
      cairo_line_to(cr, b->cx() - 3 * s, b->cy() + 5);
      set(cr, kBrassLight);
      cairo_fill(cr);
   }
   button(mName);
   const int preset = mDelegate.guiCurrentPreset();
   std::string name = preset >= 0 && preset < static_cast<int>(mDelegate.guiPresets().size())
                         ? mDelegate.guiPresets()[static_cast<size_t>(preset)].name
                         : "Presets";
   if (preset >= 0 && mDelegate.guiPresetEdited())
      name += " *";
   write(cr, Font::Bold, 12, fitted(cr, Font::Bold, 12, name, mName.w - 20), mName.cx(), mName.cy() + 4.5, At::Center, kPrint);
   button(mSave);
   write(cr, Font::Bold, 10, "SAVE", mSave.cx(), mSave.cy() + 4, At::Center, kBrassLight);

   button(mEther);
   write(cr, Font::Sans, 8.5, "ETHER", mEther.cx(), mEther.y + 14, At::Center, kPrint.alpha(0.7));
   char seed[16];
   std::snprintf(seed, sizeof(seed), "%03d", choice(kParamSeed));
   write(cr, Font::Serif, 21, seed, mEther.cx(), mEther.y + 38, At::Center, hex(0xFFD58A));
}

void Editor::paintHelp(cairo_t *cr) {
   const std::string s = fitted(cr, Font::Sans, 11, helpAt(mMouseX, mMouseY), kWidth - 50);
   write(cr, Font::Sans, 11, s, 24, kHeight - 11, At::Left, hex(0xF3E2C2, 0.88));
}

// ---------------------------------------------------------------------- menus

void Editor::openMenu(MenuKind kind, std::vector<MenuItem> items, double x, double y, double w) {
   const int rows = std::min(kMenuRows, static_cast<int>(items.size()));
   const double h = rows * kMenuRow + 10;
   mMenuKind = kind;
   mMenu = std::move(items);
   mMenuBox = {std::min(x, kWidth - w - 6), y + h > kHeight - 6 ? std::max(6.0, kHeight - 6 - h) : y, w, h};
   mMenuScroll = 0;
   for (size_t i = 0; i < mMenu.size(); ++i)
      if (mMenu[i].checked)
         mMenuScroll = std::max(0, std::min(static_cast<int>(mMenu.size()) - rows, static_cast<int>(i) - rows / 2));
   mDirty = true;
}

int Editor::menuItemAt(double x, double y) const {
   if (!mMenuBox.has(x, y))
      return -1;
   const int i = static_cast<int>(std::floor((y - mMenuBox.y - 5) / kMenuRow)) + mMenuScroll;
   return i >= mMenuScroll && i < std::min(static_cast<int>(mMenu.size()), mMenuScroll + kMenuRows) ? i : -1;
}

void Editor::paintMenu(cairo_t *cr) {
   if (mMenuKind == MenuKind::None)
      return;
   rounded(cr, {mMenuBox.x + 3, mMenuBox.y + 5, mMenuBox.w, mMenuBox.h}, 6);
   set(cr, hex(0x000000, 0.45));
   cairo_fill(cr);
   rounded(cr, mMenuBox, 6);
   set(cr, hex(0x21150E));
   cairo_fill_preserve(cr);
   set(cr, kBrass.alpha(0.8));
   cairo_set_line_width(cr, 1);
   cairo_stroke(cr);
   const int over = menuItemAt(mMouseX, mMouseY);
   const int end = std::min(static_cast<int>(mMenu.size()), mMenuScroll + kMenuRows);
   for (int i = mMenuScroll; i < end; ++i) {
      const MenuItem &m = mMenu[static_cast<size_t>(i)];
      const Box b = {mMenuBox.x + 4, mMenuBox.y + 5 + (i - mMenuScroll) * kMenuRow, mMenuBox.w - 8, kMenuRow};
      if (i == over && !m.heading) {
         rounded(cr, b, 3);
         set(cr, kLamp.alpha(0.2));
         cairo_fill(cr);
      }
      if (m.checked)
         disc(cr, b.x + 9, b.cy(), 2.8, kNeedle);
      write(cr, m.heading ? Font::Bold : Font::Sans, m.heading ? 9 : 11.5,
            fitted(cr, Font::Sans, 11.5, m.heading ? caps(m.text) : m.text, b.w - 24), b.x + (m.heading ? 6 : 20),
            b.cy() + 4, At::Left, m.heading ? kBrass : kPrint);
   }
   // More above or below.
   for (int way : {-1, 1}) {
      if (way < 0 ? mMenuScroll == 0 : end == static_cast<int>(mMenu.size()))
         continue;
      const double x = mMenuBox.right() - 11, y = way < 0 ? mMenuBox.y + 9 : mMenuBox.bottom() - 9;
      cairo_move_to(cr, x - 4, y - 2 * way);
      cairo_line_to(cr, x + 4, y - 2 * way);
      cairo_line_to(cr, x, y + 3 * way);
      set(cr, kBrassLight);
      cairo_fill(cr);
   }
}

void Editor::chooseMenu(int item) {
   const MenuKind kind = mMenuKind;
   const int value = mMenu[static_cast<size_t>(item)].value;
   mMenuKind = MenuKind::None;
   mDirty = true;
   if (kind == MenuKind::Choice) {
      change(mMenuId, value);
   } else if (kind == MenuKind::Preset) {
      mDelegate.guiLoadPreset(value);
   } else if (kind == MenuKind::Station) {
      const int s = static_cast<int>(mMenuId);
      const Box at = {mMenuBox.x, mMenuBox.y, 130, 24};
      if (value == 0)
         openEntry(EntryKind::Value, stationPosParam(s), at, text(stationPosParam(s)));
      else if (value == 1)
         openEntry(EntryKind::Value, stationWidthParam(s), at, text(stationWidthParam(s)));
      else if (value == 2)
         openEntry(EntryKind::Value, stationLevelParam(s), at, text(stationLevelParam(s)));
      else if (value == 3)
         change(kParamTune, tunoize::gui::Editor::value(stationPosParam(s)));
      else
         change(stationLevelParam(s), 0.0);
   }
}

void Editor::openPresetMenu() {
   std::vector<MenuItem> items;
   std::string folder = "\n";
   const auto &presets = mDelegate.guiPresets();
   for (size_t i = 0; i < presets.size(); ++i) {
      if (presets[i].folder != folder) {
         folder = presets[i].folder;
         items.push_back({folder.empty() ? "My Presets" : folder, 0, false, true});
      }
      items.push_back({presets[i].name, static_cast<int>(i), static_cast<int>(i) == mDelegate.guiCurrentPreset(), false});
   }
   openMenu(MenuKind::Preset, std::move(items), mName.x, mName.bottom() + 3, mName.w);
}

void Editor::stepPreset(int direction) {
   const int n = static_cast<int>(mDelegate.guiPresets().size());
   if (n == 0)
      return;
   const int at = mDelegate.guiCurrentPreset();
   mDelegate.guiLoadPreset(at < 0 ? (direction > 0 ? 0 : n - 1) : (at + direction + n) % n);
   mDirty = true;
}

// ---------------------------------------------------------------- typed values

void Editor::openEntry(EntryKind kind, uint32_t id, const Box &at, const std::string &initial) {
   mEntryKind = kind;
   mEntryId = id;
   mEntry = initial;
   mEntryError.clear();
   mEntryFresh = true;
   mEntryBox = {std::max(6.0, std::min(at.x, kWidth - at.w - 6)), std::max(6.0, std::min(at.y, kHeight - 40.0)),
                at.w, at.h};
   mDelegate.guiKeyboardTaken();
   mWindow.grabKeyboard();
   mDirty = true;
}

void Editor::commitEntry() {
   const EntryKind kind = mEntryKind;
   if (kind == EntryKind::SavePreset) {
      if (!mDelegate.guiSavePreset(mEntry, mEntryError)) {
         mDirty = true;
         return; // stays open, with the reason
      }
   } else if (kind == EntryKind::Value) {
      double raw = 0.0;
      bool ok;
      if (mEntryId == kParamTune && mEntry.find('%') == std::string::npos) {
         char *end = nullptr;
         const double f = std::strtod(mEntry.c_str(), &end);
         ok = end != mEntry.c_str();
         raw = dialPosition(choice(kParamBand), f);
      } else {
         ok = paramTextToValue(paramTable()[mEntryId], mEntry.c_str(), &raw);
      }
      if (ok)
         change(mEntryId, raw);
   }
   mEntryKind = EntryKind::None;
   mDirty = true;
}

void Editor::paintEntry(cairo_t *cr) {
   if (mEntryKind == EntryKind::None)
      return;
   rounded(cr, mEntryBox, 4);
   set(cr, hex(0xF6EBD0));
   cairo_fill_preserve(cr);
   set(cr, kNeedle);
   cairo_set_line_width(cr, 1.5);
   cairo_stroke(cr);
   cairo_save(cr);
   cairo_rectangle(cr, mEntryBox.x + 4, mEntryBox.y, mEntryBox.w - 8, mEntryBox.h);
   cairo_clip(cr);
   font(cr, Font::Sans, 12);
   const double w = widthOf(cr, mEntry), y = mEntryBox.cy() + 4.5;
   const double x = mEntryBox.x + 8 - std::max(0.0, w + 20 - mEntryBox.w);
   if (mEntryFresh && !mEntry.empty()) {
      cairo_rectangle(cr, x - 2, mEntryBox.y + 4, w + 4, mEntryBox.h - 8);
      set(cr, kLamp.alpha(0.7));
      cairo_fill(cr);
   }
   write(cr, Font::Sans, 12, mEntry, x, y, At::Left, hex(0x2A1810));
   line(cr, x + w + 1.5, mEntryBox.y + 5, x + w + 1.5, mEntryBox.bottom() - 5, 1.2, hex(0x2A1810));
   cairo_restore(cr);
   if (!mEntryError.empty())
      write(cr, Font::Bold, 11, mEntryError, mEntryBox.x, mEntryBox.bottom() + 14, At::Left, hex(0xFFB09E));
}

// ---------------------------------------------------------------------- input

void Editor::endDrag() {
   if (mDrag == Drag::None)
      return;
   if (mDragStation >= 0) {
      const int s = mDragStation;
      if (mDrag == Drag::StationMove) {
         mDelegate.guiEndEdit(stationPosParam(s));
         mDelegate.guiEndEdit(stationLevelParam(s));
      } else {
         mDelegate.guiEndEdit(stationWidthParam(s));
      }
   } else {
      mDelegate.guiEndEdit(mDragId);
   }
   mDrag = Drag::None;
   mDragStation = -1;
   mDirty = true;
}

void Editor::onMouseDown(const MouseEvent &e) {
   std::lock_guard<std::recursive_mutex> lock(mLock);
   mDirty = true;
   mMouseX = mLastX = e.x;
   mMouseY = mLastY = e.y;
   endDrag();
   const double t = now();
   const bool twice = e.button == 1 && t - mClickTime < 0.35 && std::fabs(e.x - mClickX) < 4 && std::fabs(e.y - mClickY) < 4;
   mClickTime = twice || e.button != 1 ? -1.0 : t;
   mClickX = e.x;
   mClickY = e.y;

   if (mEntryKind != EntryKind::None) {
      if (mEntryBox.has(e.x, e.y)) {
         mEntryFresh = false;
         return;
      }
      mEntryKind = EntryKind::None;
   }
   if (mMenuKind != MenuKind::None) {
      const int i = menuItemAt(e.x, e.y);
      if (i >= 0 && !mMenu[static_cast<size_t>(i)].heading)
         chooseMenu(i);
      else if (!mMenuBox.has(e.x, e.y))
         mMenuKind = MenuKind::None;
      return;
   }

   if (mPrev.has(e.x, e.y))
      return stepPreset(-1);
   if (mNext.has(e.x, e.y))
      return stepPreset(1);
   if (mName.has(e.x, e.y))
      return openPresetMenu();
   if (mSave.has(e.x, e.y))
      return openEntry(EntryKind::SavePreset, 0, mName, mDelegate.guiSuggestedPresetName());

   auto startDrag = [&](Drag kind, uint32_t id) {
      mDrag = kind;
      mDragId = id;
      mDragValue = value(id);
      mDelegate.guiBeginEdit(id);
   };

   for (int i = 0; i < kNumBands; ++i)
      if (mKeys[i].has(e.x, e.y))
         return change(kParamBand, i);

   if (mEther.has(e.x, e.y)) {
      // A click is another night; a drag from here chooses one.
      if (e.button == 3)
         return openEntry(EntryKind::Value, kParamSeed, {mEther.x, mEther.y + 16, mEther.w, 24}, text(kParamSeed));
      mDragOffset = 0.0;
      return startDrag(Drag::Control, kParamSeed);
   }

   if (const Control *c = controlAt(e.x, e.y)) {
      const ParamDesc &d = paramTable()[c->id];
      if (e.mods & ModCtrl)
         return change(c->id, d.def);
      if (c->kind == Kind::Toggle)
         return change(c->id, choice(c->id) ? 0 : 1);
      if (c->kind == Kind::Chip) {
         std::vector<MenuItem> items;
         for (uint32_t i = 0; i < d.enumCount; ++i)
            items.push_back({d.enumNames[i], static_cast<int>(i), static_cast<int>(i) == choice(c->id), false});
         mMenuId = c->id;
         return openMenu(MenuKind::Choice, std::move(items), c->box.x, c->box.bottom() + 1, std::max(c->box.w, 118.0));
      }
      if (twice || e.button == 3)
         return openEntry(EntryKind::Value, c->id, {c->box.cx() - 38, c->box.bottom() - 22, 76, 22}, text(c->id));
      return startDrag(Drag::Control, c->id);
   }

   Drag part = Drag::None;
   const int s = stationAt(e.x, e.y, &part);
   if (s >= 0) {
      if (e.button == 3) {
         mMenuId = static_cast<uint32_t>(s);
         return openMenu(MenuKind::Station,
                         {{kStationNames[s], 0, false, true}, {"Position...", 0}, {"Width...", 1}, {"Level...", 2}, {"Tune to it", 3}, {"Remove", 4}},
                         e.x, e.y, 130);
      }
      mDrag = part;
      mDragStation = s;
      mDragOffset = value(stationPosParam(s)) - (e.x - mScale0.x) / mScale0.w;
      mDragValue = value(stationLevelParam(s));
      if (part == Drag::StationMove) {
         mDelegate.guiBeginEdit(stationPosParam(s));
         mDelegate.guiBeginEdit(stationLevelParam(s));
      } else {
         mDelegate.guiBeginEdit(stationWidthParam(s));
      }
      return;
   }
   if (mMask.has(e.x, e.y) && twice) {
      for (int i = 0; i < kNumStations; ++i)
         if (value(stationLevelParam(i)) <= 0.0) {
            change(stationPosParam(i), dialPos(e.x));
            change(stationWidthParam(i), 7.0);
            change(stationLevelParam(i), 1.0);
            return;
         }
      return;
   }
   if (mTuneKnob.has(e.x, e.y)) {
      if (e.mods & ModCtrl)
         return change(kParamTune, paramTable()[kParamTune].def);
      if (twice || e.button == 3)
         return openEntry(EntryKind::Value, kParamTune, {mTuneKnob.cx() - 62, mTuneKnob.bottom() + 26, 124, 26}, text(kParamTune));
      return startDrag(Drag::TuneKnob, kParamTune);
   }
   if (mGlass.has(e.x, e.y) && e.button == 1) {
      startDrag(Drag::Tune, kParamTune);
      mDelegate.guiSetParam(kParamTune, dialPos(e.x));
   }
}

void Editor::onMouseMove(const MouseEvent &e) {
   std::lock_guard<std::recursive_mutex> lock(mLock);
   const double dx = e.x - mLastX, dy = e.y - mLastY;
   mMouseX = mLastX = e.x;
   mMouseY = mLastY = e.y;
   mDirty = true;
   const double fine = e.mods & ModShift ? 0.1 : 1.0;
   switch (mDrag) {
   case Drag::None: break;
   case Drag::Control: {
      const ParamDesc &d = paramTable()[mDragId];
      mDragValue = std::min(d.max, std::max(d.min, mDragValue - dy * fine * (d.max - d.min) / 200.0));
      mDragOffset += std::fabs(dy);
      mDelegate.guiSetParam(mDragId, d.kind == ParamKind::Stepped ? std::floor(mDragValue + 0.5) : mDragValue);
      break;
   }
   case Drag::TuneKnob:
      mDragValue = std::min(1.0, std::max(0.0, mDragValue + (dx - dy) * fine / 700.0));
      mDelegate.guiSetParam(kParamTune, mDragValue);
      break;
   case Drag::Tune: mDelegate.guiSetParam(kParamTune, dialPos(e.x)); break;
   case Drag::StationMove: {
      const double pos = (e.x - mScale0.x) / mScale0.w + mDragOffset;
      mDragValue = std::min(1.0, std::max(0.0, mDragValue - dy * fine / (mMask.h - 33)));
      mDelegate.guiSetParam(stationPosParam(mDragStation), std::min(1.0, std::max(0.0, pos)));
      // Never quite gone while it is held, or there would be nothing to hold.
      mDelegate.guiSetParam(stationLevelParam(mDragStation), std::max(0.02, mDragValue));
      break;
   }
   default: {
      const double half = std::fabs(e.x - dialX(value(stationPosParam(mDragStation)))) / mScale0.w;
      const ParamDesc &d = paramTable()[stationWidthParam(mDragStation)];
      mDelegate.guiSetParam(d.id, std::min(d.max, std::max(d.min, 200.0 * half)));
      break;
   }
   }
}

void Editor::onMouseUp(const MouseEvent &e) {
   std::lock_guard<std::recursive_mutex> lock(mLock);
   mMouseX = e.x;
   mMouseY = e.y;
   if (mDrag == Drag::Control && mDragId == kParamSeed && mDragOffset < 2.0) {
      // Any other number than this one.
      const int at = choice(kParamSeed);
      const uint32_t h = hash32(static_cast<uint32_t>(now() * 1000.0) ^ static_cast<uint32_t>(at));
      mDelegate.guiSetParam(kParamSeed, 1 + (at - 1 + 1 + static_cast<int>(h % 998u)) % 999);
   }
   if (mDrag == Drag::StationMove && mDragValue < 0.02) // dragged down to nothing
      mDelegate.guiSetParam(stationLevelParam(mDragStation), 0.0);
   endDrag();
   mDirty = true;
}

void Editor::onMouseWheel(const MouseEvent &e) {
   std::lock_guard<std::recursive_mutex> lock(mLock);
   mDirty = true;
   if (mEntryKind != EntryKind::None || mDrag != Drag::None)
      return;
   if (mMenuKind != MenuKind::None) {
      const int last = std::max(0, static_cast<int>(mMenu.size()) - kMenuRows);
      mMenuScroll = std::min(last, std::max(0, mMenuScroll - static_cast<int>(std::copysign(3.0f, e.wheel))));
      return;
   }
   const double fine = e.mods & ModShift ? 0.1 : 1.0;
   auto nudge = [&](uint32_t id, double by) {
      const ParamDesc &d = paramTable()[id];
      change(id, std::min(d.max, std::max(d.min, value(id) + by)));
   };
   const int s = stationAt(e.x, e.y, nullptr);
   if (s >= 0)
      return nudge(stationWidthParam(s), e.wheel * fine);
   if (mEther.has(e.x, e.y))
      return nudge(kParamSeed, e.wheel);
   if (const Control *c = controlAt(e.x, e.y)) {
      const ParamDesc &d = paramTable()[c->id];
      if (c->kind == Kind::Knob)
         return nudge(c->id, e.wheel * fine * (d.max - d.min) * 0.02);
      return nudge(c->id, c->kind == Kind::Chip ? -std::copysign(1.0, e.wheel) : std::copysign(1.0, e.wheel));
   }
   if (mGlass.has(e.x, e.y) || mTuneKnob.has(e.x, e.y))
      nudge(kParamTune, e.wheel * fine * 0.005);
}

void Editor::onMouseLeave() {
   std::lock_guard<std::recursive_mutex> lock(mLock);
   if (mDrag == Drag::None)
      mMouseX = mMouseY = -1.0;
   mDirty = true;
}

bool Editor::onKey(const KeyEvent &e) {
   std::lock_guard<std::recursive_mutex> lock(mLock);
   if (mEntryKind == EntryKind::None) {
      if (mMenuKind == MenuKind::None || e.keysym != key::Escape)
         return false;
      mMenuKind = MenuKind::None;
      mDirty = true;
      return true;
   }
   mDirty = true;
   if (e.keysym == key::Escape) {
      mEntryKind = EntryKind::None;
   } else if (e.keysym == key::Return || e.keysym == key::KP_Enter) {
      commitEntry();
   } else if (e.keysym == key::BackSpace || e.keysym == key::Delete) {
      if (mEntryFresh)
         mEntry.clear();
      while (!mEntry.empty() && (mEntry.back() & 0xC0) == 0x80)
         mEntry.pop_back();
      if (!mEntry.empty())
         mEntry.pop_back();
      mEntryFresh = false;
   } else if (e.keysym == key::Left || e.keysym == key::Right || e.keysym == key::End) {
      mEntryFresh = false; // keep what is there and add to it
   } else if (!e.text.empty() && static_cast<unsigned char>(e.text[0]) >= 0x20 && !(e.mods & ModCtrl)) {
      if (mEntryFresh)
         mEntry.clear();
      mEntryFresh = false;
      if (mEntry.size() < 80)
         mEntry += e.text;
   }
   return true;
}

// ------------------------------------------------------------------ for tests

void Editor::press(float x, float y, int button, unsigned mods) {
   MouseEvent e;
   e.x = x;
   e.y = y;
   e.button = button;
   e.mods = mods;
   onMouseDown(e);
}
void Editor::drag(float x, float y, unsigned mods) {
   MouseEvent e;
   e.x = x;
   e.y = y;
   e.mods = mods;
   onMouseMove(e);
}
void Editor::release(float x, float y) {
   MouseEvent e;
   e.x = x;
   e.y = y;
   e.button = 1;
   onMouseUp(e);
}
void Editor::wheel(float x, float y, float notches) {
   MouseEvent e;
   e.x = x;
   e.y = y;
   e.wheel = notches;
   onMouseWheel(e);
}
bool Editor::type(const std::string &text, unsigned keysym) {
   KeyEvent e;
   e.text = text;
   e.keysym = keysym;
   return onKey(e);
}

} // namespace tunoize::gui

namespace tunoize {
Gui *createGui(GuiDelegate &delegate, const RadioView &radio) { return new gui::Editor(delegate, radio); }
} // namespace tunoize
