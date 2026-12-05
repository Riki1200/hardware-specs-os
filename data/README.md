# Identifier databases

Copies of `pci.ids` and `usb.ids` from the hwdata project, embedded in the binary so the program has no
runtime dependencies. When the system ships its own copy in `/usr/share/hwdata` (or `/usr/share/misc`),
that copy is preferred because it is usually newer.

- `pci.ids`: <https://pci-ids.ucw.cz>, distributable under GPL-2.0-or-later **or** BSD-3-Clause.
- `usb.ids`: <http://www.linux-usb.org/usb-ids.html>, same dual license as `pci.ids`.

This project uses both files under the BSD-3-Clause option.
