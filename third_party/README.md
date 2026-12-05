# Third-party sources

## smithay

`smithay/` is smithay 0.7.0 as published on crates.io (MIT, see
`smithay/LICENSE.txt`; `Cargo.lock` of the crate left out), with one change
backported from upstream:

- ed563d93679f "wlr_layer, session_lock: skip the pre-commit hook once the
  role object is destroyed" (the wlr_layer part), in
  `src/wayland/shell/wlr_layer/handlers.rs`. After a client destroyed a
  `zwlr_layer_surface_v1`, its reset state still went through the size check
  on the next commit of the `wl_surface`, and the compositor disconnected the
  client with "width 0 requested without setting left and right anchors".
  Qt hides a layer-shell window this way (destroy the layer surface, then
  attach no buffer and commit).

The workspace uses it through `[patch.crates-io]`. It goes away with the
first smithay release that contains the change.
