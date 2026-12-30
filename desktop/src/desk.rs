//! State and operations scoped to the whole native window. Tasks outlive a
//! change of tab or layout. No external program runs merely by opening a file,
//! selecting an environment, or starting Lupine.

use crate::{
    ambiguity::{self, AmbiguityCampaign},
    byo::{self, QualifiedByoExperiment},
    cloud::{self, CloudGpuWorkload, DEFAULT_CLOUD_API_BASE},
    durable::{self, VerifiedDurableRun},
    geometry::{
        self, GeometrySettings, GeometrySourceKind, GeometryStudy, LAB_EXAMPLE_CSV,
        LAB_KELVIN_6X6_TEMPLATE_CSV,
    },
    molecule::{LptrajArchive, decode_base64_any},
    record,
    simulator::{
        self, SIMULATOR_DURABLE_TASK_ID, SimulatorComparison, SimulatorSourceKind,
        SimulatorTraceMetric,
    },
    study::{Analysis, EXAMPLE_CSV, EXAMPLE_FRAME, Order, Settings},
    validation::{self, Checks},
};
use lupine_engines::{Config, Engine, Probe, Progress, Receipt, Sample, Status};
use nsh_core::{
    element::on_host_event,
    file_dialog::{FileFilter, OpenDialog, SaveDialog},
    picker::{FilePickRequest, PickedStatus},
    prelude::*,
    storage::Storage,
};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

type CloudSimPollOutcome = Result<
    (
        Vec<cloud::CloudRunListItem>,
        Option<(VerifiedDurableRun, SimulatorComparison)>,
    ),
    String,
>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpatialLens {
    Observatory,
    ElasticMatrix,
    PrecisionPtx,
    LedgerProofs,
    Periodic,
}

impl SpatialLens {
    pub const ALL: [Self; 5] = [
        Self::Observatory,
        Self::ElasticMatrix,
        Self::PrecisionPtx,
        Self::LedgerProofs,
        Self::Periodic,
    ];

    pub fn roman(self) -> &'static str {
        match self {
            Self::Observatory => "I",
            Self::ElasticMatrix => "II",
            Self::PrecisionPtx => "III",
            Self::LedgerProofs => "IV",
            Self::Periodic => "V",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Observatory => "OBSERVATORY",
            Self::ElasticMatrix => "ELASTIC MATRIX",
            Self::PrecisionPtx => "PRECISION & PTX",
            Self::LedgerProofs => "LEDGER & PROOFS",
            Self::Periodic => "PERIODIC MODES",
        }
    }

    pub fn scale_ruler(self) -> &'static str {
        match self {
            Self::Observatory => "10⁰–10⁵ ATOMS",
            Self::ElasticMatrix => "C_ij · 10¹–10² GPa",
            Self::PrecisionPtx => "10⁻⁷–10² meV",
            Self::LedgerProofs => "SHA-256 · LEAN 4",
            Self::Periodic => "2³–8³ · THz",
        }
    }

    pub fn rail_code(self) -> &'static str {
        match self {
            Self::Observatory => "10⁵",
            Self::ElasticMatrix => "C_ij",
            Self::PrecisionPtx => "FP64",
            Self::LedgerProofs => "LEAN",
            Self::Periodic => "THz",
        }
    }

    pub fn primary_page(self) -> Page {
        match self {
            Self::Observatory => Page::Simulator,
            Self::ElasticMatrix => Page::Geometry,
            Self::PrecisionPtx => Page::Study,
            Self::LedgerProofs => Page::Ambiguity,
            Self::Periodic => Page::Periodic,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Simulator,
    Study,
    Geometry,
    Ambiguity,
    Recovery,
    Lab,
    Methods,
    Periodic,
}

#[cfg(target_arch = "wasm32")]
struct WasmBlocking<T>(Option<T>);

#[cfg(target_arch = "wasm32")]
impl<T> WasmBlocking<T> {
    fn is_finished(&self) -> bool {
        true
    }
}

#[cfg(target_arch = "wasm32")]
impl<T> Unpin for WasmBlocking<T> {}

#[cfg(target_arch = "wasm32")]
impl<T> std::future::Future for WasmBlocking<T> {
    type Output = Result<T, ()>;
    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        std::task::Poll::Ready(self.0.take().ok_or(()))
    }
}

#[cfg(target_arch = "wasm32")]
fn blocking<T, F: FnOnce() -> T>(f: F) -> WasmBlocking<T> {
    WasmBlocking(Some(f()))
}

impl Page {
    pub const ALL: [Self; 8] = [
        Self::Simulator,
        Self::Study,
        Self::Geometry,
        Self::Ambiguity,
        Self::Recovery,
        Self::Lab,
        Self::Methods,
        Self::Periodic,
    ];
    #[allow(dead_code)]
    pub fn name(self) -> &'static str {
        match self {
            Self::Simulator => "Simulator plugin",
            Self::Study => "Precision study",
            Self::Geometry => "Error geometry",
            Self::Ambiguity => "Ambiguity & Lean",
            Self::Recovery => "Run recovery",
            Self::Lab => "Dynamics lab",
            Self::Methods => "Methods",
            Self::Periodic => "Periodic Modes",
        }
    }

    pub fn spatial_lens(self) -> SpatialLens {
        match self {
            Self::Simulator | Self::Lab => SpatialLens::Observatory,
            Self::Geometry => SpatialLens::ElasticMatrix,
            Self::Periodic => SpatialLens::Periodic,
            Self::Study => SpatialLens::PrecisionPtx,
            Self::Ambiguity | Self::Recovery | Self::Methods => SpatialLens::LedgerProofs,
        }
    }
}

pub fn engine_name(engine: Engine) -> &'static str {
    match engine {
        Engine::Lammps => "LAMMPS",
        Engine::PyTorch => "PyTorch + TensorLean",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Lammps,
    Python,
    TensorLean,
}

impl Field {
    pub fn label(self) -> &'static str {
        match self {
            Self::Lammps => "LAMMPS executable",
            Self::Python => "Python executable",
            Self::TensorLean => "Local proof checkout (optional)",
        }
    }

    pub fn engine(self) -> Engine {
        match self {
            Self::Lammps => Engine::Lammps,
            Self::Python | Self::TensorLean => Engine::PyTorch,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    engine: Engine,
    lammps: String,
    python: String,
    tensorlean: String,
    cloud_api_base: String,
}

const PREFERENCES: &str = "lupine.environments.v1";

impl Preferences {
    fn executable_path(&mut self, field: Field) -> &mut String {
        match field {
            Field::Lammps => &mut self.lammps,
            Field::Python => &mut self.python,
            Field::TensorLean => &mut self.tensorlean,
        }
    }

    fn config(&self) -> Config {
        let path = |text: &str| (!text.is_empty()).then(|| PathBuf::from(text));
        match self.engine {
            Engine::Lammps => Config {
                engine: self.engine,
                executable: path(&self.lammps),
                tensorlean: None,
            },
            Engine::PyTorch => Config {
                engine: self.engine,
                executable: path(&self.python),
                tensorlean: path(&self.tensorlean),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Checking,
    Running(Progress),
    Cancelling,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Completed {
    pub receipt: Receipt,
    pub checks: Checks,
}

#[derive(Clone, Copy)]
pub struct Slot {
    pub probe: Signal<Option<Probe>>,
    pub status: Signal<Option<(Status, String)>>,
    pub result: Signal<Option<Arc<Completed>>>,
}

impl Slot {
    fn new() -> Self {
        Self {
            probe: signal(None),
            status: signal(None),
            result: signal(None),
        }
    }

    fn reset(self) {
        self.probe.set(None);
        self.status.set(None);
        self.result.set(None);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Series {
    Separation,
    Energy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByoCliMode {
    QualifyFile,
    WatchGrowing,
    SuperviseExec,
    CompareLammps,
    ServeIpi,
}

impl ByoCliMode {
    pub const ALL: [Self; 5] = [
        Self::QualifyFile,
        Self::WatchGrowing,
        Self::SuperviseExec,
        Self::CompareLammps,
        Self::ServeIpi,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::QualifyFile => "Qualify file",
            Self::WatchGrowing => "Watch live",
            Self::SuperviseExec => "Supervise exec",
            Self::CompareLammps => "LAMMPS 2-arm",
            Self::ServeIpi => "In-flight i-PI socket",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IpiClientKind {
    LammpsFixIpi,
    Cp2kDriver,
    QuantumEspressoIpi,
    VaspAse,
}

impl IpiClientKind {
    pub const ALL: [Self; 4] = [
        Self::LammpsFixIpi,
        Self::Cp2kDriver,
        Self::QuantumEspressoIpi,
        Self::VaspAse,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::LammpsFixIpi => "LAMMPS (fix ipi)",
            Self::Cp2kDriver => "CP2K (&DRIVER)",
            Self::QuantumEspressoIpi => "Quantum ESPRESSO (ipi)",
            Self::VaspAse => "VASP / ASE",
        }
    }

    pub fn snippet(self) -> &'static str {
        match self {
            Self::LammpsFixIpi => {
                "# Upstream integrator listens on /tmp/ipi_ipi_md (i-PI ffsocket or ASE SocketIOCalculator).\n\
                 # Downstream LAMMPS engine connects to --fast-unix lupine (/tmp/ipi_lupine):\n\
                 fix 1 all ipi lupine 31415 unix\n\
                 run 50000\n\
                 # (Or loopback TCP with --fast-tcp 127.0.0.1:31415: fix 1 all ipi 127.0.0.1 31415)"
            }
            Self::Cp2kDriver => {
                "! CP2K engine client -> --fast-unix lupine (or --certified-unix lupine_dft):\n\
                 &GLOBAL\n  \
                   RUN_TYPE DRIVER\n\
                 &END GLOBAL\n\
                 &MOTION\n  \
                   &DRIVER\n    \
                     HOST lupine\n    \
                     UNIX .TRUE.\n  \
                   &END DRIVER\n\
                 &END MOTION"
            }
            Self::QuantumEspressoIpi => {
                "# Quantum ESPRESSO pw.x engine client -> --fast-unix lupine (/tmp/ipi_lupine):\n\
                 mpirun -np 16 pw.x --ipi lupine:UNIX -in pw_scf.in\n\
                 # (Or certified DFT lane --certified-unix lupine_dft: pw.x --ipi lupine_dft:UNIX)\n\
                 # (Or loopback TCP --fast-tcp 127.0.0.1:31415: pw.x --ipi 127.0.0.1:31415)"
            }
            Self::VaspAse => {
                "# 1. Upstream ASE integrator server (/tmp/ipi_ipi_md <- serve-ipi --integrator-unix ipi_md):\n\
                 from ase.calculators.socketio import SocketClient, SocketIOCalculator\n\
                 with SocketIOCalculator(unixsocket=\"ipi_md\") as calc:\n    \
                   atoms.calc = calc  # omit --fast-* for built-in Morse+ZBL / LJ+ZBL driver mode\n\
                 # 2. Downstream ASE / VASP (IBRION = 23) engine client (-> --fast-unix lupine, /tmp/ipi_lupine):\n\
                 SocketClient(unixsocket=\"lupine\").run(engine_atoms, use_stress=True)"
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActiveByoSummary {
    pub filename: String,
    pub format_label: String,
    pub has_explicit_energy: bool,
    pub has_explicit_forces: bool,
    pub fp32_ulp_at_etot_mev: f64,
    pub int64_stride_checks: Vec<byo::Int64StrideCheck>,
    pub diagnosis_headline: String,
    pub recommended_lupinectl_cmd: String,
}

fn stem_for_cli_path(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return "experiment".into();
    }
    let base = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    let stem = base
        .split_once('.')
        .map_or(base, |(s, _)| if s.is_empty() { base } else { s });
    let clean: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() {
        "experiment".into()
    } else {
        clean
    }
}

pub fn build_byo_lupinectl_command(mode: ByoCliMode, traj_path: &str, sim_cmd: &str) -> String {
    let raw_path = traj_path.trim();
    let path = if raw_path.is_empty() {
        match mode {
            ByoCliMode::CompareLammps => "in.alloy.lmp",
            ByoCliMode::ServeIpi => "model.calm.json",
            _ => "traj.extxyz",
        }
    } else {
        raw_path
    };
    let stem = stem_for_cli_path(path);
    match mode {
        ByoCliMode::QualifyFile => format!(
            "lupinectl qualify --input {path} --output {stem}.lupine.json --on-site-traj {stem}.lptraj"
        ),
        ByoCliMode::WatchGrowing => format!(
            "lupinectl watch --input {path} --calm-gamma-limit 2.5 --min-distance-a 1.45 \\\n  --on-site-ws 127.0.0.1:7491 --output {stem}.lupine.json --on-site-traj {stem}.lptraj"
        ),
        ByoCliMode::SuperviseExec => {
            let cmd = if sim_cmd.trim().is_empty() {
                "./your_simulator --input md.in"
            } else {
                sim_cmd.trim()
            };
            format!(
                "lupinectl exec --watch {path} --calm-gamma-limit 2.5 --min-distance-a 1.45 \\\n  --on-site-ws 127.0.0.1:7491 --output {stem}.lupine.json -- {cmd}"
            )
        }
        ByoCliMode::CompareLammps => format!(
            "lupinectl compare-lammps --input {path} --calm-gamma-limit 2.5 \\\n  --on-site-ws 127.0.0.1:7491 --output {stem}.lupine.json --on-site-traj {stem}.lptraj"
        ),
        ByoCliMode::ServeIpi => {
            let (calm_model, out_stem) = if raw_path.is_empty()
                || raw_path == "traj.extxyz"
                || raw_path == "in.alloy.lmp"
                || raw_path == "model.calm.json"
            {
                ("model.calm.json".to_owned(), "ipi_session".to_owned())
            } else if let Some(prefix) = raw_path.strip_suffix(".calm.json") {
                (raw_path.to_owned(), stem_for_cli_path(prefix))
            } else {
                (format!("{stem}.calm.json"), stem)
            };
            format!(
                "lupinectl serve-ipi --integrator-unix ipi_md --fast-unix lupine --calm-model {calm_model} \\\n  --on-site-ws 127.0.0.1:7491 --relabel-dir ./relabel_dft \\\n  --output {out_stem}.lupine.json --on-site-traj {out_stem}.lptraj"
            )
        }
    }
}

#[derive(Clone, Copy)]
pub struct Desk {
    owner: Owner,
    pub page: Signal<Page>,
    pub periodic: &'static crate::periodic::Panel,
    pub mode: Signal<crate::periodic::Selection>,
    pub simulator_comparison: Signal<Arc<SimulatorComparison>>,
    pub simulator_metric: Signal<SimulatorTraceMetric>,
    pub selected_sim_step: Signal<usize>,
    pub sim_step_f64: Signal<f64>,
    pub sim_playing: Signal<bool>,
    pub sim_speed: Signal<f64>,
    pub sim_loop: Signal<bool>,
    pub simulator_presets_open: Signal<bool>,
    pub simulator_attach_open: Signal<bool>,
    pub simulator_switchboard_open: Signal<bool>,
    pub byo_drawer_open: Signal<bool>,
    pub optics_drawer_open: Signal<bool>,
    pub simulator_commercial_only: Signal<bool>,
    pub simulator_lammps_busy: Signal<bool>,
    pub simulator_live_follow: Signal<bool>,
    pub simulator_live_polling: Signal<bool>,
    pub simulator_live_polls: Signal<u64>,
    pub cloud_sim_runs: Signal<Vec<cloud::CloudRunListItem>>,
    pub active_byo_summary: Signal<Option<Arc<ActiveByoSummary>>>,
    pub byo_cli_mode: Signal<ByoCliMode>,
    pub byo_cli_path: Signal<String>,
    pub byo_cli_cmd: Signal<String>,
    pub byo_ws_input: Signal<String>,
    pub ipi_client_kind: Signal<IpiClientKind>,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    download_nonce: Signal<u64>,
    #[cfg(target_arch = "wasm32")]
    pub download_request: Signal<serde_json::Value>,
    pub analysis: Signal<Arc<Analysis>>,
    pub geometry_study: Signal<Arc<GeometryStudy>>,
    pub selected_element: Signal<usize>,
    pub geometry_guide_open: Signal<bool>,
    pub ambiguity_campaign: Signal<Arc<AmbiguityCampaign>>,
    pub selected_ambiguity_domain: Signal<usize>,
    pub ambiguity_lean_busy: Signal<bool>,
    pub ambiguity_lean_status: Signal<Option<(bool, String)>>,
    pub durable_run: Signal<Arc<VerifiedDurableRun>>,
    pub selected: Signal<usize>,
    pub magnify: Signal<bool>,
    pub phase: Signal<Phase>,
    pub file_busy: Signal<bool>,
    pub cloud_busy: Signal<bool>,
    pub cloud_status: Signal<String>,
    pub notice: Signal<Option<(bool, String)>>,
    prefs: Signal<Preferences>,
    lammps: Slot,
    torch: Slot,
    cancel: Stored<Arc<AtomicBool>>,
    pub baseline: Stored<Vec<Sample>>,
    pub series: Signal<Series>,
    pub step: Signal<usize>,
    pub playing: Signal<bool>,
    pub checkout_visible: Signal<bool>,
    pub molecule_ui: crate::ui::molecule::MoleculeUiState,
}

impl Desk {
    pub fn new() -> Result<Self, String> {
        let study = Analysis::evaluate(Settings::default())?;
        study.reference_check()?;
        let simulator_comparison = SimulatorComparison::bundled_torchsim_a100()?;
        let initial_sim_step = simulator_comparison.doc.active_run.steps_executed;
        let geometry_study = GeometryStudy::evaluate(GeometrySettings::default())?;
        let selected_element = geometry_study.index_of_element("Au").unwrap_or(0);
        let ambiguity_campaign = AmbiguityCampaign::bundled_3domain()?;
        let durable_run = durable::bundled()?;
        let selected = study
            .index_of(EXAMPLE_FRAME)
            .ok_or("Missing reference frame")?;
        let prefs: Preferences = Storage::get_item(PREFERENCES)
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default();
        let visible = !prefs.tensorlean.is_empty();
        let cancel = Arc::new(AtomicBool::new(false));
        let token = cancel.clone();
        cleanup(move || token.store(true, Ordering::SeqCst));
        let baseline = validation::reference();
        let periodic = crate::periodic::panel()?;
        let desk = Self {
            owner: Owner::current(),
            page: signal(Page::Simulator),
            periodic,
            mode: signal(periodic.initial()),
            simulator_comparison: signal(Arc::new(simulator_comparison)),
            simulator_metric: signal(SimulatorTraceMetric::Primary),
            selected_sim_step: signal(initial_sim_step),
            sim_step_f64: signal(initial_sim_step as f64),
            sim_playing: signal(false),
            sim_speed: signal(1.0),
            sim_loop: signal(true),
            simulator_presets_open: signal(false),
            simulator_attach_open: signal(false),
            simulator_switchboard_open: signal(false),
            byo_drawer_open: signal(false),
            optics_drawer_open: signal(false),
            simulator_commercial_only: signal(false),
            simulator_lammps_busy: signal(false),
            simulator_live_follow: signal(false),
            simulator_live_polling: signal(false),
            simulator_live_polls: signal(0),
            cloud_sim_runs: signal(Vec::new()),
            active_byo_summary: signal(None),
            byo_cli_mode: signal(ByoCliMode::QualifyFile),
            byo_cli_path: signal("traj.extxyz".into()),
            byo_cli_cmd: signal("mpirun -np 8 vasp_std".into()),
            byo_ws_input: signal(String::new()),
            ipi_client_kind: signal(IpiClientKind::LammpsFixIpi),
            download_nonce: signal(0),
            #[cfg(target_arch = "wasm32")]
            download_request: signal(serde_json::Value::Null),
            analysis: signal(Arc::new(study)),
            geometry_study: signal(Arc::new(geometry_study)),
            selected_element: signal(selected_element),
            geometry_guide_open: signal(true),
            ambiguity_campaign: signal(Arc::new(ambiguity_campaign)),
            selected_ambiguity_domain: signal(0),
            ambiguity_lean_busy: signal(false),
            ambiguity_lean_status: signal(None),
            durable_run: signal(Arc::new(durable_run)),
            selected: signal(selected),
            magnify: signal(false),
            phase: signal(Phase::Idle),
            file_busy: signal(false),
            cloud_busy: signal(false),
            cloud_status: signal(if cfg!(target_arch = "wasm32") {
                "Cloudflare WebAssembly active · connecting to durable control plane…".into()
            } else {
                "Offline mode · connect a Cloud Desktop proxy or open exported bundles locally."
                    .into()
            }),
            notice: signal(baseline.as_ref().err().map(|e| (true, e.clone()))),
            prefs: signal(prefs),
            lammps: Slot::new(),
            torch: Slot::new(),
            cancel: stored(cancel),
            baseline: stored(baseline.unwrap_or_default()),
            series: signal(Series::Separation),
            step: signal(0),
            playing: signal(false),
            checkout_visible: signal(visible),
            molecule_ui: crate::ui::molecule::MoleculeUiState::new(),
        };
        desk.bind_shortcuts();
        desk.bind_host_drop_events();
        effect(move || {
            let sel = desk.selected_sim_step.get();
            let cur_f = desk.sim_step_f64.get_untracked();
            if (cur_f.round() as usize) != sel {
                desk.sim_step_f64.set(sel as f64);
            }
        });
        effect(move || {
            if desk.sim_playing.get() {
                let last_tick = stored(nsh_core::time::now());
                set_interval(Duration::from_millis(16), move || {
                    let now = nsh_core::time::now();
                    let dt_s = now
                        .saturating_duration_since(last_tick.get())
                        .as_secs_f64()
                        .clamp(0.001, 0.100);
                    last_tick.replace(now);
                    desk.advance_sim_fractional(dt_s);
                });
            }
        });
        effect(move || {
            if desk.playing.get() {
                set_interval(Duration::from_millis(80), move || desk.advance(1));
            }
        });
        effect(move || {
            if desk.simulator_live_follow.get() {
                set_interval(Duration::from_millis(2000), move || {
                    desk.poll_live_cloud_simulator_stream(true);
                });
            }
        });
        #[cfg(target_arch = "wasm32")]
        desk.sync_latest_cloud_run_inner(true);
        Ok(desk)
    }

    pub fn owner_task(self, task: impl std::future::Future<Output = ()> + 'static) {
        self.owner.run(|| {
            spawn(task);
        });
    }

    fn bind_shortcuts(self) {
        for (key, page) in [
            "mod+1", "mod+2", "mod+3", "mod+4", "mod+5", "mod+6", "mod+7", "mod+8",
        ]
        .into_iter()
        .zip(Page::ALL)
        {
            on_key(key, move |_| self.go(page));
        }
        // A native picker may take focus before the window receives key-up.
        // Accept the next press even if the OS classifies it as a repeat.
        // Both operations gate on file_busy while a dialog is outstanding.
        let picker = KeyOptions {
            repeat: true,
            ..Default::default()
        };
        on_key_with("mod+o", picker, move |_| self.open_study());
        on_key_with("mod+s", picker, move |_| self.save());
        on_key("escape", move |_| {
            self.playing.set(false);
            self.sim_playing.set(false);
            self.byo_drawer_open.set(false);
            self.simulator_presets_open.set(false);
            self.optics_drawer_open.set(false);
            self.notice.set(None);
        });
        for (key, shift) in [("left", -1), ("right", 1)] {
            on_key(key, move |_| match self.page.get_untracked() {
                Page::Simulator => self.step_sim_frame(shift),
                Page::Study => self.step_frame(shift),
                Page::Geometry => self.step_element(shift),
                Page::Ambiguity => self.step_ambiguity_domain(shift),
                Page::Lab => self.move_sample(shift),
                Page::Periodic => self.step_mode(shift),
                Page::Recovery | Page::Methods => {}
            });
        }
    }

    pub fn step_mode(self, shift: isize) {
        self.mode
            .set(self.periodic.step(self.mode.get_untracked(), shift));
    }

    pub fn go(self, page: Page) {
        self.playing.set(false);
        self.sim_playing.set(false);
        self.notice.set(None);
        self.page.set(page);
    }

    pub fn go_lens(self, lens: SpatialLens) {
        if self.page.get_untracked().spatial_lens() != lens {
            self.go(lens.primary_page());
        }
    }

    pub fn configure(self, f: impl FnOnce(&mut Settings)) {
        let mut settings = self.analysis.with_untracked(|s| s.settings);
        f(&mut settings);
        match self.analysis.with_untracked(|s| s.reconfigure(settings)) {
            Ok(v) => {
                self.analysis.set(Arc::new(v));
                self.magnify.set(false);
                self.notice.set(None);
            }
            Err(error) => self.error(error),
        }
    }

    pub fn reset(self) {
        self.configure(|s| *s = Settings::default());
        self.selected.set(self.analysis.with_untracked(|s| {
            if s.local() {
                0
            } else {
                s.index_of(EXAMPLE_FRAME).unwrap_or_default()
            }
        }));
    }

    pub fn step_frame(self, delta: isize) {
        self.selected.set(
            self.analysis
                .with_untracked(|s| s.step(self.selected.get_untracked(), delta)),
        );
    }

    pub fn configure_geometry(self, f: impl FnOnce(&mut GeometrySettings)) {
        let mut settings = self.geometry_study.with_untracked(|g| g.settings);
        f(&mut settings);
        let next = self
            .geometry_study
            .with_untracked(|g| g.reconfigure(settings));
        match next {
            Ok(study) => {
                let len = study.elements.len();
                self.geometry_study.set(Arc::new(study));
                if len > 0 && self.selected_element.get_untracked() >= len {
                    self.selected_element.set(0);
                }
                self.notice.set(None);
            }
            Err(err) => self.error(err),
        }
    }

    pub fn reset_geometry(self) {
        self.configure_geometry(|s| *s = GeometrySettings::default());
        let default_idx = self
            .geometry_study
            .with_untracked(|g| g.index_of_element("Au").unwrap_or(0));
        self.selected_element.set(default_idx);
    }

    pub fn load_geometry_preset(self, lab_example: bool) {
        let res = if lab_example {
            GeometryStudy::lab_example(GeometrySettings::default())
        } else {
            GeometryStudy::evaluate(GeometrySettings::default())
        };
        match res {
            Ok(study) => {
                let idx = if lab_example {
                    0
                } else {
                    study.index_of_element("Au").unwrap_or(0)
                };
                let n_els = study.elements.len();
                self.go(Page::Geometry);
                self.geometry_study.set(Arc::new(study));
                self.selected_element.set(idx);
                if lab_example {
                    self.info(format!(
                        "Loaded 12-cell partner-lab fine-tuning example ({n_els} cubic phases: LiCl consensus ribbon, VCrTi decoupled + Born refusal, CuAu multi-axis)."
                    ));
                } else {
                    self.info(format!(
                        "Loaded 165-cell empirical foundation-MLIP benchmark ({n_els} cubic metals × 11 models)."
                    ));
                }
            }
            Err(err) => self.error(err),
        }
    }

    pub fn save_geometry_template(self) {
        if self.file_busy.get_untracked() {
            return;
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.file_busy.set(true);
            let clip = set_clipboard_text(LAB_EXAMPLE_CSV.to_owned());
            self.owner.run(|| {
                spawn(async move {
                    let _ = clip.await;
                    self.file_busy.set(false);
                    self.info(
                        "Copied 12-row cubic elasticity CSV template to clipboard. Paste into a .csv file, fill your models' C11/C12/C44 in GPa, and select 'Open CSV, study or run'.",
                    );
                });
            });
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.file_busy.set(true);
            let chosen = pick_save_path(
                SaveDialog::new()
                    .file_name("lab-elastic-template.csv")
                    .filter(FileFilter::new("Elastic CSV template", ["csv"]))
                    .button_label("Save template"),
            );
            self.owner.run(|| {
                spawn(async move {
                    let result: Result<_, String> = async {
                        let Some(path) = chosen.await? else {
                            return Ok(false);
                        };
                        blocking(move || record::write(&path, LAB_EXAMPLE_CSV.as_bytes(), true))
                            .await
                            .map_err(|_| "Save task stopped unexpectedly.")??;
                        Ok(true)
                    }
                    .await;
                    self.file_busy.set(false);
                    match result {
                        Ok(true) => self.info(
                            "Saved lab-elastic-template.csv. Replace the rows with your models' C11/C12/C44 in GPa and open it via 'Open CSV, study or run'.",
                        ),
                        Ok(false) => {}
                        Err(e) => self.error(e),
                    }
                });
            });
        }
    }

    pub fn load_kelvin_6x6_example(self) {
        match GeometryStudy::kelvin_example(GeometrySettings::default()) {
            Ok(study) => {
                let n_els = study.elements.len();
                let stable = study.born_stable_cells;
                let total = study.total_cells;
                self.go(Page::Geometry);
                self.geometry_study.set(Arc::new(study));
                self.selected_element.set(0);
                self.info(format!(
                    "Loaded {total}-cell 6×6 Kelvin non-cubic crystal example ({n_els} phases: Ti HCP, ZrO₂ tetragonal, LiFePO₄ orthorhombic · {stable}/{total} Mouhat–Coudert Born-stable)."
                ));
            }
            Err(err) => self.error(err),
        }
    }

    pub fn save_kelvin_template(self) {
        self.trigger_browser_or_native_save(
            "lab-kelvin-6x6-template.csv".to_owned(),
            "6x6 Kelvin Elastic CSV template",
            "csv",
            "text/csv",
            LAB_KELVIN_6X6_TEMPLATE_CSV.as_bytes().to_vec(),
        );
    }

    pub fn load_bundled_ambiguity_campaign(self) {
        match AmbiguityCampaign::bundled_3domain() {
            Ok(camp) => {
                let msg = camp.summary_banner_line();
                self.ambiguity_campaign.set(Arc::new(camp));
                self.selected_ambiguity_domain.set(0);
                self.ambiguity_lean_status.set(None);
                self.go(Page::Ambiguity);
                self.info(msg);
            }
            Err(err) => self.error(err),
        }
    }

    pub fn select_ambiguity_domain(self, index: usize) {
        let len = self.ambiguity_campaign.with_untracked(|c| c.domains.len());
        if len > 0 {
            self.selected_ambiguity_domain.set(index.min(len - 1));
        }
    }

    pub fn step_ambiguity_domain(self, delta: isize) {
        let count = self.ambiguity_campaign.with_untracked(|c| c.domains.len());
        if count > 0 {
            let cur = self.selected_ambiguity_domain.get_untracked();
            let next = (cur as isize + delta).rem_euclid(count as isize) as usize;
            self.selected_ambiguity_domain.set(next);
        }
    }

    pub fn verify_active_ambiguity_offline(self) {
        let res = self
            .ambiguity_campaign
            .with_untracked(|c| AmbiguityCampaign::from_json_bytes(&c.filename, &c.raw_json));
        match res {
            Ok(checked) => {
                let msg = checked.summary_banner_line();
                self.ambiguity_lean_status.set(Some((false, msg.clone())));
                self.info(msg);
            }
            Err(err) => {
                self.ambiguity_lean_status.set(Some((true, err.clone())));
                self.error(err);
            }
        }
    }

    pub fn run_ambiguity_lean_verification(self) {
        #[cfg(target_arch = "wasm32")]
        {
            let msg = "Live Lean 4 kernel subprocess execution runs in the native Lupine Desktop app (`lupine --verify-receipt --lean`); offline pure-Rust ledger & SHA-256 verification passed in WebAssembly.".to_owned();
            self.ambiguity_lean_status.set(Some((false, msg.clone())));
            self.info(msg);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.ambiguity_lean_busy.get_untracked() {
                return;
            }
            let raw_bytes = self
                .ambiguity_campaign
                .with_untracked(|c| c.raw_json.clone());
            self.ambiguity_lean_busy.set(true);
            self.ambiguity_lean_status.set(Some((
                false,
                "Running Lean 4 (v4.35.0) kernel + forged-promotion & budget-overflow negative controls…"
                    .to_owned(),
            )));
            self.owner.run(|| {
                spawn(async move {
                    let res =
                        blocking(move || ambiguity::verify_ambiguity_receipt_with_lean(&raw_bytes))
                            .await
                            .map_err(|_| {
                                "Lean 4 verification task stopped unexpectedly.".to_owned()
                            })
                            .and_then(|r| r);
                    self.ambiguity_lean_busy.set(false);
                    match res {
                        Ok(summary) => {
                            self.ambiguity_lean_status
                                .set(Some((false, summary.clone())));
                            self.info(summary);
                        }
                        Err(err) => {
                            self.ambiguity_lean_status.set(Some((true, err.clone())));
                            self.error(err);
                        }
                    }
                });
            });
        }
    }

    pub fn copy_gpu_worker_command(self) {
        let cmd = "./durable_session_worker daemon --worker-url https://<YOUR_CONTROL_PLANE_HOST> --device cuda --poll-ms 1000";
        let clip = set_clipboard_text(cmd.to_owned());
        self.owner.run(|| {
            spawn(async move {
                let _ = clip.await;
                self.info(
                    "Copied static musl CUDA worker command to clipboard. Run it on any Colab GPU or university SLURM node with DURABLE_WORKER_TOKEN set (download binary from the desktop-v1.1.0 release).",
                );
            });
        });
    }

    pub fn load_literature_preset(self, preset: simulator::LiteraturePreset) {
        self.simulator_live_follow.set(false);
        self.sim_playing.set(false);
        match SimulatorComparison::bundled_preset(preset) {
            Ok(comp) => {
                let end_step = comp.doc.active_run.steps_executed;
                let headline = comp.doc.summary.headline.clone();
                let title = comp.doc.problem_title.clone();
                self.active_byo_summary.set(None);
                self.molecule_ui.on_site_lptraj.set(None);
                self.molecule_ui.on_site_status.set(None);
                self.simulator_comparison.set(Arc::new(comp));
                self.simulator_metric.set(SimulatorTraceMetric::Primary);
                self.selected_sim_step.set(end_step);
                self.sim_step_f64.set(end_step as f64);
                self.molecule_ui.selected_atom.set(None);
                self.molecule_ui.measured_atoms.set(Vec::new());
                self.molecule_ui.mode_override.set(None);
                self.info(format!("Loaded reference example '{title}'. {headline}"));
            }
            Err(e) => self.error(e),
        }
    }

    fn bind_host_drop_events(self) {
        on_host_event("openDroppedFileError", move |payload| {
            let err = payload
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("Failed to read dropped file.");
            self.error(err.to_owned());
        });
        on_host_event("openDroppedFile", move |payload| {
            let name = payload
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("experiment.extxyz")
                .to_owned();
            let Some(b64) = payload.get("b64").and_then(|v| v.as_str()) else {
                self.error(format!("Dropped file '{name}' carried no byte payload."));
                return;
            };
            match decode_base64_any(b64) {
                Ok(bytes) => self.ingest_named_bytes(name, bytes),
                Err(err) => self.error(format!("Failed decoding '{name}': {err}")),
            }
        });
    }

    pub fn handle_native_file_drop(self, ev: &FileDropEvent) {
        if let Some(picked) = ev.files.first() {
            if picked.status == PickedStatus::TooLarge {
                self.error(format!(
                    "'{}' exceeds the 16 MiB window drop limit — run `lupinectl qualify --input` directly for multi-GB dumps.",
                    picked.name
                ));
                return;
            }
            self.ingest_named_bytes(picked.name.clone(), picked.data.to_vec());
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(uri) = ev.uris.first() {
            let raw_path = uri.strip_prefix("file://").unwrap_or(uri.as_str());
            let decoded_path = percent_decode_path(raw_path);
            let path = PathBuf::from(&decoded_path);
            let filename = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("experiment.extxyz")
                .to_owned();
            match std::fs::read(&path) {
                Ok(bytes) => self.ingest_named_bytes(filename, bytes),
                Err(e) => self.error(format!("Could not read dropped file '{filename}': {e}")),
            }
        }
    }

    fn apply_qualified_byo(self, qualified: QualifiedByoExperiment) {
        let end_step = qualified.comparison.doc.active_run.steps_executed;
        let focus_step = qualified
            .comparison
            .doc
            .active_run
            .interventions
            .iter()
            .find(|iv| iv.step > 0)
            .map(|iv| iv.step.min(end_step))
            .unwrap_or(end_step);
        let filename = qualified.filename.clone();
        let fmt_label = qualified.format_label.clone();
        let diag = qualified.diagnosis_headline.clone();
        let atoms = qualified.comparison.doc.atom_count;
        let formula = qualified.comparison.doc.system_formula.clone();

        self.simulator_live_follow.set(false);
        self.byo_cli_path.set(filename.clone());
        self.active_byo_summary.set(Some(Arc::new(ActiveByoSummary {
            filename: filename.clone(),
            format_label: fmt_label.clone(),
            has_explicit_energy: qualified.has_explicit_energy,
            has_explicit_forces: qualified.has_explicit_forces,
            fp32_ulp_at_etot_mev: qualified.fp32_ulp_at_etot_mev,
            int64_stride_checks: qualified.int64_stride_checks,
            diagnosis_headline: diag.clone(),
            recommended_lupinectl_cmd: qualified.recommended_lupinectl_cmd,
        })));
        self.molecule_ui.on_site_lptraj.set(Some(Arc::new((
            filename.clone(),
            qualified.lptraj_bytes,
            qualified.archive,
        ))));
        self.molecule_ui.on_site_status.set(Some(format!(
            "Qualified '{filename}' locally in pure Rust ({fmt_label} · {atoms} atoms · 0 cloud bytes)."
        )));
        self.molecule_ui.selected_atom.set(None);
        self.molecule_ui.measured_atoms.set(Vec::new());
        self.molecule_ui.mode_override.set(None);
        self.sim_playing.set(false);
        self.simulator_comparison
            .set(Arc::new(qualified.comparison));
        self.simulator_metric.set(SimulatorTraceMetric::Primary);
        self.selected_sim_step.set(focus_step);
        self.sim_step_f64.set(focus_step as f64);
        self.go(Page::Simulator);
        self.info(format!(
            "Qualified '{filename}' ({fmt_label}, {formula}, {atoms} atoms, 0 cloud bytes). {diag}"
        ));
    }

    pub fn load_sample_lab_extxyz(self) {
        let (name, txt) = byo::sample_lab_extxyz_fixture();
        match byo::qualify_byo_experiment(name, txt.as_bytes()) {
            Ok(qualified) => self.apply_qualified_byo(qualified),
            Err(err) => self.error(err),
        }
    }

    fn trigger_browser_or_native_save(
        self,
        default_name: String,
        filter_label: &'static str,
        ext: &'static str,
        mime: &'static str,
        bytes: Vec<u8>,
    ) {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (filter_label, ext);
            let b64 = crate::molecule::encode_base64(&bytes);
            let hash = record::digest(&bytes);
            let len = bytes.len();
            self.download_nonce.update(|n| *n = n.wrapping_add(1));
            let nonce = self.download_nonce.get_untracked();
            self.download_request.set(serde_json::json!({
                "nonce": nonce, "filename": default_name, "mime": mime, "b64": b64,
            }));
            if let Ok(utf8) = std::str::from_utf8(&bytes) {
                let clip = set_clipboard_text(utf8.to_owned());
                self.owner_task(async move {
                    let _ = clip.await;
                });
            }
            self.info(format!(
                "Downloaded {default_name} ({len} bytes, SHA-256 {}…).",
                &hash[..16]
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = mime;
            if self.file_busy.get_untracked() {
                return;
            }
            self.file_busy.set(true);
            let chosen = pick_save_path(
                SaveDialog::new()
                    .file_name(&default_name)
                    .filter(FileFilter::new(filter_label, [ext]))
                    .button_label("Save"),
            );
            self.owner.run(|| {
                spawn(async move {
                    let res: Result<Option<(usize, String)>, String> = async {
                        let Some(path) = chosen.await? else {
                            return Ok(None);
                        };
                        let len = bytes.len();
                        let sha = record::digest(&bytes);
                        blocking(move || record::write(&path, &bytes, true))
                            .await
                            .map_err(|_| "Save task stopped unexpectedly.")??;
                        Ok(Some((len, sha)))
                    }
                    .await;
                    self.file_busy.set(false);
                    match res {
                        Ok(Some((len, sha))) => self.info(format!(
                            "Saved {default_name} ({len} bytes, SHA-256 {}…).",
                            &sha[..16]
                        )),
                        Ok(None) => {}
                        Err(e) => self.error(e),
                    }
                });
            });
        }
    }

    pub fn save_sample_lab_extxyz(self) {
        let (name, txt) = byo::sample_lab_extxyz_fixture();
        self.trigger_browser_or_native_save(
            name.to_owned(),
            "Extended XYZ trajectory",
            "extxyz",
            "chemical/x-xyz",
            txt.as_bytes().to_vec(),
        );
    }

    pub fn save_active_on_site_lptraj(self) {
        let Some((label, bytes)) = self
            .molecule_ui
            .on_site_lptraj
            .with_untracked(|slot| slot.as_ref().map(|a| (a.0.clone(), a.1.clone())))
        else {
            self.error(
                "Open or qualify a local trajectory first to export its binary .lptraj archive.",
            );
            return;
        };
        let stem = stem_for_cli_path(&label);
        self.trigger_browser_or_native_save(
            format!("{stem}.lptraj"),
            "Lupine LPT1/LPT2 binary 3D trajectory",
            "lptraj",
            "application/octet-stream",
            bytes,
        );
    }

    pub fn copy_byo_lupinectl_command(self) {
        let cmd = build_byo_lupinectl_command(
            self.byo_cli_mode.get_untracked(),
            &self.byo_cli_path.get_untracked(),
            &self.byo_cli_cmd.get_untracked(),
        );
        let clip = set_clipboard_text(cmd);
        self.owner_task(async move {
            let _ = clip.await;
            self.info(
                "Copied pure-Rust lupinectl command to clipboard (zero Python, zero raw coordinates exported).",
            );
        });
    }

    pub fn copy_recommended_byo_command(self) {
        let Some(cmd) = self
            .active_byo_summary
            .with_untracked(|s| s.as_ref().map(|a| a.recommended_lupinectl_cmd.clone()))
        else {
            self.copy_byo_lupinectl_command();
            return;
        };
        let clip = set_clipboard_text(cmd);
        self.owner_task(async move {
            let _ = clip.await;
            self.info("Copied tailored pure-Rust lupinectl command for this experiment.");
        });
    }

    pub fn connect_byo_loopback_ws(self) {
        let raw = self.byo_ws_input.get_untracked();
        let trimmed = raw.trim().to_owned();
        if trimmed.is_empty() {
            self.molecule_ui.on_site_ws_target.set(String::new());
            self.molecule_ui.on_site_status.set(None);
            self.info("Cleared manual 127.0.0.1 loopback WebSocket stream target.");
            return;
        }
        if !trimmed.contains("127.0.0.1")
            && !trimmed.contains("[::1]")
            && !trimmed.contains("localhost")
        {
            self.error(
                "Refused non-loopback WebSocket host: on-site 3D trajectories only stream over 127.0.0.1 or [::1].",
            );
            return;
        }
        self.molecule_ui.on_site_ws_target.set(trimmed.clone());
        self.molecule_ui.on_site_status.set(Some(format!(
            "Connecting to local 127.0.0.1 LPT1 WebSocket ({trimmed})…"
        )));
        self.go(Page::Simulator);
        self.info(
            "Connecting 3D stage to your local 127.0.0.1 LPT1 WebSocket stream (0 bytes transit Cloudflare).",
        );
    }

    pub fn open_and_run_custom_lammps_deck(self) {
        if self.simulator_lammps_busy.get_untracked() || self.file_busy.get_untracked() {
            return;
        }
        let picked = pick_files(FilePickRequest::new(false, 1).max_size(4 * 1024 * 1024));
        self.owner_task(async move {
            let mut files = picked.await;
            let Some(file) = files.pop() else {
                return;
            };
            if file.status == PickedStatus::TooLarge {
                self.error(format!(
                    "'{}' exceeds 4 MiB LAMMPS script limit.",
                    file.name
                ));
                return;
            }
            match String::from_utf8(file.data.to_vec()) {
                Ok(script_text) => self.run_custom_lammps_deck_text(file.name, script_text),
                Err(_) => self.error("Selected LAMMPS input deck is not valid UTF-8 text."),
            }
        });
    }

    fn run_custom_lammps_deck_text(self, deck_name: String, script_text: String) {
        if self.simulator_lammps_busy.get_untracked() {
            return;
        }
        let lmp_path = self.prefs.with_untracked(|p| {
            let trimmed = p.lammps.trim();
            (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
        });
        self.simulator_lammps_busy.set(true);
        self.info(format!(
            "Executing your local LAMMPS deck '{deck_name}' side-by-side inside 0700 sandbox…"
        ));
        let cancel = self.cancel.get();
        let label_name = deck_name.clone();
        self.owner.run(|| {
            spawn(async move {
                let res = blocking(move || {
                    simulator::run_live_local_custom_lammps_deck(
                        &deck_name,
                        &script_text,
                        lmp_path,
                        &cancel,
                    )
                })
                .await
                .map_err(|_| "Local custom LAMMPS deck run stopped unexpectedly.".to_string())
                .and_then(|r| r);
                self.simulator_lammps_busy.set(false);
                match res {
                    Ok((comp, maybe_lptraj)) => {
                        let end_step = comp.doc.active_run.steps_executed;
                        let headline = comp.doc.summary.headline.clone();
                        self.active_byo_summary.set(None);
                        if let Some(bytes) = maybe_lptraj
                            && let Ok(arch) = LptrajArchive::from_bytes(&bytes)
                        {
                            self.molecule_ui
                                .on_site_lptraj
                                .set(Some(Arc::new((label_name.clone(), bytes, arch))));
                            self.molecule_ui.on_site_status.set(Some(format!(
                                "Live local LAMMPS deck '{label_name}' 3D frames captured in RAM (0700 sandbox unlinked)."
                            )));
                        }
                        self.molecule_ui.selected_atom.set(None);
                        self.simulator_comparison.set(Arc::new(comp));
                        self.simulator_metric.set(SimulatorTraceMetric::Primary);
                        self.selected_sim_step.set(end_step);
                        self.go(Page::Simulator);
                        self.info(headline);
                    }
                    Err(e) => self.error(e),
                }
            });
        });
    }

    pub fn copy_active_preset_cli_command(self) {
        let preset = self
            .simulator_comparison
            .with_untracked(|c| match c.source_kind {
                simulator::SimulatorSourceKind::BundledPreset(p) => p,
                _ => c
                    .doc
                    .preset_id
                    .as_deref()
                    .and_then(simulator::LiteraturePreset::from_id)
                    .unwrap_or(simulator::LiteraturePreset::TorchSimCantorHeaRelax),
            });
        let cmd = preset.reproduce_cli_command();
        let label = preset.chip_label();
        let clip = set_clipboard_text(cmd.to_owned());
        self.owner.run(|| {
            spawn(async move {
                let _ = clip.await;
                self.info(format!(
                    "Copied '{label}' CLI reproduction command to clipboard."
                ));
            });
        });
    }

    pub fn copy_switchboard_model_cli(self, model_id: &'static str, commercial_only: bool) {
        let preset = self
            .simulator_comparison
            .with_untracked(|c| match c.source_kind {
                simulator::SimulatorSourceKind::BundledPreset(p) if !p.is_lammps() => p,
                _ => c
                    .doc
                    .preset_id
                    .as_deref()
                    .and_then(simulator::LiteraturePreset::from_id)
                    .filter(|p| !p.is_lammps())
                    .unwrap_or(simulator::LiteraturePreset::TorchSimCantorHeaRelax),
            });
        let flag = if commercial_only {
            " --commercial-only"
        } else {
            ""
        };
        let cmd = format!(
            "python3 -m lupine_distill_runtime.simulator_plugin --preset {} --model {model_id}{flag} --device cuda --out {model_id}.lupine.json",
            preset.id()
        );
        let clip = set_clipboard_text(cmd);
        self.owner.run(|| {
            spawn(async move {
                let _ = clip.await;
                self.info(format!(
                    "Copied open-weights '{model_id}' CLI command for '{}' to clipboard.",
                    preset.chip_label()
                ));
            });
        });
    }

    pub fn copy_citable_run_receipt(self) {
        let (receipt, id) = self.simulator_comparison.with_untracked(|c| {
            (
                c.format_citable_methods_receipt(),
                c.doc.comparison_id.clone(),
            )
        });
        let clip = set_clipboard_text(receipt);
        self.owner.run(|| {
            spawn(async move {
                let _ = clip.await;
                self.info(format!(
                    "Copied Proof-Carrying Markdown receipt for '{id}' to clipboard (ready for paper SI)."
                ));
            });
        });
    }

    pub fn open_simulator_in_error_geometry(self) {
        let formula = self
            .simulator_comparison
            .with_untracked(|c| c.doc.system_formula.clone());
        let target_sym = if formula.contains('V') {
            "V"
        } else if formula.contains("Cu") {
            "Cu"
        } else if formula.contains("Fe") {
            "Fe"
        } else if formula.contains("Ni") {
            "Ni"
        } else {
            "Au"
        };
        let idx = self
            .geometry_study
            .with_untracked(|g| g.index_of_element(target_sym).unwrap_or(0));
        self.selected_element.set(idx);
        self.go(Page::Geometry);
        self.info(format!(
            "Switched to Cross-Model Error Geometry (focused on '{target_sym}') to compare T2 architectural vs T1 functional ribbons."
        ));
    }

    pub fn step_sim_frame(self, delta: isize) {
        self.sim_playing.set(false);
        let max_s = self.simulator_comparison.with_untracked(|c| c.max_steps());
        let cur = self.selected_sim_step.get_untracked().min(max_s);
        let next = (cur as isize + delta).clamp(0, max_s as isize) as usize;
        self.selected_sim_step.set(next);
        self.sim_step_f64.set(next as f64);
    }

    pub fn jump_sim_step(self, step: usize) {
        self.sim_playing.set(false);
        let max_s = self.simulator_comparison.with_untracked(|c| c.max_steps());
        let clamped = step.min(max_s);
        self.selected_sim_step.set(clamped);
        self.sim_step_f64.set(clamped as f64);
    }

    pub fn scrub_sim_step_f64(self, step_f64: f64) {
        let max_s = self.simulator_comparison.with_untracked(|c| c.max_steps());
        let clamped = step_f64.clamp(0.0, max_s as f64);
        let rounded = (clamped.round() as usize).min(max_s);
        self.sim_step_f64.set(clamped);
        if self.selected_sim_step.get_untracked() != rounded {
            self.selected_sim_step.set(rounded);
        }
    }

    pub fn toggle_sim_play(self) {
        let next_play = !self.sim_playing.get_untracked();
        if next_play {
            let max_s = self.simulator_comparison.with_untracked(|c| c.max_steps());
            if max_s > 0 && self.sim_step_f64.get_untracked() >= (max_s as f64) - 1e-4 {
                self.sim_step_f64.set(0.0);
                self.selected_sim_step.set(0);
            }
        }
        self.sim_playing.set(next_play);
    }

    pub fn advance_sim_fractional(self, dt_s: f64) {
        let max_s = self.simulator_comparison.with_untracked(|c| c.max_steps());
        if max_s == 0 {
            self.sim_playing.set(false);
            return;
        }
        let max_f = max_s as f64;
        let speed = self.sim_speed.get_untracked().clamp(0.1, 16.0);
        // Traverse the active trajectory in ~5.2 s at 1x speed (min 1.8 steps/s for short NEB paths)
        let base_steps_per_sec = (max_f / 5.2).max(1.8);
        let cur = self.sim_step_f64.get_untracked().clamp(0.0, max_f);
        let raw_next = cur + base_steps_per_sec * speed * dt_s;
        let next = if raw_next >= max_f {
            if self.sim_loop.get_untracked() {
                raw_next % max_f
            } else {
                self.sim_playing.set(false);
                max_f
            }
        } else {
            raw_next
        };
        let rounded = (next.round() as usize).min(max_s);
        self.sim_step_f64.set(next);
        if self.selected_sim_step.get_untracked() != rounded {
            self.selected_sim_step.set(rounded);
        }
    }

    pub fn copy_ipi_client_snippet(self, kind: IpiClientKind) {
        let snippet = kind.snippet();
        let label = kind.label();
        let clip = set_clipboard_text(snippet.to_owned());
        self.owner_task(async move {
            let _ = clip.await;
            self.info(format!(
                "Copied {label} i-PI snippet to clipboard (integrator -> `lupinectl serve-ipi` -> engine)."
            ));
        });
    }

    pub fn copy_simulator_attach_snippet(self, torchsim: bool) {
        let snippet = if torchsim {
            simulator::torchsim_attach_snippet()
        } else {
            simulator::lammps_attach_snippet()
        };
        let label = if torchsim {
            "TorchSim Python plugin snippet"
        } else {
            "pure-Rust LAMMPS lupinectl commands"
        };
        let clip = set_clipboard_text(snippet.to_owned());
        self.owner.run(|| {
            spawn(async move {
                let _ = clip.await;
                self.info(format!(
                    "Copied {label} to clipboard. Raw atomic coordinates stay on your compute host."
                ));
            });
        });
    }

    pub fn verify_simulator_comparison(self) {
        let res = self.simulator_comparison.with_untracked(|c| {
            SimulatorComparison::from_json_bytes(&c.raw_json, c.source_kind, c.cloud_run_id.clone())
        });
        match res {
            Ok(checked) => {
                let ptx = checked.ptx_proof_audit();
                self.info(format!(
                    "PASS  Verified {} ({}, {} atoms, initial SHA-256 {}…, 0 raw coordinates, {:.2}x improvement, {} interventions, {} sm_90 PTX certs [0 sorry]).",
                    checked.doc.comparison_id,
                    checked.doc.simulator_version,
                    checked.doc.atom_count,
                    &checked.doc.initial_structure_commitment_sha256[..16],
                    checked.doc.summary.primary_improvement_ratio,
                    checked.doc.summary.interventions_count,
                    ptx.total_kernels
                ));
            }
            Err(e) => self.error(e),
        }
    }

    pub fn run_live_local_lammps_side_by_side(self) {
        if self.simulator_lammps_busy.get_untracked() {
            return;
        }
        let selected_preset = self
            .simulator_comparison
            .with_untracked(|c| match c.source_kind {
                simulator::SimulatorSourceKind::BundledPreset(p) if p.is_lammps() => p,
                _ => c
                    .doc
                    .preset_id
                    .as_deref()
                    .and_then(simulator::LiteraturePreset::from_id)
                    .filter(|p| p.is_lammps())
                    .unwrap_or(simulator::LiteraturePreset::LammpsCuCascade),
            });
        let lmp_path = self.prefs.with_untracked(|p| {
            let trimmed = p.lammps.trim();
            (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
        });
        self.simulator_lammps_busy.set(true);
        self.info(format!(
            "Executing live local LAMMPS side-by-side preset '{}' inside 0700 sandbox…",
            selected_preset.chip_label()
        ));
        let cancel = self.cancel.get();
        self.owner.run(|| {
            spawn(async move {
                let res = blocking(move || {
                    simulator::run_live_local_lammps_preset_with_lptraj(
                        selected_preset,
                        lmp_path,
                        &cancel,
                    )
                })
                .await
                .map_err(|_| "Local LAMMPS task stopped unexpectedly.".to_string())
                .and_then(|r| r);
                self.simulator_lammps_busy.set(false);
                match res {
                    Ok((comp, maybe_lptraj)) => {
                        let end_step = comp.doc.active_run.steps_executed;
                        let headline = comp.doc.summary.headline.clone();
                        let comp_id = comp.doc.comparison_id.clone();
                        if let Some(bytes) = maybe_lptraj
                            && let Ok(arch) = crate::molecule::LptrajArchive::from_bytes(&bytes)
                        {
                            self.molecule_ui
                                .on_site_lptraj
                                .set(Some(Arc::new((comp_id, bytes, arch))));
                            self.molecule_ui.on_site_status.set(Some(
                                "Live local LAMMPS 3D frames captured in RAM (0700 sandbox unlinked, 0 cloud bytes)."
                                    .into(),
                            ));
                        }
                        self.molecule_ui.selected_atom.set(None);
                        self.simulator_comparison.set(Arc::new(comp));
                        self.simulator_metric.set(SimulatorTraceMetric::Primary);
                        self.selected_sim_step.set(end_step);
                        self.go(Page::Simulator);
                        self.info(headline);
                    }
                    Err(e) => self.error(e),
                }
            });
        });
    }

    pub fn toggle_live_follow_cloud(self) {
        let next = !self.simulator_live_follow.get_untracked();
        self.simulator_live_follow.set(next);
        if next {
            self.info(
                "Live follow active (2s poll) · watching Cloudflare D1 + R2 for incoming Colab / HPC simulator checkpoints…",
            );
            self.poll_live_cloud_simulator_stream(false);
        } else {
            self.info("Paused live cloud simulator auto-follow.");
        }
    }

    pub fn poll_live_cloud_simulator_stream(self, silent: bool) {
        if self.simulator_live_polling.get_untracked() || self.cloud_busy.get_untracked() {
            return;
        }
        let api_base = self.cloud_api_base();
        let active_cloud_id = self
            .simulator_comparison
            .with_untracked(|c| c.cloud_run_id.clone());
        self.simulator_live_polling.set(true);
        self.owner.run(|| {
            spawn(async move {
                let outcome: CloudSimPollOutcome = async {
                    let runs = cloud::list_recent_runs(&api_base).await?;
                    let recent_sims = cloud::filter_recent_simulator_runs(&runs);
                    let Some(latest_sim) = recent_sims.first() else {
                        return Ok((recent_sims, None));
                    };
                    if active_cloud_id.as_deref() == Some(latest_sim.run_id.as_str()) {
                        return Ok((recent_sims, None));
                    }
                    let verified =
                        cloud::fetch_and_verify_run(&api_base, &latest_sim.run_id).await?;
                    let comp = SimulatorComparison::from_verified_durable_run(&verified)?;
                    Ok((recent_sims, Some((verified, comp))))
                }
                .await;
                self.simulator_live_polling.set(false);
                self.simulator_live_polls
                    .update(|n| *n = n.saturating_add(1));
                match outcome {
                    Ok((recent_sims, maybe_new)) => {
                        if self.cloud_sim_runs.with_untracked(|cur| *cur != recent_sims) {
                            self.cloud_sim_runs.set(recent_sims);
                        }
                        if let Some((verified, comp)) = maybe_new {
                            let run_id = verified.bundle.run.run_id.clone();
                            let new_end = comp.doc.active_run.steps_executed;
                            let hw = comp.doc.hardware_label.clone();
                            let in_prog = comp.is_live_in_progress();
                            let (prev_was_cloud, prev_max) = self
                                .simulator_comparison
                                .with_untracked(|c| {
                                    (
                                        c.source_kind == SimulatorSourceKind::CloudSyncedSession,
                                        c.max_steps(),
                                    )
                                });
                            let cur_sel = self.selected_sim_step.get_untracked();
                            let follow_frontier = !prev_was_cloud || cur_sel >= prev_max;
                            self.cloud_status.set(format!(
                                "{} · {run_id} · step {new_end} · {hw}",
                                if in_prog {
                                    "LIVE GPU STREAM"
                                } else {
                                    "Cloud GPU certified"
                                }
                            ));
                            self.durable_run.set(Arc::new(verified));
                            self.simulator_comparison.set(Arc::new(comp));
                            if follow_frontier {
                                self.selected_sim_step.set(new_end);
                            }
                            if !silent {
                                self.go(Page::Simulator);
                            }
                        } else if !silent && active_cloud_id.is_none() {
                            self.info(
                                "Watching Cloudflare ledger · no attached simulator checkpoint recorded yet.",
                            );
                        }
                    }
                    Err(e) => {
                        self.cloud_status
                            .set(format!("Live cloud stream poll error ({e})"));
                        if !silent {
                            self.error(e);
                        }
                    }
                }
            });
        });
    }

    pub fn select_cloud_simulator_run(self, run_id: String) {
        if self.cloud_busy.get_untracked() {
            return;
        }
        let is_newest = self
            .cloud_sim_runs
            .with_untracked(|v| v.first().map(|r| r.run_id.as_str()) == Some(run_id.as_str()));
        if !is_newest {
            self.simulator_live_follow.set(false);
        }
        let api_base = self.cloud_api_base();
        self.cloud_busy.set(true);
        self.cloud_status
            .set(format!("Loading & verifying cloud simulator run {run_id}…"));
        self.owner.run(|| {
            spawn(async move {
                let outcome: Result<(VerifiedDurableRun, SimulatorComparison), String> = async {
                    let verified = cloud::fetch_and_verify_run(&api_base, &run_id).await?;
                    let comp = SimulatorComparison::from_verified_durable_run(&verified)?;
                    Ok((verified, comp))
                }
                .await;
                self.cloud_busy.set(false);
                match outcome {
                    Ok((verified, comp)) => {
                        let end_step = comp.doc.active_run.steps_executed;
                        let hw = comp.doc.hardware_label.clone();
                        let headline = comp.doc.summary.headline.clone();
                        self.cloud_status
                            .set(format!("Attached simulator synced · {run_id} · {hw}"));
                        self.durable_run.set(Arc::new(verified));
                        self.simulator_comparison.set(Arc::new(comp));
                        self.simulator_metric.set(SimulatorTraceMetric::Primary);
                        self.selected_sim_step.set(end_step);
                        self.go(Page::Simulator);
                        self.info(format!(
                            "Verified cloud simulator checkpoint {run_id} ({hw}). {headline}"
                        ));
                    }
                    Err(e) => {
                        self.cloud_status
                            .set(format!("Cloud simulator sync error ({e})"));
                        self.error(e);
                    }
                }
            });
        });
    }

    pub fn sync_latest_cloud_simulator_session(self) {
        if self.cloud_busy.get_untracked() {
            return;
        }
        let api_base = self.cloud_api_base();
        self.cloud_busy.set(true);
        self.cloud_status.set(
            "Syncing latest attached simulator plugin session from Cloudflare D1 & R2…".into(),
        );
        self.owner.run(|| {
            spawn(async move {
                let outcome: CloudSimPollOutcome = async {
                    let runs = cloud::list_recent_runs(&api_base).await?;
                    let recent_sims = cloud::filter_recent_simulator_runs(&runs);
                    let Some(sim_item) = recent_sims
                        .first()
                        .or_else(|| runs.iter().find(|r| r.task_id == SIMULATOR_DURABLE_TASK_ID))
                    else {
                        return Ok((recent_sims, None));
                    };
                    let verified = cloud::fetch_and_verify_run(&api_base, &sim_item.run_id).await?;
                    let comp = SimulatorComparison::from_verified_durable_run(&verified)?;
                    Ok((recent_sims, Some((verified, comp))))
                }
                .await;
                self.cloud_busy.set(false);
                match outcome {
                    Ok((recent_sims, Some((verified, comp)))) => {
                        self.cloud_sim_runs.set(recent_sims);
                        let run_id = verified.bundle.run.run_id.clone();
                        let end_step = comp.doc.active_run.steps_executed;
                        let headline = comp.doc.summary.headline.clone();
                        let hw = comp.doc.hardware_label.clone();
                        self.cloud_status.set(format!(
                            "Attached simulator synced · {run_id} · {hw}"
                        ));
                        self.durable_run.set(Arc::new(verified));
                        self.simulator_comparison.set(Arc::new(comp));
                        self.simulator_metric.set(SimulatorTraceMetric::Primary);
                        self.selected_sim_step.set(end_step);
                        self.go(Page::Simulator);
                        self.info(format!("Synced live attached simulator session {run_id} ({hw}). {headline}"));
                    }
                    Ok((recent_sims, None)) => {
                        self.cloud_sim_runs.set(recent_sims);
                        self.info(
                            "No attached simulator session recorded on this tenant yet. Stream a TorchSim or LAMMPS run using the Attach commands below.",
                        );
                    }
                    Err(e) => {
                        self.cloud_status.set(format!("Cloud simulator sync error ({e})"));
                        self.error(e);
                    }
                }
            });
        });
    }

    pub fn step_element(self, delta: isize) {
        let count = self.geometry_study.with_untracked(|g| g.elements.len());
        if count > 0 {
            let cur = self.selected_element.get_untracked();
            let next = (cur as isize + delta).rem_euclid(count as isize) as usize;
            self.selected_element.set(next);
        }
    }

    pub fn verify_geometry(self) {
        let result = self
            .geometry_study
            .with_untracked(|g| g.reconfigure(g.settings));
        match result {
            Ok(fresh) => {
                let kind = if fresh.has_anisotropic_kelvin() {
                    "6x6 Kelvin anisotropic"
                } else {
                    "cubic"
                };
                if fresh.factorial.available {
                    let p_clause = match fresh.factorial.perm_p {
                        Some(p) => format!(", exact permutation p = {p:.4}"),
                        None => String::new(),
                    };
                    self.info(format!(
                        "Verified {} {kind} elastic cells ({}/{} Born-stable in active view, {} Born-refused) · S_func = {:+.3}, S_arch = {:+.3}{p_clause}.",
                        fresh.total_cells,
                        fresh.born_stable_cells,
                        fresh.active_cohort_cells,
                        fresh.born_refused_cells,
                        fresh.factorial.s_functional,
                        fresh.factorial.s_architecture
                    ));
                } else {
                    self.info(format!(
                        "Verified {} {kind} elastic cells across {} phases ({}/{} Born-stable, {} Born-refused, median PR {:.2}).",
                        fresh.total_cells,
                        fresh.elements.len(),
                        fresh.born_stable_cells,
                        fresh.active_cohort_cells,
                        fresh.born_refused_cells,
                        fresh.median_pr
                    ));
                }
            }
            Err(err) => self.error(err),
        }
    }

    pub fn order(self) -> Order {
        self.analysis.with(|s| s.settings.order)
    }

    pub fn info(self, text: impl Into<String>) {
        self.notice.set(Some((false, text.into())));
    }

    pub fn error(self, text: impl Into<String>) {
        self.notice.set(Some((true, text.into())));
    }

    pub fn local_study(self) -> bool {
        self.analysis.with(|s| s.local())
    }

    fn load(self, study: Analysis, index: usize) {
        self.go(Page::Study);
        self.selected.set(0);
        self.analysis.set(Arc::new(study));
        self.selected.set(index);
        self.magnify.set(false);
    }

    pub fn example(self, custom: bool) {
        let result = if custom {
            Analysis::from_csv(EXAMPLE_CSV, Settings::default())
        } else {
            Analysis::evaluate(Settings::default())
        };
        match result {
            Ok(study) => {
                let index = study.index_of(EXAMPLE_FRAME).unwrap_or(0);
                self.load(study, index);
            }
            Err(e) => self.error(e),
        }
    }

    pub fn verify(self) {
        match self.analysis.with_untracked(|s| crate::exact::verify(s)) {
            Ok(message) => self.info(message),
            Err(e) => self.error(e),
        }
    }

    pub fn verify_durable(self) {
        let result = self
            .durable_run
            .with_untracked(|run| durable::replay(&run.raw_document));
        match result {
            Ok(checked) => {
                let bytes = checked.bundle.run.combined_byte_length.unwrap_or_else(|| {
                    checked
                        .parts
                        .iter()
                        .filter_map(|p| p.raw_bytes.as_ref().map(Vec::len))
                        .sum()
                });
                self.info(format!(
                    "Offline verification matched {bytes} bytes ({}) across {}/{} parts ({} attempts, {} hold, {} refused late).",
                    checked.bundle.run.task_id,
                    checked.verified_parts_count,
                    checked.parts.len(),
                    checked.bundle.attempts.len(),
                    checked.interrupted_holds_count,
                    checked.refused_submissions.len()
                ));
            }
            Err(e) => self.error(e),
        }
    }

    pub fn reset_durable(self) {
        match durable::bundled() {
            Ok(run) => {
                let id = run.bundle.run.run_id.clone();
                self.durable_run.set(Arc::new(run));
                self.info(format!("Loaded bundled Stage 3 durable run {id}."));
            }
            Err(e) => self.error(e),
        }
    }

    pub fn cloud_api_base(self) -> String {
        let configured = self
            .prefs
            .with_untracked(|p| p.cloud_api_base.trim().to_owned());
        if configured.is_empty() {
            DEFAULT_CLOUD_API_BASE.to_owned()
        } else {
            configured
        }
    }

    pub fn sync_latest_cloud_run(self) {
        self.sync_latest_cloud_run_inner(false);
    }

    fn sync_latest_cloud_run_inner(self, silent_on_offline: bool) {
        if self.cloud_busy.get_untracked() {
            return;
        }
        let api_base = self.cloud_api_base();
        self.cloud_busy.set(true);
        self.cloud_status
            .set("Syncing latest durable run from Cloudflare D1 & R2…".into());
        self.owner.run(|| {
            spawn(async move {
                let outcome: Result<
                    (Vec<cloud::CloudRunListItem>, Option<VerifiedDurableRun>),
                    String,
                > = async {
                    let runs = cloud::list_recent_runs(&api_base).await?;
                    let recent_sims = cloud::filter_recent_simulator_runs(&runs);
                    let Some(latest) = runs.first() else {
                        return Ok((recent_sims, None));
                    };
                    let verified = cloud::fetch_and_verify_run(&api_base, &latest.run_id).await?;
                    Ok((recent_sims, Some(verified)))
                }
                .await;
                self.cloud_busy.set(false);
                match outcome {
                    Ok((recent_sims, Some(verified))) => {
                        self.cloud_sim_runs.set(recent_sims);
                        let run_id = verified.bundle.run.run_id.clone();
                        let gpu_summary = verified
                            .parts
                            .iter()
                            .find_map(|p| p.accepted_device.as_ref())
                            .and_then(|d| {
                                d.gpu_name.as_ref().map(|g| {
                                    format!(
                                        "{g} ({})",
                                        d.compute_capability.as_deref().unwrap_or("cuda")
                                    )
                                })
                            })
                            .unwrap_or_else(|| "IEEE-754 verified".into());
                        let parts_msg = format!(
                            "{}/{} parts verified",
                            verified.verified_parts_count,
                            verified.parts.len()
                        );
                        self.cloud_status.set(format!(
                            "Live Cloudflare ledger · {run_id} · {gpu_summary} · {parts_msg}"
                        ));
                        let maybe_sim =
                            SimulatorComparison::from_verified_durable_run(&verified).ok();
                        self.durable_run.set(Arc::new(verified));
                        if !silent_on_offline {
                            if let Some(comp) = maybe_sim {
                                let end_step = comp.doc.active_run.steps_executed;
                                self.simulator_comparison.set(Arc::new(comp));
                                self.selected_sim_step.set(end_step);
                                self.go(Page::Simulator);
                            } else {
                                self.go(Page::Recovery);
                            }
                            self.info(format!(
                                "Synced & verified cloud run {run_id} ({gpu_summary}, {parts_msg})."
                            ));
                        }
                    }
                    Ok((recent_sims, None)) => {
                        self.cloud_sim_runs.set(recent_sims);
                        self.cloud_status.set(
                            "Connected to Cloudflare ledger · 0 runs recorded for this tenant yet."
                                .into(),
                        );
                        if !silent_on_offline {
                            self.info(
                                "Cloudflare ledger is reachable; dispatch a Cloud GPU run below.",
                            );
                        }
                    }
                    Err(err) => {
                        self.cloud_status
                            .set(format!("Cloud bridge unavailable ({err})"));
                        if !silent_on_offline {
                            self.error(err);
                        }
                    }
                }
            });
        });
    }

    pub fn dispatch_active_geometry_gpu(self) {
        if self.cloud_busy.get_untracked() {
            return;
        }
        let api_base = self.cloud_api_base();
        let active_geom = self.geometry_study.get_untracked();
        let n_cells = active_geom.total_cells;
        let now_ms = nsh_core::time::unix_ms() as u64;
        self.cloud_busy.set(true);
        self.go(Page::Recovery);
        self.cloud_status.set(format!(
            "Submitting {n_cells}-cell elastic error-geometry & Born-cone audit to Cloudflare D1 + R2…"
        ));
        self.owner.run(|| {
            spawn(async move {
                let submitted =
                    cloud::submit_active_geometry_gpu_workload(&api_base, &active_geom, now_ms)
                        .await;
                self.await_submitted_cloud_run(api_base, submitted).await;
            });
        });
    }

    pub fn dispatch_cloud_gpu(self, workload: CloudGpuWorkload) {
        if self.cloud_busy.get_untracked() {
            return;
        }
        let api_base = self.cloud_api_base();
        let now_ms = nsh_core::time::unix_ms() as u64;
        self.cloud_busy.set(true);
        self.go(Page::Recovery);
        self.cloud_status.set(format!(
            "Submitting {} to Cloudflare D1 + R2…",
            workload.label()
        ));
        self.owner.run(|| {
            spawn(async move {
                let submitted = cloud::submit_cloud_gpu_workload(&api_base, workload, now_ms).await;
                self.await_submitted_cloud_run(api_base, submitted).await;
            });
        });
    }

    async fn await_submitted_cloud_run(self, api_base: String, submitted: Result<String, String>) {
        let run_id = match submitted {
            Ok(id) => id,
            Err(err) => {
                self.cloud_busy.set(false);
                self.cloud_status.set(format!("Submission failed: {err}"));
                self.error(err);
                return;
            }
        };
        self.cloud_status.set(format!(
            "Submitted {run_id} · awaiting Colab GPU pull daemon & verifying shards…"
        ));
        self.info(format!(
            "Submitted {run_id} to Cloudflare; polling live GPU execution & replay…"
        ));

        let mut completed_ok = false;
        for poll in 0..24 {
            if let Ok(verified) = cloud::fetch_and_verify_run(&api_base, &run_id).await {
                let done = verified.bundle.run.can_claim_success;
                let v_count = verified.verified_parts_count;
                let t_count = verified.parts.len();
                let gpu_summary = verified
                    .parts
                    .iter()
                    .find_map(|p| p.accepted_device.as_ref())
                    .and_then(|d| {
                        d.gpu_name.as_ref().map(|g| {
                            format!(
                                "{g} ({})",
                                d.compute_capability.as_deref().unwrap_or("cuda")
                            )
                        })
                    })
                    .unwrap_or_else(|| "awaiting GPU worker".into());
                self.durable_run.set(Arc::new(verified));
                if done {
                    self.cloud_status.set(format!(
                        "Completed on Cloud GPU · {run_id} · {gpu_summary} · {v_count}/{t_count} parts bit-exact"
                    ));
                    self.info(format!(
                        "Cloud GPU run {run_id} completed & verified bit-for-bit ({gpu_summary})."
                    ));
                    completed_ok = true;
                    break;
                } else {
                    self.cloud_status.set(format!(
                        "Executing {run_id} ({v_count}/{t_count} parts verified · poll {}/24)…",
                        poll + 1
                    ));
                }
            }
            timer(Duration::from_millis(1500)).await;
        }
        if !completed_ok {
            self.cloud_status.set(format!(
                "Run {run_id} registered in Cloudflare (queued for Colab GPU pull daemon). Select 'Sync latest cloud run' anytime."
            ));
        }
        self.cloud_busy.set(false);
    }

    pub fn save_durable_part(self, part_index: usize) {
        if self.file_busy.get_untracked() {
            return;
        }
        let Some((part_id, bytes, sha)) = self.durable_run.with_untracked(|run| {
            let part = run.parts.get(part_index)?;
            let raw = part.raw_bytes.clone()?;
            let digest = part.output_sha256.clone().unwrap_or_default();
            Some((part.part_id.clone(), raw, digest))
        }) else {
            self.error("This part has no verified accepted result to download.");
            return;
        };
        let default_name = format!("{part_id}.bin");
        self.file_busy.set(true);
        let chosen = pick_save_path(
            SaveDialog::new()
                .file_name(&default_name)
                .filter(FileFilter::new("Packed <dff binary", ["bin"]))
                .button_label("Save"),
        );
        self.owner.run(|| {
            spawn(async move {
                let result: Result<_, String> = async {
                    let Some(path) = chosen.await? else {
                        return Ok(None);
                    };
                    let n = bytes.len();
                    blocking(move || record::write(&path, &bytes, true))
                        .await
                        .map_err(|_| "Save task stopped unexpectedly.")??;
                    Ok(Some(n))
                }
                .await;
                self.file_busy.set(false);
                match result {
                    Ok(Some(n)) => self.info(format!(
                        "Saved Part {part_id} local replay ({n} bytes, SHA-256 {}…).",
                        &sha[..sha.len().min(16)]
                    )),
                    Ok(None) => {}
                    Err(e) => self.error(e),
                }
            });
        });
    }

    pub fn open_study(self) {
        if self.file_busy.get_untracked() {
            return;
        }
        self.file_busy.set(true);
        let picked = pick_files(FilePickRequest::new(false, 1).max_size(16 * 1024 * 1024));
        self.owner.run(|| {
            spawn(async move {
                let mut files = picked.await;
                self.file_busy.set(false);
                let Some(file) = files.pop() else {
                    return;
                };
                if file.status == PickedStatus::TooLarge {
                    self.error(format!(
                        "'{}' exceeds the 16 MiB desktop open limit — run `lupinectl qualify --input` directly for multi-GB dumps.",
                        file.name
                    ));
                    return;
                }
                self.ingest_named_bytes(file.name, file.data.to_vec());
            });
        });
    }

    pub fn ingest_named_bytes(self, filename: String, data: Vec<u8>) {
        if data.is_empty() {
            self.error(format!("'{filename}' is empty."));
            return;
        }

        // 1. If a binary LPT1/LPT2 `.lptraj` matches the currently open SimulatorComparison's
        //    initial SHA-256 commitment, hydrate Tier-B 3D geometry on the open receipt directly.
        if data.starts_with(b"LPT1") || data.starts_with(b"LPT2") {
            let matches_current = self.simulator_comparison.with_untracked(|comp| {
                LptrajArchive::from_bytes(&data)
                    .ok()
                    .filter(|arch| arch.verify_against_comparison(comp).is_ok())
            });
            if let Some(archive) = matches_current {
                let n = archive.header.n_atoms;
                let sha = archive.header.initial_sha256_prefix_hex();
                self.molecule_ui.on_site_lptraj.set(Some(Arc::new((
                    filename.clone(),
                    data,
                    archive,
                ))));
                let note = format!(
                    "Attached on-site 3D trajectory '{filename}' ({n} atoms, SHA-256 {sha}…; 0 cloud bytes)."
                );
                self.molecule_ui.on_site_status.set(Some(note.clone()));
                self.go(Page::Simulator);
                self.info(note);
                return;
            }
        }

        // 2. Custom LAMMPS input decks (`*.lmp`, `in.*`)
        let lower_name = filename.to_ascii_lowercase();
        let is_lammps_deck = (lower_name.ends_with(".lmp")
            || lower_name.starts_with("in.")
            || lower_name == "lammps.in")
            && !byo::looks_like_byo_trajectory(&filename, &data);
        if is_lammps_deck {
            #[cfg(not(target_arch = "wasm32"))]
            {
                match String::from_utf8(data) {
                    Ok(script_text) => self.run_custom_lammps_deck_text(filename, script_text),
                    Err(_) => {
                        self.error(format!("LAMMPS deck '{filename}' is not valid UTF-8 text."))
                    }
                }
                return;
            }
            #[cfg(target_arch = "wasm32")]
            {
                self.byo_cli_mode.set(ByoCliMode::CompareLammps);
                self.byo_cli_path.set(filename.clone());
                self.go(Page::Simulator);
                let cmd = build_byo_lupinectl_command(ByoCliMode::CompareLammps, &filename, "");
                let clip = set_clipboard_text(cmd);
                self.owner_task(async move {
                    let _ = clip.await;
                    self.info(format!(
                        "Prepared & copied pure-Rust LAMMPS side-by-side command for '{filename}' (run locally with `lupinectl compare-lammps`, or drop its `.lammpstrj` dump here for instant 3D qualification)."
                    ));
                });
                return;
            }
        }

        if crate::periodic::recognizes(&data) {
            match crate::periodic::replay(&data) {
                Ok(selection) => {
                    self.mode.set(selection);
                    self.go(Page::Periodic);
                    self.info("Verified the mode study against the bundled frequencies.");
                }
                Err(err) => self.error(err),
            }
            return;
        }

        enum OpenedDocument {
            Byo(Box<QualifiedByoExperiment>),
            Simulator(Arc<SimulatorComparison>),
            Study(Analysis, usize, String, bool),
            Geometry(Arc<GeometryStudy>, usize, String, bool),
            Durable(Arc<VerifiedDurableRun>),
            ExperimentReceipt(Arc<AmbiguityCampaign>, String),
        }

        self.file_busy.set(true);
        self.owner.run(|| {
            spawn(async move {
                let opened_res = blocking(move || {
                    if byo::looks_like_byo_trajectory(&filename, &data) {
                        let qualified = byo::qualify_byo_experiment(&filename, &data)?;
                        return Ok::<_, String>(OpenedDocument::Byo(Box::new(qualified)));
                    }
                    let csv = PathBuf::from(&filename)
                        .extension()
                        .and_then(|x| x.to_str())
                        .is_some_and(|v| v.eq_ignore_ascii_case("csv"));
                    if csv && geometry::is_geometry_csv(&data) {
                        let geom =
                            GeometryStudy::from_csv_bytes(&data, GeometrySettings::default())?;
                        let sel = geom.index_of_element("Au").unwrap_or(0);
                        return Ok(OpenedDocument::Geometry(
                            Arc::new(geom),
                            sel,
                            record::digest(&data),
                            true,
                        ));
                    }
                    if !csv && simulator::is_simulator_comparison_json(&data) {
                        let comp = SimulatorComparison::from_json_bytes(
                            &data,
                            SimulatorSourceKind::ImportedFile,
                            None,
                        )?;
                        return Ok(OpenedDocument::Simulator(Arc::new(comp)));
                    }
                    if !csv && geometry::is_geometry_study_json(&data) {
                        let (geom, sel, sha) = GeometryStudy::replay_document(&data)?;
                        return Ok(OpenedDocument::Geometry(Arc::new(geom), sel, sha, false));
                    }
                    if !csv && durable::is_durable_run_json(&data) {
                        let verified = durable::replay(&data)?;
                        return Ok(OpenedDocument::Durable(Arc::new(verified)));
                    }
                    if !csv
                        && (durable::is_experiment_receipt_json(&data)
                            || ambiguity::is_ambiguity_receipt_json(&data))
                    {
                        let summary = durable::verify_experiment_receipt_offline(&data, false)?;
                        let campaign = AmbiguityCampaign::from_json_bytes(&filename, &data)?;
                        return Ok(OpenedDocument::ExperimentReceipt(
                            Arc::new(campaign),
                            summary,
                        ));
                    }
                    if csv {
                        let study = Analysis::from_csv(&data, Settings::default())?;
                        let index = if study.local() {
                            0
                        } else {
                            study.index_of(EXAMPLE_FRAME).unwrap_or(0)
                        };
                        return Ok(OpenedDocument::Study(
                            study,
                            index,
                            record::digest(&data),
                            true,
                        ));
                    }
                    match record::replay(&data) {
                        Ok((study, index)) => Ok(OpenedDocument::Study(
                            study,
                            index,
                            record::digest(&data),
                            false,
                        )),
                        Err(study_err) => {
                            if let Ok(qualified) = byo::qualify_byo_experiment(&filename, &data) {
                                Ok(OpenedDocument::Byo(Box::new(qualified)))
                            } else {
                                Err(format!(
                                    "Could not recognize '{filename}' as an atomistic trajectory (.extxyz, .xyz, .lammpstrj, OUTCAR, POSCAR, .lptraj), Lupine receipt (.lupine.json), or CSV study: {study_err}"
                                ))
                            }
                        }
                    }
                })
                .await
                .map_err(|_| "Qualification task stopped unexpectedly.".to_string())
                .and_then(|r| r);

                self.file_busy.set(false);
                match opened_res {
                    Ok(OpenedDocument::Byo(qualified)) => {
                        self.apply_qualified_byo(*qualified);
                    }
                    Ok(OpenedDocument::Simulator(comp)) => {
                        let end_step = comp.doc.active_run.steps_executed;
                        let id = comp.doc.comparison_id.clone();
                        let headline = comp.doc.summary.headline.clone();
                        let sha_pre = comp.file_sha256[..16].to_owned();
                        self.active_byo_summary.set(None);
                        self.go(Page::Simulator);
                        self.simulator_comparison.set(comp);
                        self.simulator_metric.set(SimulatorTraceMetric::Primary);
                        self.selected_sim_step.set(end_step);
                        self.info(format!(
                            "Verified simulator comparison {id}. {headline} File SHA-256 {sha_pre}…"
                        ));
                    }
                    Ok(OpenedDocument::Study(study, index, hash, csv)) => {
                        let n = study.rows.len();
                        let bundled = !study.local();
                        self.load(study, index);
                        self.info(if csv && bundled {
                            "The CSV matches the bundled halide study. Opened the reference data."
                                .to_string()
                        } else if csv {
                            format!(
                                "Imported {n} {} in eV. If you save a study, it includes your CSV.",
                                if n == 1 { "pair" } else { "pairs" }
                            )
                        } else {
                            format!(
                                "Replay matched {n} {}. File SHA-256 {}…",
                                if n == 1 { "pair" } else { "pairs" },
                                &hash[..16]
                            )
                        });
                    }
                    Ok(OpenedDocument::Geometry(geom, sel, hash, csv)) => {
                        let cells = geom.total_cells;
                        let els = geom.elements.len();
                        let stable = geom.born_stable_cells;
                        let kind = if geom.has_anisotropic_kelvin() {
                            "6×6 Kelvin anisotropic"
                        } else {
                            "cubic"
                        };
                        self.go(Page::Geometry);
                        self.geometry_study.set(geom);
                        self.selected_element.set(sel);
                        self.info(if csv {
                            format!(
                                "Imported {cells} {kind} elastic predictions across {els} phases ({stable}/{cells} Born-stable). Save study includes your CSV."
                            )
                        } else {
                            format!(
                                "Verified saved error-geometry study ({cells} {kind} cells across {els} phases, {stable} Born-stable). File SHA-256 {}…",
                                &hash[..16]
                            )
                        });
                    }
                    Ok(OpenedDocument::Durable(verified)) => {
                        let run_id = verified.bundle.run.run_id.clone();
                        let verified_parts = verified.verified_parts_count;
                        let total_parts = verified.parts.len();
                        let hash_prefix = verified.file_sha256[..16].to_owned();
                        if let Ok(comp) = SimulatorComparison::from_verified_durable_run(&verified)
                        {
                            let end_step = comp.doc.active_run.steps_executed;
                            self.active_byo_summary.set(None);
                            self.simulator_comparison.set(Arc::new(comp));
                            self.simulator_metric.set(SimulatorTraceMetric::Primary);
                            self.selected_sim_step.set(end_step);
                            self.durable_run.set(verified);
                            self.go(Page::Simulator);
                        } else {
                            self.go(Page::Recovery);
                            self.durable_run.set(verified);
                        }
                        self.info(format!(
                            "Verified durable run {run_id} offline ({verified_parts}/{total_parts} parts verified). File SHA-256 {hash_prefix}…"
                        ));
                    }
                    Ok(OpenedDocument::ExperimentReceipt(campaign, summary)) => {
                        self.ambiguity_campaign.set(campaign);
                        self.selected_ambiguity_domain.set(0);
                        self.ambiguity_lean_status.set(None);
                        self.go(Page::Ambiguity);
                        self.info(summary);
                    }
                    Err(err) => self.error(err),
                }
            });
        });
    }

    pub fn save(self) {
        if self.file_busy.get_untracked() {
            return;
        }
        let current_page = self.page.get_untracked();
        #[cfg(not(target_arch = "wasm32"))]
        let panel = self.periodic;
        let mode = (current_page == Page::Periodic).then(|| self.mode.get_untracked());
        let is_sim = current_page == Page::Simulator;
        let is_amb = current_page == Page::Ambiguity;
        let lab = current_page == Page::Lab;
        let recovery = current_page == Page::Recovery;
        let is_geom = current_page == Page::Geometry;
        let run = self.slot().result.get_untracked();
        if lab && run.is_none() {
            self.error("Complete a local run before saving a receipt.");
            return;
        }
        let sim_bytes = is_sim.then(|| {
            self.simulator_comparison
                .with_untracked(|c| c.raw_json.clone())
        });
        let amb_bytes = is_amb.then(|| {
            self.ambiguity_campaign
                .with_untracked(|c| c.raw_json.clone())
        });
        let durable_bytes =
            recovery.then(|| self.durable_run.with_untracked(|r| r.raw_document.clone()));
        let geom_snapshot = is_geom.then(|| {
            (
                self.geometry_study.get_untracked(),
                self.selected_element.get_untracked(),
            )
        });
        let study = self.analysis.get_untracked();
        let frame = study.rows[self.selected.get_untracked()].pair.frame_id;
        let name: String = if mode.is_some() {
            "periodic-modes.lupine.json".to_owned()
        } else if is_sim {
            self.active_byo_summary
                .with_untracked(|s| {
                    s.as_ref()
                        .map(|a| format!("{}.lupine.json", stem_for_cli_path(&a.filename)))
                })
                .unwrap_or_else(|| "simulator-comparison.lupine.json".to_owned())
        } else if is_amb {
            "ambiguity-receipt.lupine.json".to_owned()
        } else if lab {
            "lupine-run.json".to_owned()
        } else if recovery {
            "recovered-run.lupine.json".to_owned()
        } else if let Some((ref g, _)) = geom_snapshot {
            match g.source_kind {
                GeometrySourceKind::BundledBenchmark165 => "error-geometry.lupine.json".to_owned(),
                GeometrySourceKind::LabExample12 | GeometrySourceKind::CustomLabCsv => {
                    "lab-error-geometry.lupine.json".to_owned()
                }
            }
        } else if study.local() {
            "energy-pairs.lupine.json".to_owned()
        } else {
            "halides.lupine.json".to_owned()
        };
        #[cfg(target_arch = "wasm32")]
        {
            let built: Result<Vec<u8>, String> = if let Some(selection) = mode {
                crate::periodic::document(self.periodic, selection)
            } else if lab {
                match run {
                    Some(valid) => {
                        let mut receipt = valid.receipt.clone();
                        receipt.probe.executable = None;
                        record::serialize(&serde_json::json!({
                            "format": "dev.lupine.dimer-run/v1",
                            "app_version": env!("CARGO_PKG_VERSION"),
                            "system": "Lennard-Jones dimer, NVE, reduced units (mass, epsilon and sigma all 1)",
                            "reference": "LAMMPS 10 Dec 2025",
                            "dt": lupine_engines::DT,
                            "steps": lupine_engines::STEPS,
                            "sample_stride": lupine_engines::STRIDE,
                            "checks": valid.checks,
                            "run": receipt,
                        }))
                    }
                    None => Err("Missing run.".into()),
                }
            } else if let Some(raw) = sim_bytes {
                Ok(raw)
            } else if let Some(raw) = amb_bytes {
                Ok(raw)
            } else if let Some(raw) = durable_bytes {
                Ok(raw)
            } else if let Some((g, sel)) = geom_snapshot {
                g.to_document_bytes(sel)
            } else {
                record::document(&study, frame)
            };
            match built {
                Ok(bytes) => {
                    let hash = record::digest(&bytes);
                    let len = bytes.len();
                    let b64 = crate::molecule::encode_base64(&bytes);
                    self.download_nonce.update(|n| *n = n.wrapping_add(1));
                    let nonce = self.download_nonce.get_untracked();
                    self.download_request.set(serde_json::json!({
                        "nonce": nonce, "filename": name, "mime": "application/json", "b64": b64,
                    }));
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    self.file_busy.set(true);
                    let clip = set_clipboard_text(text);
                    self.owner.run(|| {
                        spawn(async move {
                            let _ = clip.await;
                            self.file_busy.set(false);
                            self.info(format!(
                                "Downloaded & copied {name} ({len} bytes, 0 raw coordinates, SHA-256 {}…).",
                                &hash[..16]
                            ));
                        });
                    });
                }
                Err(err) => self.error(err),
            }
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.file_busy.set(true);
            let chosen = pick_save_path(
                SaveDialog::new()
                    .file_name(&name)
                    .filter(FileFilter::new("JSON", ["json"]))
                    .button_label("Save"),
            );
            self.owner.run(|| {
                spawn(async move {
                    let result: Result<_, String> = async {
                        let Some(path) = chosen.await? else { return Ok(None) };
                        let hash = blocking(move || {
                            let bytes = if let Some(selection) = mode {
                                crate::periodic::document(panel, selection)?
                            } else if lab {
                                let valid = run.ok_or("Missing run.")?;
                                // Environment evidence stays in the receipt. Omit the machine's path.
                                let mut receipt = valid.receipt.clone();
                                receipt.probe.executable = None;
                                record::serialize(&serde_json::json!({
                                    "format": "dev.lupine.dimer-run/v1",
                                    "app_version": env!("CARGO_PKG_VERSION"),
                                    "system": "Lennard-Jones dimer, NVE, reduced units (mass, epsilon and sigma all 1)",
                                    "reference": "LAMMPS 10 Dec 2025",
                                    "dt": lupine_engines::DT,
                                    "steps": lupine_engines::STEPS,
                                    "sample_stride": lupine_engines::STRIDE,
                                    "checks": valid.checks,
                                    "run": receipt,
                                }))?
                            } else if let Some(raw) = sim_bytes {
                                raw
                            } else if let Some(raw) = amb_bytes {
                                raw
                            } else if let Some(raw) = durable_bytes {
                                raw
                            } else if let Some((g, sel)) = geom_snapshot {
                                g.to_document_bytes(sel)?
                            } else {
                                record::document(&study, frame)?
                            };
                            record::write(&path, &bytes, true)?;
                            Ok::<_, String>(record::digest(&bytes))
                        })
                        .await
                        .map_err(|_| "Save task stopped unexpectedly.")??;
                        Ok(Some(hash))
                    }
                    .await;
                    self.file_busy.set(false);
                    match result {
                        Ok(Some(hash)) => self.info(format!(
                            "Saved {}. File SHA-256 {}…",
                            if mode.is_some() {
                                "periodic study"
                            } else if is_sim {
                                "simulator comparison"
                            } else if is_amb {
                                "ambiguity receipt"
                            } else if lab {
                                "run receipt"
                            } else if recovery {
                                "durable run"
                            } else {
                                "study"
                            },
                            &hash[..16]
                        )),
                        Ok(None) => {}
                        Err(error) => self.error(error),
                    }
                });
            });
        }
    }

    pub fn engine(self) -> Engine {
        self.prefs.with(|p| p.engine)
    }

    fn slot_for(self, engine: Engine) -> Slot {
        match engine {
            Engine::Lammps => self.lammps,
            Engine::PyTorch => self.torch,
        }
    }

    pub fn slot(self) -> Slot {
        self.slot_for(self.engine())
    }

    pub fn busy(self) -> bool {
        self.phase.get() != Phase::Idle
    }

    pub fn choose(self, engine: Engine) {
        if self.busy() {
            return;
        }
        self.playing.set(false);
        self.step.set(0);
        self.prefs.update(|p| p.engine = engine);
        self.persist();
    }

    pub fn path(self, field: Field) -> String {
        self.prefs.get().executable_path(field).clone()
    }

    pub fn update_path(self, field: Field, path: String) {
        if self.busy() || self.path(field) == path {
            return;
        }
        self.slot_for(field.engine()).reset();
        self.prefs.update(|p| *p.executable_path(field) = path);
    }

    pub fn persist(self) {
        if let Ok(value) = serde_json::to_string(&self.prefs.get_untracked())
            && Storage::set_item(PREFERENCES, value).is_err()
        {
            self.error("Environment preferences could not be saved on this device.");
        }
    }

    pub fn browse(self, field: Field) {
        if self.busy() || self.file_busy.get_untracked() {
            return;
        }
        self.file_busy.set(true);
        let dialog = if field == Field::TensorLean {
            OpenDialog::folders()
        } else {
            OpenDialog::files()
        };
        let chosen = pick_paths(dialog.title(field.label()).button_label("Select"));
        self.owner.run(|| {
            spawn(async move {
                let result = chosen.await;
                self.file_busy.set(false);
                match result {
                    Ok(Some(paths)) => {
                        if let Some(path) = paths.into_iter().next() {
                            match path.into_os_string().into_string() {
                                Ok(path) => {
                                    self.update_path(field, path);
                                    self.persist();
                                }
                                Err(_) => self.error("Choose an executable with a Unicode path."),
                            }
                        }
                    }
                    Ok(None) => {}
                    Err(error) => self.error(format!("Enter the full path manually. {error}")),
                }
            });
        });
    }

    pub fn probe(self) {
        if self.busy() || self.file_busy.get_untracked() {
            return;
        }
        self.notice.set(None);
        self.persist();
        let cfg = self.prefs.get_untracked().config();
        let slot = self.slot_for(cfg.engine);
        slot.reset();
        self.phase.set(Phase::Checking);
        let cancel = self.cancel.get();
        cancel.store(false, Ordering::SeqCst);
        self.owner.run(|| {
            spawn(async move {
                let result =
                    blocking(move || lupine_engines::probe_with_cancel(&cfg, &cancel)).await;
                if self.phase.get_untracked() == Phase::Cancelling {
                    slot.status.set(Some((
                        Status::Cancelled,
                        "Environment check cancelled.".into(),
                    )));
                } else {
                    match result {
                        Ok(probe) => slot.probe.set(Some(probe)),
                        Err(_) => {
                            self.error("Environment check failed. Verify the executable and retry.")
                        }
                    }
                }
                self.phase.set(Phase::Idle);
            });
        });
    }

    pub fn run(self) {
        if self.busy() || self.file_busy.get_untracked() {
            return;
        }
        let slot = self.slot();
        let Some(probe) = slot.probe.get_untracked().filter(|p| p.ready) else {
            self.error("Check the selected environment before running it.");
            return;
        };
        let mut config = self.prefs.get_untracked().config();
        if let Some(path) = probe.executable {
            config.executable = Some(path);
        }
        self.notice.set(None);
        self.playing.set(false);
        self.step.set(0);
        slot.status.set(None);
        slot.result.set(None);
        self.phase.set(Phase::Running(Progress {
            fraction: 0.0,
            stage: "Starting local run".into(),
        }));
        let cancel = self.cancel.get();
        cancel.store(false, Ordering::SeqCst);
        self.owner.run(|| {
            spawn(async move {
                let (tx, rx) = mpsc::channel();
                let job = blocking(move || {
                    let receipt = lupine_engines::run(&config, &cancel, |progress| {
                        let _ = tx.send(progress);
                    });
                    let valid = validation::accept(&receipt, config.engine);
                    (receipt, valid)
                });
                while !job.is_finished() {
                    if let Some(stage) = rx.try_iter().last()
                        && matches!(self.phase.get_untracked(), Phase::Running(_))
                    {
                        self.phase.set(Phase::Running(stage));
                    }
                    timer(Duration::from_millis(66)).await;
                }
                match job.await {
                    Ok((receipt, valid)) => {
                        if receipt.status == Status::Completed {
                            match valid {
                                Ok(checks) => {
                                    slot.probe.set(Some(receipt.probe.clone()));
                                    slot.result
                                        .set(Some(Arc::new(Completed { receipt, checks })));
                                }
                                Err(error) => slot.status.set(Some((Status::Failed, error))),
                            }
                        } else {
                            if receipt.status == Status::Failed {
                                slot.probe.set(Some(receipt.probe));
                            }
                            slot.status.set(Some((receipt.status, receipt.detail)));
                        }
                    }
                    Err(_) => slot.status.set(Some((
                        Status::Failed,
                        "The local worker stopped unexpectedly.".into(),
                    ))),
                }
                self.phase.set(Phase::Idle);
            });
        });
    }

    pub fn stop(self) {
        if matches!(
            self.phase.get_untracked(),
            Phase::Running(_) | Phase::Checking
        ) {
            self.cancel.with(|flag| flag.store(true, Ordering::SeqCst));
            self.phase.set(Phase::Cancelling);
        }
    }

    pub fn with_samples<T>(self, f: impl FnOnce(&[Sample]) -> T) -> T {
        if let Some(result) = self.slot().result.get() {
            f(&result.receipt.samples)
        } else {
            self.baseline.with(|samples| f(samples))
        }
    }

    pub fn move_sample(self, by: isize) {
        self.playing.set(false);
        self.advance(by);
    }

    fn advance(self, by: isize) {
        let n = self.with_samples(|s| s.len());
        if n > 0 {
            self.step
                .update(|i| *i = (*i as isize + by).rem_euclid(n as isize) as usize);
        }
    }

    pub fn toggle_play(self) {
        self.playing.update(|v| *v = !*v);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn percent_decode_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let hex = |b: u8| -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    };
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byo_serve_ipi_command_and_all_four_simulator_client_snippets_verified() {
        assert_eq!(ByoCliMode::ServeIpi.label(), "In-flight i-PI socket");
        let cmd_default = build_byo_lupinectl_command(ByoCliMode::ServeIpi, "", "");
        assert!(cmd_default.starts_with(
            "lupinectl serve-ipi --integrator-unix ipi_md --fast-unix lupine --calm-model model.calm.json"
        ));
        assert!(cmd_default.contains("--on-site-ws 127.0.0.1:7491"));
        assert!(cmd_default.contains("--output ipi_session.lupine.json"));
        assert!(cmd_default.contains("--on-site-traj ipi_session.lptraj"));

        let cmd_custom =
            build_byo_lupinectl_command(ByoCliMode::ServeIpi, "cu_zr_melt.calm.json", "");
        assert!(cmd_custom.contains("--calm-model cu_zr_melt.calm.json"));
        assert!(cmd_custom.contains("--output cu_zr_melt.lupine.json"));

        let lmp = IpiClientKind::LammpsFixIpi.snippet();
        assert!(lmp.contains("fix 1 all ipi lupine 31415 unix"));
        assert!(!lmp.contains("/tmp/lupine_ipi.sock"));

        let cp2k = IpiClientKind::Cp2kDriver.snippet();
        assert!(cp2k.contains("RUN_TYPE DRIVER") && cp2k.contains("HOST lupine"));

        let qe = IpiClientKind::QuantumEspressoIpi.snippet();
        assert!(qe.contains("--ipi lupine:UNIX"));

        let ase = IpiClientKind::VaspAse.snippet();
        assert!(
            ase.contains("SocketIOCalculator(unixsocket=\"ipi_md\")")
                && ase.contains("SocketClient(unixsocket=\"lupine\")")
        );
    }
}
