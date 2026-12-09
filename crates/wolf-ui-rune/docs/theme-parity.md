# Theme parity — Dioxus (`crates/wolf-ui`) → Rune (`crates/wolf-ui-rune`)

This is the token-by-token mapping between the shipped Dioxus + WebKitGTK app and the Rune
rewrite. The source of truth on the Dioxus side is
[`crates/wolf-ui/tailwind.css`](../../wolf-ui/tailwind.css) (`@theme`, `@theme inline` and `:root`)
plus the Tailwind class strings under [`crates/wolf-ui/src`](../../wolf-ui/src). The Rune side is
[`src/theme.rs`](../src/theme.rs); every public token there names the Tailwind class it mirrors.

"Before" is `theme.rs` at the parent of the token-parity commit; "after" is this branch.

## The scaling rule (read this first)

**Rune lays the app out on a 1920×1080 design canvas and fits it to the screen.** Every token in
`theme.rs` is in design points. `theme::apply` (once, at the root view) sets Rune's page zoom
(`Cx::zoom`) so the device pixels per point are `theme::ui_scale(physical window)`:

```text
ui_scale = clamp(min(long side / 1920, short side / 1080), 1, 4)
```

| stream | scale | canvas (points) | what the player sees |
| --- | ---: | --- | --- |
| 1280×720, 1280×800, 1600×900 | 1 | the window | design sizes, the `sm:`/`md:` layouts (never below 1 px per point) |
| 1920×1080 | 1 | 1920×1080 | the design |
| 2560×1440 | 4/3 | 1920×1080 | the 1080p screen, sharper |
| 3840×2160 | 2 | 1920×1080 | the 1080p screen, sharper |
| 2560×1080, 3440×1440, 5120×1440 | 1, 4/3, 4/3 | 2560/2580/3840×1080 | 1080p type height, more columns |
| 2400×1080 phone (landscape or portrait) | 1 | 2400×1080 / 1080×2400 | design sizes |
| 2560×1600, 2732×2048 tablets | 4/3, 1.42 | 1920×1200, 1920×1440 | 1080p type width, more rows |

**Why this differs from Dioxus.** The Dioxus app has no viewport scale: `tailwind.css` never sets
`html { font-size }`, so its 16 px root font is the same at 1280×720 and 3840×2160 and only a few
breakpoint classes (`xl:` 2560, `2xl:` 3840) grow anything. On a 4K TV that made type a quarter
of the area it has at 1080p, unreadable from the couch. The Rune app keeps Dioxus's sizes *at
1080p* (the measurements below) and keeps their share of the screen at every resolution.

Consequences:

- `cx.window_size()`, element rects, pointer positions and `cx.env().scale` are all in zoomed
  design points, so layout, focus geometry and hit-testing have no per-resolution code. Image
  decodes read `cx.env().scale` and land at the panel's real pixels (4K covers decode at 2×).
- `theme::bp` keeps only `sm:`/`md:`/`lg:`. They switch layouts for narrow canvases. `xl:`/`2xl:`
  are gone: a 16:9 screen is 1920 points wide at any resolution, and only ultrawides are wider.
- The rule reads physical pixels, so a window scale (a HiDPI desktop, the snapshot harness's
  default device scale 2 or `--scale`) gives the same layout as a window of the same pixel size at
  scale 1: `--size 1920x1080 --scale 2` matches `--size 3840x2160 --scale 1`.
- A resolution change mid-session re-runs the view at the new zoom in the same commit; focus is
  keyed and survives (`integration_tests::resizing_mid_session_rescales_and_keeps_focus`).

Measurements that establish the 1080p sizes (from `docs/images/profiles.png`, a 1920×1080
capture of the Dioxus app):

- "Who's playing?" is 72 px and its ink box is 500×67 px — `md:text-7xl` at 1920, not
  `text-6xl × 1.2`.
- Persona cards are 352×470 px — `22rem` at `sm`/`md`, aspect `3/4` (352 / 3 × 4 = 469.3).
- Persona names are `text-4xl` = 36 px (cap/ascender ink 25 px).
- The footer is `h-14` = 56 px.
- App-card titles and body copy are the same 24/16 px at 1920 as at 1280.

Responsive values belong to the token, not the caller:

```rust
use crate::theme::type_;
text("Who's playing?").font(type_::profile_page_title(width)); // 48 / 60 / 72
text("Applications").font(type_::section_page_title(width));   // 36 / 48
let track = theme::card_width_for(width, content, 5, items);    // auto-fit aware
let pad = theme::bp::at(width, 24.0, 64.0, 64.0, 64.0);          // base / sm / md / lg
```

## Colours

Rune stores colours linear (`rune::Color`) with straight alpha; the app blends in sRGB. The CSS
column is the vendor value from `tailwind.css` or Tailwind v4's palette. A missing "before" row
means the token did not exist.

| Rune token (`palette()`) | Dioxus source | before | after |
| --- | --- | --- | --- |
| `background` | `--background` | `oklch(0 0 0)` | same |
| `foreground` | `--foreground` | `oklch(0.985 0 0)` | same |
| `card` | `--card` | `oklch(0.13 0 0)` | same |
| `card_foreground` | `--card-foreground` | `oklch(0.985 0 0)` | same |
| `primary` | `--primary` | `oklch(0.985 0 0)` | same |
| `primary_foreground` | `--primary-foreground` | `oklch(0.08 0 0)` | same |
| `secondary` | `--secondary` | `oklch(0.2 0 0)` | same |
| `secondary_foreground` | `--secondary-foreground` / `text-secondary-foreground` | — | `oklch(0.985 0 0)` |
| `muted` | `--muted` | `oklch(0.18 0 0)` | same |
| `muted_foreground` | `--muted-foreground` | `oklch(0.68 0 0)` | same |
| `accent` | `--accent` / `bg-accent` | `oklch(0.25 0 0)` | same |
| `accent_foreground` | `--accent-foreground` / `text-accent-foreground` | — | `oklch(0.985 0 0)` |
| `destructive` | `--destructive` | `oklch(0.62 0.19 24)` | same |
| `destructive_foreground` | `--destructive-foreground` | `oklch(0.985 0 0)` | same |
| `border` | `--border` / `border-border` | `oklch(1 0 0 / 15%)` | same |
| `border_soft` | `border-border/70` | — (callers used `.alpha(0.7)`) | `oklch(1 0 0 / 10.5%)` |
| `border_strong` | `border-border/80` | — (`.alpha(0.8)`) | `oklch(1 0 0 / 12%)` |
| `border_faint` | `border-border/30` | — (`.alpha(0.3)`) | `oklch(1 0 0 / 4.5%)` |
| `input` | `--input` / `border-input` | `oklch(1 0 0 / 14%)` | same |
| `ring` | `--ring` / `outline-ring` | `oklch(0.985 0 0)` | same |
| `scrim` | `bg-black/75` | `#000` @ 0.75 | same |
| `toast_card` | `bg-card/95` | `oklch(0.13 0 0 / 95%)` | same |
| `success` | `emerald-300` (`text-emerald-300`, `border-emerald-300/30`) | `oklch(0.845 0.143 164.978)` | same |
| `success_soft` | `bg-emerald-300/10` | emerald-300 @ 0.10 | same |
| `success_text` | `text-emerald-100` | `oklch(0.95 0.052 163.051)` | same |
| `success_dot` | `bg-emerald-400` / `text-emerald-400` | — | `oklch(0.765 0.177 163.223)` |
| `warning` | `yellow-400` (`border-yellow-400/30`, `bg-yellow-300`) | `oklch(0.852 0.199 91.936)` | same |
| `warning_soft` | `bg-yellow-400/10` (warning Badge) | **wrongly** yellow-300 @ 0.10 | yellow-400 @ 0.10 |
| `progress_warning_soft` | `bg-yellow-300/10` (warning ProgressPanel) | — | yellow-300 @ 0.10 |
| `warning_text` | `text-yellow-300` (Badge, warning rule) | `oklch(0.905 0.182 98.111)` | same |
| `warning_text_soft` | `text-yellow-100` (warning progress label) | — | `oklch(0.973 0.071 103.193)` |
| `warning_value` | `text-yellow-200` (warning progress value) | — | `oklch(0.945 0.129 101.54)` |
| `error_text` | `text-red-400` (action-dialog failure icon) | — | `oklch(0.704 0.191 22.216)` |
| `info_text` | `text-blue-400` (action-dialog info icon) | — | `oklch(0.707 0.165 254.624)` |
| `overlay_badge` | `bg-black/55` | `#000` @ 0.55 | same |
| `background_half` | `bg-background/50` (Neutral Badge) | — (Badge was transparent) | `#000` @ 0.50 |
| `track` | `bg-background/80` (Progress) | `#000` @ 0.80 | same |

**Pitfall:** `Color::alpha(x)` *replaces* alpha; CSS `/70` *multiplies* the token's own alpha.
Always use the pre-multiplied `border_soft` / `border_strong` / `border_faint` tokens instead of
`c.border.alpha(0.7)` etc. Otherwise a 15 % border becomes 70 % white.

## Typography

Bai Jamjuree only (`--font-sans`). Sizes/line heights are Tailwind defaults unless a `leading-*`
class overrides; `tracking-tight` = `-0.025em`, `tracking-wider` = `0.05em`.

| Rune token | Dioxus classes | before (size / lh / tracking) | after |
| --- | --- | --- | --- |
| `type_::XS` | `text-xs` | — | 12 / 16 / 0 |
| `type_::SM` | `text-sm` | — | 14 / 20 / 0 |
| `type_::SM_RELAXED` | `text-sm leading-6` | — | 14 / 24 / 0 |
| `type_::BODY` | `text-base` | 16 / 24 / 0 | same |
| `type_::BODY_RELAXED` | `text-base leading-7` | — | 16 / 28 / 0 |
| `type_::BODY_SM` (alias) | `text-sm leading-6` | 14 / 20 / 0 | 14 / 24 / 0 |
| `type_::LG` | `text-lg` | — | 18 / 28 / 0 |
| `type_::LG_RELAXED` | `text-lg leading-8` | — | 18 / 32 / 0 |
| `type_::XL` | `text-xl` | — | 20 / 28 / 0 |
| `type_::XL4` | `text-4xl` | — | 36 / 40 / -0.9 |
| `type_::BUTTON` | `text-base font-medium leading-none` | 16 / 16 / 0 | same |
| `type_::BUTTON_LG` | `text-lg leading-none` | 18 / **20** / 0 | 18 / 18 / 0 |
| `type_::BUTTON_XL` | `text-xl font-semibold leading-none` | 20 / **22** / 0 | 20 / 20 / 0 |
| `type_::BADGE` | `text-sm font-semibold uppercase tracking-wider` | 14 / **16** / 0.7 | 14 / 20 / 0.7 |
| `type_::CARD_TITLE` | `text-2xl font-bold tracking-tight` | 24 / **28** / -0.6 | 24 / 32 / -0.6 |
| `type_::CARD_DESCRIPTION` | `text-sm leading-6` | — | 14 / 24 / 0 |
| `type_::DIALOG_TITLE` | `text-3xl font-bold tracking-tight` | 30 / 36 / -0.75 | same |
| `type_::LABEL` | `text-sm font-semibold uppercase tracking-wider` | 14 / 20 / 0.7 | same |
| `type_::STATUS_TITLE` | `text-3xl font-bold tracking-tight` | 30 / 36 / -0.75 | same |
| `type_::STATUS_BODY` | `text-base leading-7` | 16 / 28 / 0 | same |
| `type_::NUMPAD` | `text-2xl font-bold leading-none` | 24 / **26** / 0 | 24 / 24 / 0 |
| `type_::PROGRESS` | `text-sm font-bold` | 14 / **18** / 0 | 14 / 20 / 0 |
| `type_::TOAST` | `text-sm font-semibold leading-6` | 14 / **20** / 0 | 14 / 24 / 0 |
| `type_::TOAST_DESC` | `text-sm` | 14 / 20 / 0 | same |
| `type_::PERSONA_NAME` | `text-4xl font-bold tracking-tight` | — | 36 / 40 / -0.9 |
| `type_::APP_CARD_TITLE` | `text-2xl font-bold leading-tight tracking-tight` | — | 24 / 30 / -0.6 |
| `type_::APP_CARD_LABEL` | `h-8 text-2xl leading-8 tracking-tight` | — | 24 / 32 / -0.6 |
| `type_::APP_CARD_LABEL_SM` | `sm:h-9 sm:text-3xl sm:leading-9` | — | 30 / 36 / -0.75 |
| `type_::KEYCAP` | `font-mono text-sm font-bold uppercase leading-none` | — (ad-hoc 14/700 mono) | 14 / 14 / 0, `Family::Named(KEYCAP_FAMILY)` |
| `type_::FOOTER_HINT` | `text-base font-medium leading-none` | — | 16 / 16 / 0 |

Responsive role helpers (same module):

| helper | Dioxus classes | result |
| --- | --- | --- |
| `type_::profile_page_title(width)` | `text-5xl sm:text-6xl md:text-7xl` | 48 / **60** / **72**, lh = size, tracking `-0.025em` |
| `type_::section_page_title(width)` | `text-4xl sm:text-5xl` | 36 / **48**, lh = size |
| `type_::image_update_title(width)` | `text-3xl sm:text-4xl` | 30/36 → 36/40 |
| `type_::app_card_label(width)` | `text-2xl leading-8 sm:text-3xl sm:leading-9` | 24/32 → 30/36 |

Weights used: 400 regular, 500 medium, 600 semibold, 700 bold — exactly the four faces shipped.

## Radii

`tailwind.css` sets `--radius: 0.5rem` and derives the rest in `@theme inline`.

| Rune token | Tailwind class | CSS | before | after |
| --- | --- | ---: | ---: | ---: |
| `radius::SM` | `rounded-sm` | `0.6 × radius` | — | 4.8 |
| `radius::MD` | `rounded-md` | `0.8 × radius` | 6.4 | 6.4 |
| `radius::LG` | `rounded-lg` | `1.0 × radius` | 8.0 | 8.0 |
| `radius::XL` | `rounded-xl` | `1.4 × radius` | 11.2 | 11.2 |
| `radius::R2XL` | `rounded-2xl` | `1.8 × radius` | 14.4 | 14.4 |
| `radius::R3XL` | `rounded-3xl` | `2.2 × radius` | — | 17.6 |
| `radius::R4XL` | `rounded-4xl` | `2.6 × radius` | — | 20.8 |
| `radius::FULL` | `rounded-full` | — | 999 | 999 |

## Spacing

Tailwind's 4 pt scale; every constant is `class-number × 4`.

| Tailwind | px | Rune | before |
| --- | ---: | --- | :--: |
| `0.5` | 2 | `S0_5` | added |
| `1` | 4 | `S1` | ✓ |
| `1.5` | 6 | `S1_5` | ✓ |
| `2` | 8 | `S2` | ✓ |
| `2.5` | 10 | `S2_5` | added |
| `3` | 12 | `S3` | ✓ |
| `3.5` | 14 | `S3_5` | added |
| `4` | 16 | `S4` | ✓ |
| `5` | 20 | `S5` | ✓ |
| `6` | 24 | `S6` | ✓ |
| `7` | 28 | `S7` | added |
| `8` | 32 | `S8` | ✓ |
| `9` | 36 | `S9` | added |
| `10` | 40 | `S10` | ✓ |
| `12` | 48 | `S12` | ✓ |
| `14` | 56 | `S14` | added |
| `16` | 64 | `S16` | ✓ |
| `20` | 80 | `S20` | added |
| `24` | 96 | `S24` | added |

## Borders

| Rune token | Tailwind | value | before |
| --- | --- | ---: | --- |
| `border::HAIRLINE` | `border` | 1 | hard-coded 2 on buttons/progress |
| `border::THICK` | `border-2` | 2 | hard-coded 2 on cards/dialogs |

Dioxus uses `border` (1 px) on buttons, badges, inputs, alerts, toasts, progress panels and the
keycap; `border-2` only on `Card`, the card header/footer rules and the dialog panel.

## Focus ring

Dioxus base layer: `outline-ring/50`. Every control overrides:

| role | Dioxus classes | before | after |
| --- | --- | --- | --- |
| global default (`theme::apply`) | `outline-3 outline-offset-2 outline-foreground` | 3 / 3 | **3 / 2** |
| buttons, bare focusables | `focus-visible:outline-3 focus-visible:outline-offset-2` | 3 / 3 | **3 / 2** |
| cards (`Card`, `CardTrigger`) | `group-focus-visible:outline-3 group-focus-visible:outline-offset-4` | 4 / 4 | **3 / 4** |
| colour | `outline-foreground` = `ring` | `oklch(0.985 0 0)` | same |

Tokens: `focus::WIDTH` 3, `focus::OFFSET` 2, `focus::CARD_WIDTH` 3, `focus::CARD_OFFSET` 4.

## Shadows

| Dioxus | Rune | before | after |
| --- | --- | --- | --- |
| keycap `shadow-[inset_0_-1px_0_oklch(1_0_0/0.12)]` | `shadow::keycap_inset()` colour token | — | added (Rune has no inset shadow; draw a 1 pt bottom rule) |
| everything else | none | toast `shadow(8,24,black@0.45)`, dialog `shadow(24,48,black@0.45)` | both removed |

## Opacity

| Dioxus | Rune | before |
| --- | --- | ---: |
| `disabled:opacity-50` | `opacity::DISABLED` | 0.5 hard-coded |
| `opacity-70` (skeleton poster) | `opacity::MUTED` | 0.7 hard-coded |
| `opacity-80` (unfocused app card) | `opacity::RESTING` | 0.8 hard-coded |
| `opacity-100` on focus | `opacity::FULL` | 1.0 hard-coded |

## Motion

| Rune spring | Dioxus timing | before | after |
| --- | --- | --- | --- |
| `motion::STATE` | buttons `transition-colors` = 150 ms `cubic-bezier(0.4,0,0.2,1)`; cards `duration-200 ease-out` | 0.22 / 0 | same spring, doc corrected |
| `motion::LIFT` | card top lift 200 ms `cubic-bezier(0.22,1,0.36,1)`, `top: -0.25rem` | 0.26 / 0.08 | same |
| `motion::TOAST_IN` | `toast-enter` 160 ms `cubic-bezier(0.2,0.8,0.2,1)` | 0.22 / 0.06 spring | 200 ms tween, Dioxus curve |
| `motion::TOAST_OUT` | no Dioxus exit; a shorter counterpart to the entrance | — | 160 ms tween, `cubic-bezier(0.4,0,1,1)` added |
| `motion::TOAST_REFLOW` | no Dioxus reflow; the stack moves where Dioxus cuts | — | 0.20 / 0 spring added |
| `motion::FADE` | app card `duration-300 ease-out` | — | 0.26 / 0.10 added |
| `motion::duration::COLOR` | 0.150 s | — | added |
| `motion::duration::STATE` | 0.200 s | — | added |
| `motion::duration::SLOW` | 0.300 s | — | added |
| `motion::duration::TOAST` | 0.160 s | — | added |
| `motion::duration::PULSE` | 2 s `cubic-bezier(0.4,0,0.6,1)` infinite (`animate-pulse`) | — | added |
| `motion::duration::SPIN` | 1 s linear infinite (`animate-spin`) | — | added |

Rune's springs are retargetable and exact; keep them retargetable. The durations exist for code
that genuinely needs a wall-clock curve.

## Fonts

| role | Dioxus | Rune |
| --- | --- | --- |
| UI/body/titles/badges | `Bai Jamjuree` 400/500/600/700, WOFF2 in `crates/wolf-ui/assets/fonts` | the same four faces converted to TTF (Rune rejects WOFF2) in `crates/wolf-ui-rune/assets/fonts`, embedded by `theme::FONTS` |
| keycaps | `font-mono` → Tailwind mono stack → system mono (Liberation Mono / DejaVu Sans Mono in the app image) | `Family::Named(KEYCAP_FAMILY)` = `"Liberation Mono, DejaVu Sans Mono, Noto Sans Mono"`; slot fallback `theme::MONO_FALLBACK = "DejaVu Sans Mono"` |
| everything else | inherits `--font-sans` | `Family::Sans` = `theme::FAMILY` |

Dioxus ships no mono face, so neither does Rune; the keycap must not silently fall back to Bai
Jamjuree. The keycap stack is resolved from installed fonts in the same order as Tailwind's
`font-mono` list (Liberation Mono, DejaVu Sans Mono, Noto Sans Mono, then the app's sans slot).

## Card track sizing

`theme::card_width_for(window, content, columns, items)` now mirrors CSS `auto-fit`:

- gap/min/max by breakpoint: base `16 / 224 / 288`, `sm` `24 / 288 / 352`, `md` `32 / 288 / 352`
  (Dioxus `CardGrid`: `gap-4`, `sm:gap-6`, `md:gap-8`; `minmax(…,18rem)` then `minmax(18rem,22rem)`).
- the repeat count comes from the track's **maximum** size when it is definite (CSS Grid
  auto-repetition): `floor((content + gap) / (max + gap))`. At 1920 the 1752 pt grid content
  fits four 352 pt tracks, not five 324 pt ones, so the fourth profile ends the row and a fifth
  card (the lobby) wraps. WebKitGTK renders exactly four 352 pt cards at x=208/592/976/1360 and
  the fifth at x=208 on row 2.
- empty tracks collapse: with 4 cards at 1920 the track is the full 352 px cap; with fewer cards
  the collapsed tracks do not squeeze the occupied ones.
- `card_width` remains as a compatibility wrapper for callers that cannot know the item count.

## Deliberate differences / limitations

1. **No backdrop blur/brightness.** Dioxus uses `backdrop-blur-sm` on the dialog scrim and overlay
   badge and `backdrop-blur backdrop-brightness-75` on toasts. Rune has no backdrop filter, so
   those layers are flat translucent fills. Colours and alphas match; only the blur is missing.
2. **No inset shadow.** The keycap's inset bottom highlight is exposed as
   `shadow::keycap_inset()` but not drawn.
3. **Hover is a Rune extra.** Dioxus has no `hover:` classes at all (focus is the only state it
   styles). Rune primitives keep a small hover wash/brightness as a pointer affordance; it does
   not change layout or focus colours.
4. **Springs instead of CSS transitions.** Springs track the same 150–300 ms feel but are not
   frame-identical to a CSS `cubic-bezier`.
5. **`font-mono` is host-resolved**, as it is in Dioxus. The exact mono family is whatever
   fontconfig returns; the Wolf app image has DejaVu Sans Mono.
6. **Screen files still carry literal sizes** where another agent owns them (`profiles.rs` gap and
   padding, `apps.rs` grid, `image_updates.rs` borders). This change supplies the matching tokens
   and fixes only the wiring needed for the shared theme (header title/height, footer keycap
   font/border, profile `card_width_for` item count).

## Proof

```sh
cd crates/wolf-ui-rune
scripts/run.sh --snap /tmp/wolf-rune-proof/polish/theme/after-primitives-1920.png \
  --scene primitives --size 1920x1080
scripts/run.sh --snap /tmp/wolf-rune-proof/polish/theme/after-primitives-1280.png \
  --scene primitives --size 1280x720
scripts/run.sh --snap /tmp/wolf-rune-proof/polish/theme/after-profiles-1920.png \
  --scene profiles --size 1920x1080
scripts/run.sh --snap /tmp/wolf-rune-proof/polish/theme/after-profiles-1280.png \
  --scene profiles --size 1280x720
cargo test
```

The snapshot files are 2× the logical window (the harness runs at device scale 2); the UI is laid
out at the requested logical size. `before-*` images in the same directory are from the parent
commit.
