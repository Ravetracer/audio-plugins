# Patched third-party crates

Crates from crates.io that Ferrozyn builds with local changes, wired in
through `[patch.crates-io]` in the workspace `Cargo.toml`. Each folder is
the published crate unchanged except for the patches listed here, which
are kept in `patches/` as diffs against the published source.

## baseview 0.4.2 (MIT OR Apache-2.0)

The window layer under AURA's editor. Both patches touch the X11 backend
only.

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

To update baseview: copy the new published source over the folder and
apply the patches again (`patch -p1 -d third_party/baseview < ...`),
dropping any that upstream has made unnecessary.
