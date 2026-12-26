"""One energy surface, many properties.

A material property is a question asked of the energy surface E(strain, atomic displacement):

* where it is stationary      -> lattice parameters, equilibrium structure
* how it curves there         -> elastic constants, bulk modulus, phonons
* how two places on it differ -> surface, vacancy and barrier energies

``properties`` declares each property. ``measure`` answers it for any surface: a machine-learned
model and a DFT code go through the same code path. ``symmetry`` decides which perturbations are
needed and which components are independent. ``compare`` splits a model's error into parts.
"""
