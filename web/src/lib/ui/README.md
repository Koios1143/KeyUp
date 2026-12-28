Shared components. Pages should use these first instead of building the same thing again; add missing ones to the page's own folder first.
Button (primary/soft/ghost/danger), IconButton, Slider, Segmented, Stepper, Toggle, Field, Sheet (right or bottom panel, or centered dialog), Toasts, Empty, Avatar, Cover, Rank. The formatting functions are in format.ts.

ProfileCard (singer card): `{ profile, layout?, size?: sm|md|lg|stage, color?, score?: {total, rank} }`. `size` sets the width; to fill the container, use `:global(.card) { width: 100% }`. The font size scales with the card width. The functions for the background image, cropping, badges and color scales are in `card/`; they are all pure functions, and the share image uses the same ones.
