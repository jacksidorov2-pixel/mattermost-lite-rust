# Third-party emoji graphics

Mattermost Lite includes the **Twemoji** emoji graphics set, distributed by the
`twemoji-assets` Rust crate (PNG assets 72×72 pixels, rendered at 36×36 pixels).
The assets are bundled into the Windows executable so standard emoji do not
need network access and do not depend on installed Windows color-emoji fonts.

- **Twemoji graphics:** Copyright (c) Twitter, Inc. and other contributors.
- **Source:** https://github.com/jdecked/twemoji
- **Asset crate:** https://github.com/cptpiepmatz/twemoji-assets
- **Graphics license:** Creative Commons Attribution 4.0 International (CC BY 4.0):
  https://creativecommons.org/licenses/by/4.0/
- **Modifications:** Twemoji PNGs are resized to 36×36 pixels when uploaded to
  the local egui texture cache. Original art is otherwise unmodified.
- **Rust crate source license:** MIT (see source repository).

These acknowledgments apply only to third-party color emoji assets, not to
custom emojis uploaded by Mattermost server users. Custom emojis remain the
property of their respective creators/rights holders and are loaded from
the authenticated Mattermost server according to server policy.

Cache usage is bounded; at most 384 decoded 36px emoji textures are retained
and no standard emoji image is downloaded from the Internet at runtime.
