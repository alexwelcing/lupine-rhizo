use super::*;
use crate::desk::{Field, Phase, Series, engine_name};
use lupine_engines::{Engine, Sample, Status};
use nsh_core::element::input;

fn field(desk: Desk, field: Field) -> View {
    let label = field.label();
    let editing = signal(false);
    let placeholder = match field {
        Field::Lammps => "Find lmp on PATH",
        Field::Python => "Find Python on PATH",
        Field::TensorLean => "Use recorded evidence",
    };
    view().gap(px(6.0)).child(strong(label, 14.0, INK)).child(
        row()
            .gap(px(8.0))
            .child(
                input()
                    .value(move || desk.path(field))
                    .placeholder(placeholder)
                    .placeholder_color(MUTED)
                    .label(label)
                    .on_focus(move || editing.set(true))
                    .on_change(move |path: &str| desk.update_path(field, path.to_owned()))
                    .on_blur(move || {
                        editing.set(false);
                        desk.persist();
                    })
                    .on_submit(move |_: &str| desk.probe())
                    .readonly(move || desk.busy())
                    .text_size(px(14.0))
                    .text_color(INK)
                    .px(px(10.0))
                    .h(px(41.0))
                    .flex_1()
                    .min_w(px(0.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(move || if editing.get() { FOCUS } else { rgb(0x788c88) })
                    .focus_visible(|s| s.outline(px(2.0)).outline_color(FOCUS)),
            )
            .child(
                action("Browse", false, None, move || desk.browse(field))
                    .label(format!("Browse for {label}"))
                    .disabled(move || desk.busy() || desk.file_busy.get()),
            ),
    )
}

fn note(title: &str, detail: String, good: bool) -> View {
    let (fg, bg) = if good { (TEAL, WASH) } else { (RUST, PEACH) };
    view()
        .gap(px(5.0))
        .p(px(13.0))
        .rounded(px(9.0))
        .bg(bg)
        .child(
            row()
                .gap(px(7.0))
                .child(good.then(|| glyph(Glyph::Check, fg, 16.0)))
                .child(
                    strong(title.to_owned(), 14.0, fg)
                        .flex_1()
                        .role(AccessibilityRole::Alert),
                ),
        )
        .child(body(detail, 14.0, INK))
}

fn status(desk: Desk) -> AnyElement {
    dynamic(move || {
        let phase = desk.phase.get();
        let slot = desk.slot();
        let probe = slot.probe.get();
        let ready = probe.as_ref().is_some_and(|p| p.ready);
        if phase != Phase::Idle {
            let (stage, progress, cancelling) = match phase {
                Phase::Idle => unreachable!(),
                Phase::Checking => ("Checking the local environment…".into(), None, false),
                Phase::Running(p) => (p.stage, Some(p.fraction), false),
                Phase::Cancelling => ("Stopping the local process…".into(), None, true),
            };
            return view()
                .gap(px(12.0))
                .child(strong(stage, 15.0, INK).role(AccessibilityRole::Alert))
                .child(progress.map(|p| {
                    view()
                        .h(px(6.0))
                        .bg(LINE)
                        .rounded_full()
                        .overflow_hidden()
                        .role(AccessibilityRole::Progressbar)
                        .label(format!("{:.0} percent", 100.0 * p))
                        .child(view().h(px(6.0)).w(relative(p)).bg(TEAL))
                }))
                .child(action("Cancel", false, None, move || desk.stop()).disabled(cancelling));
        }
        let result = slot.result.get();
        let run_label = match desk.engine() {
            Engine::Lammps => "Run dimer",
            Engine::PyTorch => "Run both checks",
        };
        let mut panel = view().gap(px(11.0));
        if let Some((status, detail)) = slot.status.get() {
            panel = panel.child(note(
                if status == Status::Cancelled {
                    "Cancelled"
                } else {
                    "Run failed"
                },
                detail,
                false,
            ));
        }
        if let Some(run) = result {
            let checks = run.checks;
            let separation = match checks.max_separation_difference_sigma {
                0.0 => "0".to_owned(),
                value => format!("{value:.2e}").replace('-', "−"),
            };
            let trajectory = format!(
                "{} samples passed. Peak energy drift {:.7} ε. Largest separation difference vs archived LAMMPS {separation} σ.",
                run.receipt.samples.len(),
                checks.max_energy_drift_epsilon,
            );
            panel = panel.child(note(
                &format!(
                    "Dimer verified in {:.2} s",
                    run.receipt.elapsed_ms as f64 / 1000.0
                ),
                trajectory,
                true,
            ));
            if let Some(p) = &run.receipt.precision {
                panel = panel.child(note(
                    "All 1,238 pairs matched",
                    format!(
                        "At zero offset, {} exceeded 1.5 meV when rounded first and {} when subtracted first. All subtractions of rounded totals were exact.",
                        p.early_failures, p.late_failures
                    ),
                    true,
                ));
            }
        }
        if let Some(probe) = probe {
            if probe.ready {
                panel = panel.child(
                    view()
                        .gap(px(4.0))
                        .child(strong(probe.version, 14.0, TEAL).role(AccessibilityRole::Alert))
                        .child(
                            probe
                                .executable
                                .map(|path| body(path.to_string_lossy().into_owned(), 13.0, MUTED)),
                        )
                        .child(
                            (!probe.tensorlean.is_empty())
                                .then(|| body(probe.tensorlean, 13.0, MUTED)),
                        ),
                );
            } else if slot.status.get().is_none() {
                panel = panel.child(note("Environment unavailable", probe.detail, false));
            }
        }
        if ready {
            panel.child(
                row()
                    .gap(px(9.0))
                    .flex_wrap()
                    .child(action(run_label, true, Some(Glyph::Play), move || desk.run()).flex_1())
                    .child(action("Recheck", false, None, move || desk.probe())),
            )
        } else {
            panel.child(
                action("Check environment", true, None, move || desk.probe())
                    .disabled(move || desk.file_busy.get()),
            )
        }
    })
}

fn environment(desk: Desk) -> View {
    let pytorch = move || desk.engine() == Engine::PyTorch;
    surface().p(px(21.0)).gap(px(15.0))
        .child(strong("Environment",21.0,INK).role(AccessibilityRole::Header))
        .child(row().gap(px(6.0)).flex_wrap().label("Simulation environment").role(AccessibilityRole::Group)
            .children([Engine::Lammps, Engine::PyTorch].map(|engine| {
                switch(engine_name(engine),move || desk.engine()==engine,move || desk.choose(engine),false)
                    .disabled(move || desk.busy())
            })))
        .child(when(pytorch,move || {
            view().gap(px(12.0))
                .child(body("Run the dimer and replay all 1,238 halide pairs on CPU. TensorLean evidence is checked by hash. Lean does not run here.",14.0,MUTED))
                .child(field(desk,Field::Python))
                .child(view().items_start().child(press("Toggle proof folder", move || desk.checkout_visible.update(|x| *x = !*x))
                    .disabled(move || desk.busy()).min_h(px(30.0))
                    .accessibility_state(move || AccessibilityState { expanded:Some(desk.checkout_visible.get()), ..Default::default() })
                    .child(glyph(Glyph::Open,TEAL,16.0))
                    .child(strong(move || if desk.checkout_visible.get() { "Hide proof folder" } else { "Compare local proof files" },14.0,TEAL))))
                .child(when(move || desk.checkout_visible.get(),move || field(desk,Field::TensorLean))
                    .otherwise(move || when(move || !desk.path(Field::TensorLean).is_empty(),
                        || body("Local proof folder selected.",13.0,MUTED))))
        }).otherwise(move || {
            view().gap(px(12.0))
                .child(body("Run two particles in a constant-energy system. LAMMPS must support atomic particles, lj/cut and NVE integration.",14.0,MUTED))
                .child(field(desk,Field::Lammps))
        }))
        .child(when(move || desk.slot().result.get().is_none(), ||
            body("Leave the path empty to search PATH. Check runs the selected program. Only use an installation you trust.",13.0,MUTED)))
        .child(status(desk))
        .child(line())
        .child(view().items_start().child(when(pytorch,move || {
            external(desk,"PyTorch installation","https://pytorch.org/get-started/locally/")
        }).otherwise(move || external(desk,"LAMMPS installation","https://docs.lammps.org/Install.html"))))
}

fn reading(desk: Desk, label: &'static str, units: &'static str, value: fn(Sample) -> f64) -> View {
    view().gap(px(2.0)).child(body(label, 13.0, MUTED)).child(
        strong(
            move || {
                desk.with_samples(|data| {
                    data.get(desk.step.get())
                        .map(|s| format!("{:.5} {units}", value(*s)).replace('-', "−"))
                        .unwrap_or_else(|| "—".into())
                })
            },
            16.0,
            INK,
        )
        .tabular_nums(),
    )
}

fn transport(desk: Desk) -> View {
    row()
        .justify_between()
        .gap(px(10.0))
        .flex_wrap()
        .child(
            row()
                .gap(px(6.0))
                .child(
                    press(
                        move || {
                            if desk.playing.get() {
                                "Pause playback"
                            } else {
                                "Play trajectory"
                            }
                        },
                        move || desk.toggle_play(),
                    )
                    .bg(LIME)
                    .min_h(px(36.0))
                    .w(px(104.0))
                    .rounded(px(8.0))
                    .hover(|s| s.bg(rgb(0xe9ffc7)))
                    .child(dynamic(move || {
                        glyph(
                            if desk.playing.get() {
                                Glyph::Pause
                            } else {
                                Glyph::Play
                            },
                            INK,
                            16.0,
                        )
                    }))
                    .child(strong(
                        move || if desk.playing.get() { "Pause" } else { "Play" },
                        14.0,
                        INK,
                    )),
                )
                .child(
                    press("Previous sample", move || desk.move_sample(-1))
                        .size(px(36.0))
                        .rounded(px(8.0))
                        .bg(rgb(0x1c4548))
                        .child(glyph(Glyph::Back, ON_NIGHT, 18.0)),
                )
                .child(
                    press("Next sample", move || desk.move_sample(1))
                        .size(px(36.0))
                        .rounded(px(8.0))
                        .bg(rgb(0x1c4548))
                        .child(glyph(Glyph::Forward, ON_NIGHT, 18.0)),
                ),
        )
        .child(
            strong(
                move || {
                    desk.with_samples(|data| {
                        data.get(desk.step.get())
                            .map(|s| format!("Step {} / 400    ·    {:.3} τ", s.step, s.time))
                            .unwrap_or_default()
                    })
                },
                14.0,
                ON_NIGHT,
            )
            .tabular_nums(),
        )
}

fn viewer(desk: Desk) -> View {
    let local = move || desk.slot().result.get().is_some();
    let energy = move || desk.series.get() == Series::Energy;
    view().gap(px(18.0))
        .child(view().bg(NIGHT).rounded(px(17.0)).p(px(21.0)).gap(px(9.0))
            .child(row().justify_between().gap(px(8.0)).flex_wrap()
                .child(caption(move || if local() { "LOCAL RESULT" } else { "RECORDED SAMPLE" }, LIME))
                .child(body(move || {
                    if let Some(run) = desk.slot().result.get() { run.receipt.probe.version.clone() }
                    else { "LAMMPS 10 Dec 2025".to_string() }
                },14.0,ON_NIGHT)))
            .child(molecule::lab_dimer_stage(desk, desk.molecule_ui))
            .child(row().justify_between().gap(px(10.0)).flex_wrap()
                .child(row().gap(px(5.0))
                    .child(switch("Separation", move || !energy(), move || desk.series.set(Series::Separation),true))
                    .child(switch("Energy drift", energy, move || desk.series.set(Series::Energy), true)))
                .child(body(move || if energy() { "ΔE (10⁻⁶ ε)   /   time (τ)" } else { "r (σ)   /   time (τ)" },14.0,FAINT)))
            .child(charts::trajectory(desk))
            .child(transport(desk)))
        .child(row().gap(px(15.0)).flex_wrap().justify_between().px(px(6.0))
            .child(reading(desk,"Separation","σ",|m| m.separation))
            .child(reading(desk,"Potential","ε",|m| m.potential))
            .child(reading(desk,"Kinetic","ε",|m| m.kinetic))
            .child(reading(desk,"Total energy","ε",|m| m.total)))
        .child(body("The circles mark the sampled positions, one σ across. The line measures separation. Each point on the trace is five integration steps apart.",14.0,MUTED))
}

pub fn page(desk: Desk, narrow: bool) -> View {
    // Keep input nodes alive on each edit. The bundle is immutable and
    // does not depend on the selected environment or its current probe.
    let available = desk.baseline.with(|s| !s.is_empty());
    let trajectory = if available {
        viewer(desk)
    } else {
        note(
            "Sample unavailable",
            "Reference data could not be verified.".into(),
            false,
        )
    };
    let panels = if narrow {
        view()
            .gap(px(21.0))
            .child(environment(desk))
            .child(trajectory)
    } else {
        view()
            .gap(px(21.0))
            .flex_row()
            .items_start()
            .child(trajectory.flex_1().min_w(px(0.0)))
            .child(environment(desk).w(move || px((window().width.0 * 0.34).clamp(365.0, 455.0))))
    };
    view()
        .gap(px(21.0))
        .child(title(
            "Lennard-Jones dimer",
            "Compare a local molecular dynamics run with 81 recorded samples across 400 steps.",
        ))
        .child(panels)
        .child(
            row()
                .border_t_1()
                .border_color(LINE)
                .pt(px(11.0))
                .justify_between()
                .flex_wrap()
                .gap(px(10.0))
                .child(body(
                    "Reduced units   ·   Initial separation 1.2 σ   ·   Δt = 0.005 τ   ·   NVE",
                    13.0,
                    MUTED,
                ))
                .child(link("Validation methods", move || desk.go(Page::Methods))),
        )
}
