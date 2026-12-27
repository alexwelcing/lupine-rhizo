"""Every model, measured the way the reference is measured.

``load(name, dtype)`` returns an ASE calculator whose weights and inputs really are in ``dtype``;
``check_dtype`` reads that back from the network rather than trusting a label.
"""
from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class Model:
    key: str
    label: str
    functional: str  # what the training energies were computed with
    data: str        # what it was trained on
    kind: str        # which loader
    checkpoint: str  # the exact weights, as their makers name them
    released: str    # when these weights came out
    licence: str     # of the weights
    family: str      # within one functional, the newest of a family is the row people see first
    task: str = ""   # which head, for a network trained on several sets at once
    note: str = ""   # what a reader should know before trusting the row


    @property
    def bits(self) -> int:
        """The finest arithmetic these weights run in; some are published in 32 bits only."""
        return 32 if self.kind in ("hyff", "grace-tf", "deepmd") else 64


NONE = "none stated"
MODELS = {}


def _add(key, label, functional, data, kind, checkpoint, released, licence, family, **more):
    MODELS[key] = Model(key, label, functional, data, kind, checkpoint, released, licence, family, **more)


for _x in ("PBE", "r2SCAN"):
    _l = _x.lower()
    _add(f"m3gnet_{_l}", f"M3GNet {_x}", _x, "MatPES 2025.2", "matgl", f"M3GNet-PES-MatPES-{_x}-2025.2", "2026-05-04", NONE, "M3GNet")
    _add(f"tensornet_{_l}", f"TensorNet 2025.2 {_x}", _x, "MatPES 2025.2", "matgl", f"TensorNet-PES-MatPES-{_x}-2025.2",
         "2026-04-25" if _x == "PBE" else "2026-04-26", NONE, "TensorNet")
    _add(f"tensornet_2025_3_{_l}", f"TensorNet {_x}", _x, "MatPES 2025.3", "matgl", f"TensorNet-PES-MatPES-{_x}-2025.3", "2026-11-30", NONE, "TensorNet")
    _add(f"chgnet_matpes_{_l}", f"CHGNet 2025.2 {_x}", _x, "MatPES 2025.2", "matgl", f"CHGNet-PES-MatPES-{_x}-2025.2.10", "2026-04-23", NONE, "CHGNet")
    _add(f"chgnet_1m_{_l}", f"CHGNet 1M {_x}", _x, "MatPES 2025.2", "matgl", f"CHGNet-PES-MatPES-{_x}-1M-2026.9", "2026-09-27", NONE, "CHGNet")
    _add(f"qet_{_l}", f"QET 2025.2 {_x}", _x, "MatPES 2025.2", "matgl", f"QET-PES-MatPES-{_x}-2025.2", "2026-05-13", NONE, "QET")
    _add(f"qet_2025_3_{_l}", f"QET {_x}", _x, "MatPES 2025.3", "matgl", f"QET-PES-MatPES-{_x}-2025.3", "2026-11-30", NONE, "QET")
    _add(f"mace_2025_3_{_l}", f"MACE MatPES {_x}", _x, "MatPES 2025.3", "mace-hub", f"MACE-PES-MatPES-{_x}-2025.3", "2026-12-01", NONE, "MACE MatPES")
    _add(f"grace_3l_{_l}", f"GRACE-3L {_x}", _x, "MatPES 2025.3", "grace-tf", f"GRACE-3L-PES-MatPES-{_x}-2025.3", "2026-12-01", NONE, "GRACE")

ASL = "Academic Software License"
_add("mace_mh1_pbe", "MACE-MH-1 PBE", "PBE", "OMat24 and others", "mace-mh", "mace-mh-1", "2025-10-29", ASL, "MACE", task="omat_pbe")
_add("mace_mh1_r2scan", "MACE-MH-1 r2SCAN", "r2SCAN", "OMat24 and others; this head on MatPES r2SCAN", "mace-mh", "mace-mh-1", "2025-10-29", ASL, "MACE", task="matpes_r2scan")
_add("mace_pbe_oam", "MACE-MPA-0", "PBE", "MPtrj, sAlex", "mace", "medium-mpa-0", "2024-12-17", "MIT", "MACE")
_add("mace", "MACE-MP-0 small", "PBE", "MPtrj", "mace", "small", "2023-12-10", "MIT", "MACE")
_add("mace_r2scan", "MACE-MATPES-0 r2SCAN", "r2SCAN", "OMat24, then MatPES r2SCAN", "mace", "mace-matpes-r2scan-0", "2025-03-25", ASL, "MACE")
# The earlier matrix called this "CHGNet-0.4.2"; that is the package, the network inside is 0.3.0.
_add("chgnet", "CHGNet 0.3.0", "PBE", "MPtrj", "chgnet", "0.3.0", "2023-10-23", "BSD-3-Clause (modified)", "CHGNet")
_add("orb_v3", "Orb-v3", "PBE", "OMat24", "orb", "orb_v3_conservative_inf_omat", "2025-04-08", "Apache-2.0", "Orb")
_add("grace_3l_oam", "GRACE-3L OAM", "PBE", "OMat24, then sAlex and MPtrj", "grace-tf", "GRACE-3L-OMAT-large-ft-AM", "2026-07-06", ASL, "GRACE OAM")
_add("grace_pbe_oam", "GRACE-2L OAM", "PBE", "OMat24, sAlex, MPtrj", "grace", "grace-2l-oam-l", "2026-06-26", ASL, "GRACE OAM")
_add("grace_r2scan", "GRACE-2L r2SCAN", "r2SCAN", "OMat24, then MP-ALOE r2SCAN", "grace", "grace-2l-r2scan-l", "2026-09-29", ASL, "GRACE")
_add("pet_mad_2", "PET-MAD-S 2.0", "r2SCAN", "MAD 2.0", "pet", "pet-mad-s", "2026-12-23", "BSD-3-Clause", "PET-MAD", task="2.0.0")
_add("pet_r2scan", "PET-MAD-S 1.6", "r2SCAN", "MAD 1.6", "pet", "pet-mad-s", "2026-09-09", "BSD-3-Clause", "PET-MAD", task="1.6.0")
_add("pet_oam_xl", "PET-OAM-XL", "PBE", "OMat24, sAlex, MPtrj", "pet", "pet-oam-xl", "2026-01-10", "BSD-3-Clause", "PET-OAM", task="1.0.0")
_CHOSEN = "Its makers say Matbench test results helped choose the released version."
_add("hyff_pro", "HyFF Mat-Pro 1.5", "PBE", "OMat24, sAlex, MPtrj", "hyff", "mat-pro", "2026-12-01", "Apache-2.0", "HyFF Pro", note=_CHOSEN)
_add("hyff_flash", "HyFF Mat-Flash 1.5", "PBE", "OMat24, sAlex, MPtrj", "hyff", "mat-flash", "2026-12-01", "Apache-2.0", "HyFF Flash", note=_CHOSEN)
FAIR = "FAIR Chemistry License"
_add("uma_pbe", "UMA-S 1.2.1", "PBE", "OMat24 and others", "uma", "uma-s-1p2p1", "2026-07-16", FAIR, "UMA", task="omat",
     note="Its iron is not smooth: squeezed by a few percent, the energy climbs in a steep step, so iron comes out twice too stiff.")
_add("uma_r2scan", "UMA-S 1.2.1 r2SCAN", "r2SCAN", "OMat24 and others, then MAD 1.6", "uma", "uma-s-1p2p1-ft-r2scan", "2026-10-21", FAIR, "UMA", task="omat",
     note="Fine-tuned on r²SCAN runs without spins.")
_add("sevennet_pbe", "SevenNet-Omni PBE", "PBE", "15 open sets; task mpa", "sevennet", "7net-omni-i12", "2026-01-12", "MIT", "SevenNet", task="mpa")
_add("sevennet_r2scan", "SevenNet-Omni r2SCAN", "r2SCAN", "15 open sets; task matpes_r2scan", "sevennet", "7net-omni-i12", "2026-01-12", "MIT", "SevenNet", task="matpes_r2scan")
CC = "CC-BY-4.0"
_add("dpa_max", "DPA-4.1-Max", "PBE", "OMat24, sAlex, MPtrj, PBE phonons", "deepmd", "dpa4.1maxoampftinference.pt", "2026-10-31", CC, "DPA Max")
_add("dpa_air", "DPA-4.1-Air", "PBE", "OMat24, sAlex, MPtrj", "deepmd", "dpa4.1airoaminference.pt", "2026-10-31", CC, "DPA Air")
_add("equiformer_v3", "EquiformerV3+DeNS", "PBE", "OMat24, sAlex, MPtrj", "equiformer", "omat24-mptrj-salex_gradient.pt", "2026-04-09", "MIT", "Equiformer")
_add("tece", "TECE-OAM-RRA 1.0", "PBE", "OMat24, sAlex, MPtrj", "tace", "TECE-OAM-RRA-1.0.pt", "2026-07-05", CC, "TECE")
_add("atomicflow", "AtomicFlow-F 1.0", "PBE", "OMat24, sAlex, MPtrj, ELEMENTA", "atomicflow", "autonomous_champion.pt", "2026-12-17", CC, "AtomicFlow",
     note="Its makers disclose that Matbench test results informed it.")
_add("bam_v2", "BAM-V2-Athena 2.2", "PBE", "OMat24, sAlex, MPtrj, PBE phonons", "bam", "race-v2.2-12m-oam-weights.pkl", "2026-12-24", "MIT", "BAM")


def newest_first() -> list[Model]:
    """PBE rows, then r2SCAN; in each, families by the date of their newest member, newest first."""
    latest = {}
    for m in MODELS.values():
        latest[m.functional, m.family] = max(latest.get((m.functional, m.family), ""), m.released)
    return sorted(MODELS.values(), key=lambda m: (m.functional == "PBE", latest[m.functional, m.family], m.family, m.released), reverse=True)


def older(m: Model, among) -> bool:
    """Whether ``among`` holds a newer version of the same family."""
    return any(o.functional == m.functional and o.family == m.family and o.released > m.released for o in among)


def load(key: str, bits: int = 64):
    m = MODELS[key]
    if bits > m.bits:
        raise ValueError(f"{m.label} runs in FP32 only")
    if m.kind == "grace":
        if bits != 64:
            raise ValueError("the GRACE CPU kernels only run in FP64")
        from lupine_distill_runtime.simulator_plugin import load_open_ase_calculator

        return load_open_ase_calculator(m.checkpoint, device="cpu", precision="float64")
    if m.kind == "grace-tf":
        from tensorpotential.calculator import TPCalculator

        if m.checkpoint.startswith("GRACE-3L-OMAT"):
            from tensorpotential.calculator.foundation_models import grace_fm

            return grace_fm(m.checkpoint)
        return TPCalculator(str(weights(m)))
    if m.kind == "bam":
        from race_v2 import RACEv2Calculator

        return RACEv2Calculator(str(weights(m)), dtype=f"float{bits}")
    import torch

    dtype = torch.float64 if bits == 64 else torch.float32
    device = "cuda" if torch.cuda.is_available() else "cpu"
    torch.set_num_threads(2)
    if m.kind == "matgl":
        import matgl
        from matgl.ext.ase import PESCalculator

        torch.set_default_dtype(dtype)
        if hasattr(matgl, "set_default_dtype"):
            matgl.set_default_dtype("float", bits)
        net = matgl.load_model(m.checkpoint)
        net = net.double() if bits == 64 else net.float()
        return PESCalculator(net, stress_unit="eV/A3")
    if m.kind == "mace":
        from mace.calculators import mace_mp

        return mace_mp(model=m.checkpoint, device=device, default_dtype=f"float{bits}")
    if m.kind == "mace-hub":
        from mace.calculators import MACECalculator

        return MACECalculator(model_paths=str(weights(m)), device=device, default_dtype=f"float{bits}")
    if m.kind == "mace-mh":
        from mace.calculators import MACECalculator

        return MACECalculator(model_paths=str(weights(m)), device=device, default_dtype=f"float{bits}", head=m.task)
    if m.kind == "hyff":
        from hyff.calculator import HyFFCalculator

        return HyFFCalculator(m.checkpoint, engine="eager", device=device)
    if m.kind == "uma":
        from fairchem.core import FAIRChemCalculator
        from fairchem.core.units.mlip_unit import load_predict_unit
        from fairchem.core.units.mlip_unit.api.inference import InferenceSettings

        unit = load_predict_unit(str(weights(m)), device=device, inference_settings=InferenceSettings(
            tf32=False, activation_checkpointing=False, merge_mole=False, compile=False, base_precision_dtype=dtype))
        return FAIRChemCalculator(unit, task_name=m.task)
    if m.kind == "sevennet":
        from sevenn.calculator import SevenNetCalculator

        if bits == 64:
            torch.set_default_dtype(torch.float64)
        calc = SevenNetCalculator(m.checkpoint, modal=m.task, device=device)
        calc.model = calc.model.double() if bits == 64 else calc.model.float()
        if bits == 64:
            import sevenn.util

            sevenn.util.dtype_correct.__defaults__ = (torch.float64, *sevenn.util.dtype_correct.__defaults__[1:])
            _float_means_double(torch)
        return calc
    if m.kind == "deepmd":
        from deepmd.calculator import DP

        return DP(model=str(weights(m)))
    if m.kind == "atomicflow":
        from prophet_flow.calculator import AtomicFlowCalculator

        return AtomicFlowCalculator(checkpoint_path=str(weights(m)), device=device)
    if m.kind == "tace":
        from tace.interface.ase.calculator import TACEAseCalc

        return TACEAseCalc(str(weights(m)), dtype=f"float{bits}", device=device)
    if m.kind == "equiformer":
        # The network's own code sits beside its fork of fairchem, not inside the package.
        import experimental.models.equiformer_v3.equiformer_v3  # noqa: F401
        from fairchem.core import OCPCalculator

        torch.set_default_dtype(dtype)
        calc = OCPCalculator(checkpoint_path=str(weights(m)), cpu=device == "cpu", seed=0)
        calc.trainer.scaler = None
        calc.trainer.model = calc.trainer.model.to(dtype)
        if bits == 64:
            _float_means_double(torch)
        return calc
    if m.kind == "pet":
        from upet.ase import UPETCalculator

        return UPETCalculator(model=m.checkpoint, version=m.task, device=device, dtype=f"float{bits}")
    if m.kind == "orb":
        from orb_models.forcefield import pretrained
        from orb_models.forcefield.inference.calculator import ORBCalculator

        net, adapter = getattr(pretrained, m.checkpoint)(
            device=device, precision="float64" if bits == 64 else "float32-highest", compile=False)
        return ORBCalculator(net, atoms_adapter=adapter, device=device)
    if m.kind == "chgnet":
        return _chgnet(m.checkpoint, bits)
    raise KeyError(m.kind)


def _float_means_double(torch):
    """Some codes write "float" where they mean "a real number"; that would cut the inputs back to 32 bits."""
    torch.Tensor.float = lambda x, *a, **k: x.to(torch.float64)
    torch.float = torch.float64


# Where weights that no package fetches by itself come from. UMA is gated: its file has to be there already.
HUB = {
    "mace-hub": ("materialyze/{0}", "{0}.model"),
    "mace-mh": ("mace-foundations/mace-mh-1", "mace-mh-1.model"),
    "tace": ("xvzemin/tace-foundations", "{0}"),
    "equiformer": ("mirror-physics/equiformer_v3", "checkpoint/{0}"),
}
LINKS = {
    "dpa4.1maxoampftinference.pt": "https://ndownloader.figshare.com/files/70836393",
    "dpa4.1airoaminference.pt": "https://ndownloader.figshare.com/files/70537293",
    "autonomous_champion.pt": "https://github.com/SuthPhy2Ai/AtomicFlow-F/releases/download/v1.0.0/autonomous_champion.pt",
    "race-v2.2-12m-oam-weights.pkl": "https://github.com/myung-group/BAM_V2/releases/download/race-v2.2/race-v2.2-12m-oam-weights.pkl",
}


def weights(m: Model):
    import os
    import urllib.request
    from pathlib import Path

    folder = Path(os.environ.get("RESPONSE_WEIGHTS", "~/.cache/response-weights")).expanduser()
    folder.mkdir(parents=True, exist_ok=True)
    if m.kind in HUB:
        from huggingface_hub import hf_hub_download

        repo, name = (t.format(m.checkpoint) for t in HUB[m.kind])
        return Path(hf_hub_download(repo, name))
    if m.kind == "grace-tf":
        from huggingface_hub import snapshot_download

        return Path(snapshot_download(f"materialyze/{m.checkpoint}")) / "saved_model"
    path = folder / (m.checkpoint if "." in m.checkpoint else f"{m.checkpoint}.pt")
    if not path.exists():
        if m.checkpoint not in LINKS:
            raise FileNotFoundError(f"{path} has to be fetched by hand")
        urllib.request.urlretrieve(LINKS[m.checkpoint], f"{path}.part")
        os.replace(f"{path}.part", path)
    return path


def _chgnet(version, bits):
    """The package hard-codes FP32 inputs, so FP64 weights alone would not make an FP64 calculation."""
    import torch
    from chgnet.graph import converter, crystalgraph
    from chgnet.model import model
    from chgnet.model.dynamics import CHGNetCalculator

    dtype = torch.float64 if bits == 64 else torch.float32
    net = model.CHGNet.load(model_name=version, use_device="cpu", verbose=False)
    for module in (converter, crystalgraph, model):
        module.TORCH_DTYPE = dtype
    torch.set_default_dtype(dtype)
    net = net.to(dtype)
    # Composition counts are integers held as FP32, so this cast loses nothing.
    net.composition_model.fc.register_forward_pre_hook(lambda _, x: (x[0].to(dtype),))
    return CHGNetCalculator(model=net, use_device="cpu")


def check_dtype(calc) -> str:
    import gc

    found = set()
    try:
        import torch
    except ImportError:
        return "native"
    stack, seen = [calc], set()
    while stack:
        o = stack.pop()
        if id(o) in seen:
            continue
        seen.add(id(o))
        if isinstance(o, torch.nn.Module):
            found |= {str(p.dtype) for p in o.parameters()}
        elif isinstance(o, (list, tuple)):
            stack += list(o)
        elif hasattr(o, "__dict__") and len(seen) < 200:
            stack += list(vars(o).values())
    gc.collect()
    return ",".join(sorted(found)) or "native"
