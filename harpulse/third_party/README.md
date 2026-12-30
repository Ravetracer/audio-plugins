# Patched third-party crates

Crates that Harpulse builds with local changes, wired in through the
`[patch]` sections of the workspace `Cargo.toml`. Each folder is
the published crate unchanged except for the patches listed here, which
are kept in `patches/` as diffs against the published source.

## baseview 0.4.2 (MIT OR Apache-2.0)

The window layer under AURA's editor. The first two patches are Ferrozyn's; a
fix there belongs here too. The first four touch the X11 backend only.

- `baseview-0001-join-window-thread-on-close.patch`: dropping a window
  stopped its thread's event loop and then sent it a `Show` request to
  wait on; the stopped loop never answered, so the drop returned without
  joining the thread. The window was then torn down (Slint component, GL
  context, EGL display, the driver's library) after the host's
  `gui.destroy` had returned, racing whatever the host did next. A host
  that exited or unloaded the plugin at that moment crashed; the
  self-test's editor host segfaulted at exit in about one run in five.
  The drop now joins the thread.
- `baseview-0002-release-egl-context-before-destroy.patch`: the EGL
  context was destroyed while still current on the window thread, which
  EGL defers, so `eglTerminate` released nothing either. With Mesa's
  llvmpipe every editor open left a screen and 32 threads behind. The
  context is now released before it is destroyed.

- `baseview-0003-keep-the-pointer-while-a-button-is-held.patch`: X11 reports
  that the pointer left the window even while a button is held and the
  window still gets its motion. Passed on, that ended every drag at the
  window's edge: a knob stopped there, and the resize grip lost the pointer
  as soon as it got ahead of the window. Ferrozyn does not have this one yet.
- `baseview-0004-shift-from-pointer-events.patch`: AURA drops the modifiers of
  pointer events, and Slint learns of Shift from key events only. Those come only
  while the window has the keyboard, which in a host it often does not, so
  Shift-drags were not fine. A change of Shift that a pointer event reports is now
  passed on as a key. Ferrozyn does not have this one yet.
- `baseview-0005-windows-and-macos.patch`: the same two on the other systems
  (Shift from pointer events in `platform/shift.rs`; a drag goes on outside the
  window). On Windows also: a window that loses the pointer to another no longer
  takes it back, which ended every drag and drop as it began. On macOS also: a press says where it is, or the first click into a
  window that is not the key one lands where the pointer last was; and before
  macOS 14, which has no display link for views, a timer draws the frames
  instead of a crash. Ferrozyn does not have this one yet.

## lx-aura-clap 0.18.3 (GPL-3.0-or-later)

AURA's CLAP layer, from the revision the workspace is pinned to.

- `aura-clap-0001-more-events-in-a-block.patch`: a block with more than 8192 events is
  refused. clap-validator sends every parameter 52 times in one, so 157 parameters were
  the most a plugin could have, and Harpulse has 158 since 0.10.0. Now it is 16384.

## lx-aura-vst3 0.18.3 (GPL-3.0-or-later)

AURA's VST3 layer, from the revision the workspace is pinned to.

- `aura-vst3-0001-calls-into-the-host.patch`: the editor called the host from its
  own thread, which VST3 does not allow, and could not ask for another window size
  or say that a preset had changed the parameters. The calls now wait in a queue
  that is emptied on the host's main thread (on Linux by a timer of its run loop),
  a new size goes through `IPlugFrame::resizeView`, and loaded parameters through
  `restartComponent`. On macOS the module exports `bundleEntry` and `bundleExit`
  in the case hosts look for.
- `aura-vst3-0002-read-all-of-a-state.patch`: a state was cut off, and so refused, when
  the host handed it out in pieces smaller than asked for. Ferrozyn has this one too.

## lx-aura-baseview 0.18.3 (MIT)

AURA's window around Slint, from the same revision.

- `aura-baseview-0001-pass-paste-on-as-a-key.patch`: Ctrl+V never arrived as a key.
  The window pressed Ctrl+A and typed the clipboard's text instead, whatever had the
  focus, so a pattern could not be pasted with it, and in the rain it would have
  selected everything. The key is now passed on, one frame later as before; text
  fields paste by themselves.

To update a crate: copy the new published source over its folder and
apply its patches again (`patch -p1 -d third_party/<crate> < ...`),
dropping any that upstream has made unnecessary.
