// SPDX-License-Identifier: GPL-3.0-only
//! Bundles the CSS and icons into the window's binary.

fn main() {
    glib_build_tools::compile_resources(&["data"], "data/resources.gresource.xml", "ntfyctrl.gresource");
}
