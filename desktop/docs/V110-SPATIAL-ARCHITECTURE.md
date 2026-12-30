# Lupine Desktop v1.1.0 (`build: 17`) — Spatial Architecture & Multi-Agent Slice Specification

> **Implementation status** — The three slices are integrated. Sections 1–5 preserve the original design and assignment plan. Use the [release notes](../packaging/RELEASE.md) for current behavior and section 6 for verification.

## 1. Architectural Thesis

`Lupine Desktop v1.1.0` (`build: 17`) replaces the `v1.0.0` 7-tab scrolling web-dashboard layout—where onboarding prose and multi-column intake forms pushed the 3D crystal below the fold on launch—with a **full-viewport (`100vw × 100vh`) Native Shell (`nsh` `0.9.0`) 4-Zone Architectural Atrium Instrument**.

Every structural decision follows five non-negotiable physical and visual laws:

1. **Above-the-Fold 4D Specimen Law**: Immediately on boot (`SpatialLens::Observatory`), the interactive `<lupi-stage>` WebGL2 / native Rust `Painter` aperture commands the central bay (`stageRect.height >= 460` px and `stageRect.bottom <= window.innerHeight` across `1600×1050`, `1280×900`, and `1024×800`), with zero vertical page scroll required to see or steer the crystal.
2. **Continuous `1px` Load-Bearing Mullions (`0px–2px` Rectilinear Geometry)**: All bays, plates, stamps, and specimen apertures meet along continuous `1px` structural rules (`#B5AEA0` / `#CFC9BC` on rag paper, `#263648` inside Obsidian apertures). Rounded SaaS bubble cards (`>= 8px`) and pill clouds (`999px`) are prohibited.
3. **Physical-Scale Spatial Navigation**: The seven underlying functional pages (`Page::Simulator`, `Page::Lab`, `Page::Geometry`, `Page::Study`, `Page::Ambiguity`, `Page::Recovery`, `Page::Methods`) and their `Ctrl+1..7` / `Cmd+1..7` shortcuts are preserved intact while organized along a left vertical **Physical-Scale & Lens Spine** spanning `10⁰–10⁵ atoms` (`I · OBSERVATORY`), `10¹–10² GPa` (`II · ELASTIC MATRIX`), `10⁻⁷–10² meV` (`III · PRECISION & PTX`), and cryptographic/formal receipts (`IV · LEDGER & PROOFS`).
4. **On-Demand Intake Drawers**: Trajectory drag-and-drop works globally across the entire window at all times; the `Specimens & Open-Weights` switcher and the 3-bay `BYOE & lupinectl / serve-ipi` CLI protocol generator live in 1-click architectural slide-down drawers anchored to the `38px` top datum bar (closed on boot so zero forms obscure the specimen stage).
5. **100% Mathematical Zero-Overflow Guarantee & `#![forbid(unsafe_code)]`**: Every container satisfies Taffy/CSS Flexbox min-content invariants (`document.documentElement.scrollWidth <= window.innerWidth`, `childRect.right <= parentRect.right + 1.5`, and `textRangeRect.right <= boxRect.right + 1.5`), and all Rust crates retain `#![forbid(unsafe_code)]`.

---

## 2. Canonical `GOHOME` Archival Print & Bluebonnet Palette Tokens

All UI modules in `desktop/src/ui/` consume the shared material tokens exported by `desktop/src/ui/mod.rs`:

| Token | Hex | Architectural Role |
| :--- | :--- | :--- |
| `PAPER` | `#F3F0E8` | Warm archival cotton-rag ground (`100vw × 100vh` outer atrium stock) |
| `PANEL` | `#FAF8F3` | Crisp vellum drafting bays, left scale spine, top datum bar, right marginalia |
| `PAPER_WASH` | `#E8E3D6` | Quiet inactive index switches and recessed archival cells |
| `INK` | `#12171E` | Primary charcoal typography, primary save/verify rules, disc rims |
| `MUTED` | `#525B66` | Secondary graphite labels, small-caps kickers, metadata |
| `LINE` | `#CFC9BC` | Internal `1px` table dividers and datum-cell rules |
| `BORDER` | `#B5AEA0` | Load-bearing `1px` inter-zone structural mullions |
| `TEAL` | `#1D3B72` | Authentic **Bluebonnet Cobalt** primary structural accent and active lens rule |
| `COBALT_HOVER` | `#142A54` | Hover state for Bluebonnet Cobalt controls |
| `WASH` | `#E6ECF5` | Mineral cobalt tint for active specimen / BYOE notices |
| `SAGE` / `SAGE_WASH` | `#3B5E42` / `#E4ECE4` | Botanical sage offline-verified and pass stamps |
| `RUST` / `PEACH` | `#B63A22` / `#F6E7E3` | **Nitsche Vermilion** refusal, Born-instability, and falsification focal accent |
| `NIGHT` | `#0B131B` | Deep Obsidian 3D `<lupi-stage>` and scientific `CanvasView` specimen aperture |
| `NIGHT_RAISED` | `#121D28` | Instrument strips and readout plaques docked inside Obsidian apertures |
| `NIGHT_MULLION` | `#263648` | `1px` structural hairline mullions inside Obsidian plates |
| `ON_NIGHT` / `FAINT` | `#F2F4F7` / `#97A4B5` | Primary and secondary monospace readouts on Obsidian |
| `AQUA` | `#6BC4E8` | Cerulean active-arm trajectory, consensus points, negative-strain disc lobe |
| `LIME` | `#E6C875` | Parchment Gold active dark-bay switches, intervention pins, consensus disc core |
| `APRICOT` | `#E58A54` | Terracotta passive-baseline trajectory, decoupled/out-of-tolerance markers |
| `FOCUS` | `#2E56A6` | `2px` keyboard accessibility focus outline |

### Brand Mark
- `desktop/assets/lupine.svg` (`512×512`, `< 4 KiB`) is the authentic botanical Bluebonnet mark (indigo-cobalt raceme florets, `#4c653d` palmate sage leaves, `#fffdf3` cream caps, and corner `+` registration ticks), synchronized across `desktop/packaging/icons/{lupine.png,lupine-256.png,lupine.ico,lupine.icns,source.sha256}`, `desktop/verification/panel.html.in`, and `desktop/cloudflare/build_web.py`.

---

## 3. 4-Zone Full-Viewport Atrium Topology

At desktop and landscape tablet viewports (`width >= 900px` and `height >= 620px`), `ui::root(desk)` locks to the window (`size_full().overflow_hidden()`). Below `900px` width (or `< 620px` height), the shell degrades gracefully into a single-column vertical scroll layout with `0` horizontal overflow.

```text
┌───────────────────┬──────────────────────────────────────────────────────────────────────────┐
│ ZONE 1            │ ZONE 2 · 38px Precision Datum & Intake Bar                               │
│ Left Scale &      │ [Active Specimen · Atoms · SHA-256]  [Specimens ▾] [BYOE / serve-ipi ▾]  │
│ Lens Spine        ├────────────────────────────────────────────────────┬─────────────────────┤
│ (176px / 52px)    │ (Optional on-demand slide-down drawer, 0px boot)   │                     │
│                   ├────────────────────────────────────────────────────┤ ZONE 4              │
│ [Bluebonnet Seal] │ ZONE 3 · Center Hero Specimen Aperture             │ Right Architectural │
│ LUPINE · ED. 1.1  │                                                    │ Marginalia & Datum  │
│                   │  ┌──────────────────────────────────────────────┐  │ Column (356px /     │
│ ── 10⁵ ATOMS ───  │  │ PLATE 01 · <lupi-stage> 4D WebGL2 / Painter  │  │ 312px, independent  │
│ I · OBSERVATORY   │  │ (height >= 460px, 100% above fold on boot)   │  │ vertical scroll)    │
│   01 4D Stage     │  └──────────────────────────────────────────────┘  │                     │
│   02 Ar₂ Engine   │  [Single-Strip Observatory Instrument Bar]         │ • BYOE / serve-ipi  │
│ ── 10² GPa ─────  ├────────────────────────────────────────────────────┤   Protocol Slip     │
│ II · ELASTIC      │  [115px Flush Dual-Arm Synchronized Spark-Trace]   │ • Stacked 2-Line    │
│      MATRIX       │                                                    │   Tabular Datums    │
│ ── 10⁻⁷ meV ────  │                                                    │ • T4/T2 Slips       │
│ III · PRECISION   │                                                    │ • MIC Metrology     │
│       & PTX       │                                                    │ • PTX Proof Summary │
│ ── SHA-256 ─────  │                                                    │                     │
│ IV · LEDGER       │                                                    │                     │
│   01 Falsification│                                                    │                     │
│   02 Durable Runs │                                                    │                     │
│   03 Colophon     │                                                    │                     │
│                   │                                                    │                     │
│ [0 CLOUD COORDS]  │                                                    │                     │
│ [Open…]  [Save]   │                                                    │                     │
└───────────────────┴────────────────────────────────────────────────────┴─────────────────────┘
```

### Zero-Overflow Taffy / Flexbox Rules
1. **Constrain Wrapping Rows**: Every `row().flex_wrap()` inside a vertical `view()` or horizontal split MUST carry `.min_w(px(0.0))` (and `.w_full()` when spanning a column) so Taffy wraps children at the container boundary rather than sizing to `max-content`.
2. **2-Line Stacked Datum Cells**: Never place a long key label and a variable-length monospace value inside an unwrapping `row().justify_between()`. Use `datum_cell(label, value, mono)` (`SMALL-CAPS KICKER` above `TABULAR VALUE`) and `fmt_sha64_lines` (`2 × 32`-character hex lines, `<= 230px` wide).
3. **Text Wrapping Inside Flex Rows**: Any `Text` element inside a `row()` that can exceed `220px` MUST sit inside a `.flex_1().min_w(px(...))` wrapper with `.whitespace_normal()`.

---

## 4. Disjoint Multi-Agent File-Ownership Slices

To enable concurrent development across Antigravity Swarm and Claude Code (Opus 5.6) with **zero git merge conflicts**, `Lupine v1.1.0` work on `feat/v110-nsh-spatial-architecture` is partitioned into **four strictly disjoint file-ownership slices**.

Each slice branches from `origin/feat/v110-nsh-spatial-architecture` (`feat/v110-slice-{a,b,c,d}`) and merges back into `feat/v110-nsh-spatial-architecture` before final squash-merge to `main`.

| Slice | Owner | Exclusive File Scope (MUST NOT touch other slices' files) | Deliverable Summary |
| :--- | :--- | :--- | :--- |
| **Slice A** | Antigravity Swarm (`@desktop-atelier`) | `desktop/src/desk.rs`<br>`desktop/src/ui/mod.rs`<br>`desktop/src/ui/simulator.rs`<br>`desktop/src/ui/molecule.rs`<br>`desktop/src/ui/lab.rs` | Full-viewport `100vw × 100vh` 4-zone Architectural Atrium shell; `SpatialLens` state & drawer signals in `Desk`; Zone 1 (`176px`/`52px`) Scale & Lens Spine (`I..IV` + sub-lens switches); Zone 2 (`38px`) Precision Datum Bar & collapsible `Specimens` / `BYOE & serve-ipi` drawers; Zone 3 above-the-fold Hero `<lupi-stage>` (`height >= 460px`, `bottom <= window.innerHeight`) + flush `115px` spark-trace + `02 Ar₂ Engine` atrium bay; Zone 4 (`356px`) Right Marginalia column. |
| **Slice B** | Open for Claude Code (Opus 5.6) | `desktop/src/ui/geometry.rs`<br>*(optional new submodule `desktop/src/ui/disc_matrix.rs` imported only by `geometry.rs` via `#[path = "disc_matrix.rs"] mod disc_matrix;` so `ui/mod.rs` needs 0 edits!)* | Spatial Lens `II · ELASTIC MATRIX`: Small-Multiples Crystal Error-Field Disc Matrix (`15 metals × 11 MLIPs` and `6×6 Kelvin` non-cubic crystals rendered as directional radial stiffness-residual discs on archival paper `#F3F0E8` / `#FAF8F3`), paired with the 4-Tier Paired-DFT strata switcher and 3D `C'` shear aperture (`molecule::geometry_shear_stage`), laid out cleanly inside the Atrium viewport bay with `0` overflows. |
| **Slice C** | Open for Claude Code (Opus 5.6) | `desktop/src/ui/precision.rs`<br>`desktop/src/ui/ambiguity.rs`<br>`desktop/src/ui/recovery.rs`<br>`desktop/src/ui/methods.rs` | Spatial Lens `III · PRECISION & PTX`: Logarithmic IEEE-754 Energy-Scale Ruler (`10⁻⁷ meV` `FP64` reference → `1.5 meV` tolerance gate → `65.6 meV` `10⁵`-atom `FP32` ULP → `349 meV` barrier inflation) framing the 1,238 halide pairs and the `TensorLean` PTX kernel certificate ledger (`bundled_ptx_certificate_manifest()`).<br>Spatial Lens `IV · LEDGER & PROOFS`: Unified archival monograph layout across `01 FALSIFICATION` (`ambiguity.rs`), `02 DURABLE RUNS` (`recovery.rs`), and `03 COLOPHON` (`methods.rs`) with `0` overflows. |
| **Slice D** | Final Integration | `desktop/cloudflare/lupi-stage/*`<br>`desktop/cloudflare/assets/lupi-stage.js`<br>Release & live verification | WebGL2 `<lupi-stage>` spatial HUD polish, full 4-lens multi-viewport headless Chrome zero-overflow & above-the-fold verification, Cloudflare Workers `v1.1.0` deployment (`/health` `version === "1.1.0"`), `desktop-v1.1.0` cross-platform release binaries, and public monograph synchronization. |

### Shared Cross-Slice Integration Contract (`ui/mod.rs` ↔ Slices B & C)
- `ui/mod.rs` keeps all existing `pub(super)` helper signatures (`PAPER`, `PANEL`, `PAPER_WASH`, `INK`, `MUTED`, `LINE`, `BORDER`, `TEAL`, `COBALT_HOVER`, `WASH`, `SAGE`, `SAGE_WASH`, `RUST`, `PEACH`, `NIGHT`, `NIGHT_RAISED`, `NIGHT_KEY`, `NIGHT_KEY_HOVER`, `NIGHT_MULLION`, `ON_NIGHT`, `FAINT`, `AQUA`, `LIME`, `APRICOT`, `FOCUS`, `body`, `strong`, `caption`, `line`, `row`, `surface`, `obsidian_surface`, `arch_stamp`, `night_stamp`, `fmt_sha64_lines`, `datum_cell`, `Glyph`, `glyph`, `symbol`, `action`, `link`, `switch`, `title`) backwards-compatible.
- `ui/mod.rs` already renders the Zone 1 Scale Spine, Zone 2 `38px` Datum Bar, and the `IV · LEDGER & PROOFS` 3-part top index bar (`01 FALSIFICATION | 02 DURABLE RUNS | 03 COLOPHON`), and mounts `geometry::page(desk, narrow)`, `precision::page(desk, narrow)`, `ambiguity::page(desk, narrow)`, `recovery::page(desk, narrow)`, and `methods::page(desk, narrow)` inside the Atrium's bounded workspace container (`flex_1().min_h(px(0.0)).min_w(px(0.0)).overflow_y_scroll()`). Therefore:
  - Slices B and C can redesign `geometry::page(...)` and `{precision,ambiguity,recovery,methods}::page(...)` (removing redundant legacy marketing headers, tightening vertical rhythm to fit the Atrium viewport, and adding the Disc Matrix and IEEE-754 Scale Ruler) **without editing a single line of `ui/mod.rs` or `desk.rs`**.
  - If Slice B adds a helper file `desktop/src/ui/disc_matrix.rs`, declare `#[path = "disc_matrix.rs"] mod disc_matrix;` inside `desktop/src/ui/geometry.rs` rather than editing `desktop/src/ui/mod.rs`.
  - Dynamic counts from `config/lean_build_evidence.json` and `exports/ptx-kernel-certificates.v1.json` must never be hardcoded as stale integer totals in prose or comments (enforced by `node scripts/check-stale-lean-counts.mjs`).

---

## 5. Step-by-Step Onboarding Guide for `Slice B` & `Slice C`

`Slice A` (the 4-Zone Atrium shell, Left Scale Spine, Top `38px` Datum Bar, collapsible `Specimens` & `BYOE / serve-ipi` drawers, above-the-fold `<lupi-stage>` Observatory, and `02 · LOCAL Ar₂ ENGINE` atrium bay) is already live on `origin/feat/v110-nsh-spatial-architecture`.

Follow the exact steps below to develop `Slice B` or `Slice C` in an isolated git worktree with zero merge conflicts.

### Step 1 — Fetch & Create an Isolated Slice Worktree

```sh
git fetch origin feat/v110-nsh-spatial-architecture

# For Slice B (Spatial Lens II · ELASTIC MATRIX):
git worktree add -b feat/v110-slice-b ../lupine-v110-slice-b origin/feat/v110-nsh-spatial-architecture

# For Slice C (Spatial Lenses III · PRECISION & PTX and IV · LEDGER & PROOFS):
git worktree add -b feat/v110-slice-c ../lupine-v110-slice-c origin/feat/v110-nsh-spatial-architecture
```

### Step 2 — Respect Strict File-Ownership Boundaries

- **Never touch in any slice**: `paper/tms2027-proceedings/*`, `config/lean_build_evidence.json`, `desktop/research/recovered-run.lupine.json`, `desktop/engines/data/tensorlean.sha256`, `desktop/src/ui/charts.rs`, or `Slice A` files (`desktop/src/desk.rs`, `desktop/src/ui/{mod,simulator,molecule,lab}.rs`).
- **`Slice B` Exclusive Files**:
  - Edit **only** `desktop/src/ui/geometry.rs` (plus an optional new file `desktop/src/ui/disc_matrix.rs` loaded directly inside `geometry.rs` via `#[path = "disc_matrix.rs"] mod disc_matrix;` so `desktop/src/ui/mod.rs` stays untouched).
  - **Visual & Scientific Targets for `Slice B` (`II · ELASTIC MATRIX`)**:
    1. Remove the redundant legacy top marketing `title(...)` banner and expanded 3-step onboarding card so the analytical plates sit immediately at the top of the Atrium bay (keep CSV template download/copy actions in a compact `1px`-ruled header strip).
    2. Build the **Small-Multiples Crystal Error-Field Disc Matrix** (`CanvasView`) reading `desk.geometry_study` (`study.elements: Vec<ElementGeometryRow>` and `row.cells: Vec<EvaluatedCell>`):
       - Render the `15 metals × 11 foundation MLIPs` grid (and automatically adapt to `3 non-cubic crystals × 4 MLIPs` when `study.has_anisotropic_kelvin()` or `LabExample12` is active) on warm archival rag/vellum ground (`PAPER` `#F3F0E8` / `PANEL` `#FAF8F3`).
       - Inside each `(model, crystal)` disc, encode directional stiffness residuals (`cell.residual_vec` / `(ΔC₁₁, ΔC₁₂, ΔC₄₄)`) as radial lobes using Cerulean (`AQUA` `#6BC4E8` / `#2B7FA3`) for softening, Parchment Gold (`LIME` `#E6C875` / `#D9AF45`) for consensus within tolerance, and Terracotta / Nitsche Vermilion (`APRICOT` `#E58A54` / `RUST` `#B63A22`) for stiffening or high residual, framed by a `1px` `INK` (`#12171E`) ring. Mark Born-unstable checkpoints (`!cell.tier1_born_stable || !cell.voigt_born_stable`) with a crisp `RUST` refusal ring/slash.
       - Highlight the active crystal column (`desk.selected_element.get()`) with a `TEAL` (`#1D3B72`) frame and allow clicking any crystal column/disc to select `desk.selected_element.set(idx)`.
    3. Pair the Disc Matrix cleanly with the 4-Tier Paired-DFT Baseline Switcher (`300 K Ultrasonic`, `0 K GPAW PAW-PBE`, `0 K GPAW PAW-r²SCAN`, `0 K Elk FP-LAPW AE`), `charts::error_geometry(desk)`, `kelvin_spectrum_stage`, and `molecule::geometry_shear_stage(desk, desk.molecule_ui)` with `0` horizontal or box overflows at `1600×1050`, `1280×900`, and `1024×800`.
- **`Slice C` Exclusive Files**:
  - Edit **only** `desktop/src/ui/precision.rs`, `desktop/src/ui/ambiguity.rs`, `desktop/src/ui/recovery.rs`, and `desktop/src/ui/methods.rs`.
  - **Visual & Scientific Targets for `Slice C`**:
    1. **`III · PRECISION & PTX` (`desktop/src/ui/precision.rs`)**:
       - Replace the legacy top marketing `title(...)` header with a compact Atrium plate header.
       - Build a **Logarithmic IEEE-754 Energy-Scale Ruler** (`CanvasView`, `10⁻⁷ meV` to `10³ meV` on `NIGHT` `#0B131B` with `+` registration ticks and decade callout tabs) marking `FP64` reference precision (`~10⁻⁷ meV`), peak `Subtract first` error (`1.78×10⁻³ meV`), `Frame #24` erased gap (`1.18 meV`), strict `±1.5 meV` tolerance gate (`RUST` `#B63A22` rule), peak halide `Round first` error (`6.46 meV`), `10⁵`-atom `FP32` ULP (`65.6 meV`), and `349 meV` barrier inflation—plus a live marker tracking the selected pair's `|error_mev|` from `desk.analysis`.
       - Below the scatter spectrum (`charts::precision_scatter` / `plot(desk)`), add a compact **`TensorLean` PTX Kernel Verification & 64-Bit Stride Ledger** reading `crate::simulator::bundled_ptx_certificate_manifest()` dynamically (`manifest.kernels` verified vs. refuted counterexamples and `manifest.foundation_int32_stride_thresholds`—never hardcode theorem count integers!).
    2. **`IV · LEDGER & PROOFS` (`desktop/src/ui/{ambiguity,recovery,methods}.rs`)**:
       - Note that `ui/mod.rs` already pins the `LEDGER INDEX` 3-part switcher (`01 · FALSIFICATION (547 CASES)` | `02 · DURABLE GPU RUNS` | `03 · COLOPHON & SOURCES`) directly above the workspace bay!
       - Tighten `ambiguity.rs`, `recovery.rs`, and `methods.rs` into unified archival monograph spreads (removing redundant top `title(...)` headers, using `datum_cell` and `fmt_sha64_lines` for all digests/telemetry, and updating `methods.rs` keyboard shortcut notes for `Ctrl+1..7` and the 4 Spatial Scale Lenses) with `0` overflows across `1600×1050`, `1280×900`, and `1024×800`.

### Step 3 — Verify & Open Slice PR Against `feat/v110-nsh-spatial-architecture`

Run the full checklist in §6 below, confirm `git status -s` touches only your slice's owned files, and open your PR targeting **`feat/v110-nsh-spatial-architecture`** (not `main`):

```sh
git push -u origin feat/v110-slice-b   # or feat/v110-slice-c
gh pr create --base feat/v110-nsh-spatial-architecture --head feat/v110-slice-b
```

---

## 6. Verification Checklist for Every Slice

Before opening or merging a slice PR into `feat/v110-nsh-spatial-architecture`:

```sh
node desktop/cloudflare/build_lupi_stage.mjs
cargo fmt --manifest-path desktop/Cargo.toml --all -- --check
cargo clippy --manifest-path desktop/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path desktop/Cargo.toml --lib --target wasm32-unknown-unknown
cargo test --manifest-path desktop/Cargo.toml --workspace
python3 desktop/verification/desktop.py
python3 desktop/packaging/build.py --preflight
python3 desktop/cloudflare/build_web.py
node scripts/check-stale-lean-counts.mjs
```

Plus headless WebGL2 Chrome verification across `1600×1050`, `1280×900`, and `1024×800` confirming:
1. `overflows === 0` (`document.documentElement.scrollWidth <= window.innerWidth`, `childRect.right <= parentRect.right + 1.5`, `textRangeRect.right <= boxRect.right + 1.5`) across all 4 Spatial Lenses and sub-views.
2. On boot (`I · OBSERVATORY`), `<lupi-stage>` bounding box has `height >= 460` and `bottom <= window.innerHeight` (100% visible above the fold without scrolling).
