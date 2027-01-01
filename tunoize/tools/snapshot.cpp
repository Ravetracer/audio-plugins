// Paints Tunoize's window without a display, and works it without a mouse.
//
//   tunoize-snapshot out.png [--preset KEY] [--scale 1.5] [--needle 0.4]
//                    [--click x,y] [--hover x,y]
//   tunoize-snapshot --selftest

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>

#include "gui/Editor.h"
#include "gui/Keys.h"
#include "presetlibrary.h"
#include "presets_generated.h"
#include "tunoize.h"

using namespace tunoize;

namespace {

class Radio : public GuiDelegate, public RadioView {
public:
   Radio() {
      for (uint32_t i = 0; i < kNumParams; ++i)
         v[i] = paramTable()[i].def;
      presets = presetLibrary();
   }
   double guiParamValue(uint32_t id) const override { return v[id]; }
   void guiBeginEdit(uint32_t) override { ++open; }
   void guiSetParam(uint32_t id, double x) override {
      outside = outside || open <= 0 || x < paramTable()[id].min - 1e-9 || x > paramTable()[id].max + 1e-9;
      v[id] = x;
   }
   void guiEndEdit(uint32_t) override { --open; }
   void guiOutputPeaks(float &l, float &r) const override { l = r = 0; }
   uint32_t guiVoiceCount() const override { return 0; }
   uint32_t guiVoiceLimit() const override { return 0; }
   const std::vector<GuiPreset> &guiPresets() const override { return presets; }
   int guiCurrentPreset() const override { return current; }
   bool guiPresetEdited() const override { return false; }
   void guiLoadPreset(int i) override {
      current = i;
      PresetData d;
      std::string error;
      const char *text = factoryPresetText(presets[static_cast<size_t>(i)].loadKey);
      if (!text || !parsePreset(text, std::strlen(text), d, error))
         return;
      for (uint32_t k = 0; k < kNumParams; ++k)
         v[k] = paramTable()[k].def;
      for (const auto &kv : d.values)
         v[kv.first] = kv.second;
   }
   std::string guiSuggestedPresetName() const override { return "New Radio"; }
   bool guiSavePreset(const std::string &name, std::string &error) override {
      saved = name;
      error = name.empty() ? "no name" : "";
      return !name.empty();
   }
   float radioNeedle() const override { return needle >= 0 ? needle : static_cast<float>(v[kParamTune]); }
   float radioReception() const override {
      Station st[kNumStations];
      for (int i = 0; i < kNumStations; ++i) {
         st[i].pos = static_cast<float>(v[stationPosParam(i)]);
         st[i].width = static_cast<float>(v[stationWidthParam(i)] * 0.01);
         st[i].level = static_cast<float>(v[stationLevelParam(i)]);
      }
      return receptionAt(st, radioNeedle(), static_cast<float>(v[kParamSelectivity])).amount;
   }

   double v[kNumParams];
   std::vector<GuiPreset> presets;
   int current = -1, open = 0;
   bool outside = false;
   float needle = -1.0f;
   std::string saved;
};

int gFail = 0;
void check(bool ok, const char *what) {
   std::printf("%s  %s\n", ok ? "PASS" : "FAIL", what);
   gFail += !ok;
}

int selftest() {
   Radio r;
   gui::Editor e(r, r);
   // The dial runs from x 98 to 856, the mask from y 176 to 268 with its floor at 253.
   auto x = [](double pos) { return static_cast<float>(98.0 + pos * 758.0); };
   const int s2 = 1; // station 2 of the defaults: 0.34, 9 %, full
   auto pos = [&](int s) { return r.v[stationPosParam(s)]; };
   auto width = [&](int s) { return r.v[stationWidthParam(s)]; };
   auto level = [&](int s) { return r.v[stationLevelParam(s)]; };
   auto close = [](double a, double b, double tol) { return std::fabs(a - b) < tol; };

   e.press(x(0.5), 100);
   check(close(r.v[kParamTune], 0.5, 0.01), "a click on the scales tunes there");
   e.drag(x(0.75), 100);
   e.release(x(0.75), 100);
   check(close(r.v[kParamTune], 0.75, 0.01), "a drag scrubs");

   e.press(x(0.34), 220);
   e.drag(x(0.44), 220 + 29.5f);
   e.release(x(0.44), 220 + 29.5f);
   check(close(pos(s2), 0.44, 0.005) && close(level(s2), 0.5, 0.03), "a station moves, and down is fainter");
   e.press(x(0.44 + 0.045) - 1.0f, 220);
   e.drag(x(0.54), 220);
   e.release(x(0.54), 220);
   check(close(width(s2), 20.0, 1.0) && close(pos(s2), 0.44, 0.005), "its edge makes it wider");
   e.wheel(x(0.44), 220, -1);
   check(close(width(s2), 19.0, 1.0), "the wheel narrower");

   const float gap = x(0.26);
   e.press(gap, 200);
   e.release(gap, 200);
   e.press(gap, 200);
   e.release(gap, 200);
   check(close(pos(5), 0.26, 0.01) && close(level(5), 1.0, 1e-6), "a double click adds a station");
   e.press(gap, 200);
   e.drag(gap, 420);
   e.release(gap, 420);
   check(level(5) == 0.0, "dragging it off the bottom removes it");

   // The Static knob: first of the noise row.
   const double before = r.v[kParamStatic];
   e.press(221, 428);
   e.drag(221, 408);
   e.release(221, 408);
   check(close(r.v[kParamStatic], before + 0.1, 0.001), "a knob turns");
   e.press(221, 428, 1, gui::ModCtrl);
   check(close(r.v[kParamStatic], paramTable()[kParamStatic].def, 1e-9), "Ctrl-click resets it");
   e.press(221, 428, 3);
   e.type("2");
   e.type("5");
   e.type("", gui::key::Return);
   check(close(r.v[kParamStatic], 0.25, 1e-6), "a typed value is taken");
   check(!e.type("x"), "and the keyboard given back");

   e.press(182 + 2 * 72 + 30, 360);
   e.release(182 + 2 * 72 + 30, 360);
   check(r.v[kParamBand] == kBandFM, "a band key changes the band");
   e.press(540, 365);
   e.release(540, 365);
   e.press(540, 326 + 12 + 41 + 5 + 30);
   e.release(540, 414);
   check(r.v[kParamScanMode] == kScanSweep, "a menu chooses");
   const double seed = r.v[kParamSeed];
   e.press(960, 260);
   e.release(960, 260);
   check(r.v[kParamSeed] != seed, "the ether changes with a click");
   e.press(670, 25);
   e.release(670, 25);
   check(r.current == 0, "the next preset loads");
   e.press(710, 25);
   e.release(710, 25);
   e.type("My Radio");
   e.type("", gui::key::Return);
   check(r.saved == "My Radio", "and one is saved by name");
   check(r.open == 0 && !r.outside, "every edit was inside a gesture, in range, and every gesture ended");

   cairo_surface_t *s = cairo_image_surface_create(CAIRO_FORMAT_RGB24, e.kWidth, e.kHeight);
   cairo_t *cr = cairo_create(s);
   e.paintTo(cr, e.kWidth, e.kHeight);
   // The fastest of five tries: others share the machine this runs on.
   double ms = 1.0e9;
   for (int round = 0; round < 5; ++round) {
      const auto t0 = std::chrono::steady_clock::now();
      for (int i = 0; i < 10; ++i) {
         r.needle = static_cast<float>(round * 10 + i) / 50.0f;
         e.paintTo(cr, e.kWidth, e.kHeight);
      }
      ms = std::min(ms, std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count() * 100.0);
   }
   cairo_destroy(cr);
   cairo_surface_destroy(s);
   std::printf("      a frame takes %.1f ms\n", ms);
   check(ms < 15.0, "the needle is cheap to move");
   std::printf("\n%d failed\n", gFail);
   return gFail ? 1 : 0;
}

} // namespace

int main(int argc, char **argv) {
   if (argc > 1 && !std::strcmp(argv[1], "--selftest"))
      return selftest();
   if (argc < 2) {
      std::fprintf(stderr, "usage: tunoize-snapshot out.png [options] | --selftest\n");
      return 2;
   }
   Radio r;
   gui::Editor e(r, r);
   double scale = 1.0;
   for (int i = 2; i + 1 < argc; i += 2) {
      const std::string a = argv[i], b = argv[i + 1];
      const float x = static_cast<float>(std::atof(b.c_str()));
      const size_t comma = b.find(',');
      const float y = comma == std::string::npos ? 0.0f : static_cast<float>(std::atof(b.c_str() + comma + 1));
      if (a == "--scale")
         scale = x;
      else if (a == "--needle")
         r.needle = x;
      else if (a == "--preset") {
         for (size_t k = 0; k < r.presets.size(); ++k)
            if (r.presets[k].loadKey == b)
               r.guiLoadPreset(static_cast<int>(k));
      } else if (a == "--click") {
         e.press(x, y);
         e.release(x, y);
      } else if (a == "--hover")
         e.drag(x, y);
   }
   const int w = static_cast<int>(e.kWidth * scale + 0.5), h = static_cast<int>(e.kHeight * scale + 0.5);
   cairo_surface_t *s = cairo_image_surface_create(CAIRO_FORMAT_RGB24, w, h);
   cairo_t *cr = cairo_create(s);
   cairo_scale(cr, scale, scale);
   e.settle();
   e.paintTo(cr, w, h);
   cairo_destroy(cr);
#if CAIRO_HAS_PNG_FUNCTIONS
   const bool ok = cairo_surface_write_to_png(s, argv[1]) == CAIRO_STATUS_SUCCESS;
#else
   const bool ok = false; // the Windows Cairo is built without PNG; --selftest still runs
#endif
   cairo_surface_destroy(s);
   return ok ? 0 : 1;
}
