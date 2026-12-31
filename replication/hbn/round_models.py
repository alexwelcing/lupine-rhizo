"""Round fresh force records into a separate exact-model archive."""

import sys
from pathlib import Path

import numpy as np
from moments import SCALE, before_rounding

if __name__ == "__main__":
    arrays = {
        name: np.rint(before_rounding(name)[1] * SCALE).astype(np.int64)
        for name in ("tersoff", "extep", "coarse", "pbe", "fine", "strain")
    }
    with Path(sys.argv[1]).open("xb") as f:
        np.savez_compressed(f, **arrays)
