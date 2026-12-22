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
    checkpoint: str


def _matpes(arch, tag, version):
    return [Model(f"{arch.lower()}_{x.lower()}" if arch != "CHGNet" else f"chgnet_matpes_{x.lower()}",
                  f"{arch} {x}", x, "MatPES", "matgl", f"{arch}-PES-MatPES-{x}-{version}") for x in ("PBE", "r2SCAN")]


MODELS = {m.key: m for m in [
    *_matpes("M3GNet", "", "2025.2"), *_matpes("TensorNet", "", "2025.2"),
    *_matpes("CHGNet", "", "2025.2.10"), *_matpes("QET", "", "2025.2"),
    # The earlier matrix called this "CHGNet-0.4.2"; that is the package, the network inside is 0.3.0.
    Model("chgnet", "CHGNet 0.3.0", "PBE", "MPtrj", "chgnet", "0.3.0"),
    Model("mace", "MACE-MP-0 small", "PBE", "MPtrj", "mace", "small"),
    Model("orb_v3", "Orb-v3", "PBE", "OMat24", "orb", "orb_v3_conservative_inf_omat"),
    Model("grace_pbe_oam", "GRACE-2L OAM", "PBE", "OMat24, sAlex, MPtrj", "grace", "grace-2l-oam-l"),
    Model("grace_r2scan", "GRACE-2L r2SCAN", "r2SCAN", "OMat24, then MP-ALOE r2SCAN", "grace", "grace-2l-r2scan-l"),
    Model("mace_pbe_oam", "MACE-MPA-0", "PBE", "MPtrj, sAlex", "mace", "medium-mpa-0"),
    Model("mace_r2scan", "MACE MatPES r2SCAN", "r2SCAN", "MatPES", "mace", "mace-matpes-r2scan-0"),
    Model("pet_r2scan", "PET-MAD-S 1.6", "r2SCAN", "MAD", "pet", "pet-mad-s"),
]}


def load(key: str, bits: int = 64):
    m = MODELS[key]
    if m.kind == "grace":
        if bits != 64:
            raise ValueError("the GRACE CPU kernels only run in FP64")
        from lupine_distill_runtime.simulator_plugin import load_open_ase_calculator

        return load_open_ase_calculator(m.checkpoint, device="cpu", precision="float64")
    import torch

    dtype = torch.float64 if bits == 64 else torch.float32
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

        return mace_mp(model=m.checkpoint, device="cpu", default_dtype=f"float{bits}")
    if m.kind == "pet":
        from upet.calculator import UPETCalculator

        return UPETCalculator(model=m.checkpoint, version="1.6.0", device="cpu", dtype=f"float{bits}")
    if m.kind == "orb":
        from orb_models.forcefield import pretrained
        from orb_models.forcefield.inference.calculator import ORBCalculator

        net, adapter = getattr(pretrained, m.checkpoint)(
            device="cpu", precision="float64" if bits == 64 else "float32-highest", compile=False)
        return ORBCalculator(net, atoms_adapter=adapter, device="cpu")
    if m.kind == "chgnet":
        return _chgnet(m.checkpoint, bits)
    raise KeyError(m.kind)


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
