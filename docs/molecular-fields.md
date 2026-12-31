# Molecular fields for Lupi

The optional `lupine_distill.field_server` runs a single-point electronic
structure calculation on a finite molecule. Each calculation identifies the
full geometry and electronic state. There is no molecule lookup or training set.
The server binds only to IPv4 loopback. Run it from a private workstation
behind Lupi's same-origin proxy.

```sh
python -m venv .venv
. .venv/bin/activate
python -m pip install -e './python[fields,test]'
python -m pytest python/tests/test_fields.py python/tests/test_field_server.py
python -m lupine_distill.field_server --port 7432
```

The companion Lupi branch also provides a single-command launcher for both
processes. Use one launcher at a time. With the server running, try a
calculation at a specified H–H separation.

```sh
curl --fail http://127.0.0.1:7432/v1/subatomic -H 'Content-Type: application/json' \
  -d '{"schema":"lupine.fields.v1","numbers":[1,1],"positions":[[0,0,0],[0.74,0,0]],"charge":0,"multiplicity":1}' \
  --output hydrogen.fields
```

## Contract

GET `/v1/subatomic` advertises `{"schema":"lupine.fields.v1"}`. POST accepts
the five fields above as a single uncompressed JSON object with a content
length up to 65,536 bytes. Positions are in ångströms, atomic numbers are
one-based, charge is the signed total in elementary charges and multiplicity
is 2S + 1. The client chooses the spin state. A change to any of these
inputs requires its own calculation.

The binary response starts with a little-endian uint32 byte count, that many
bytes of UTF-8 JSON, then three contiguous little-endian float32 arrays.
There is no alignment padding. The header carries `schema`, `input` (the
full original object), `method`, `energyHartree`, `cached`, `pointCount`,
`origin` (xyz in Å), `shape` (nx, ny, nz) and `step` (isotropic, Å).
Check the version, input, dimensions and finiteness before display. In order
the arrays contain

1. `3 * pointCount` equal-weight electron-density samples, xyz in Å.
2. `nx * ny * nz` electrostatic potentials (volts, zero at infinity).
3. `nx * ny * nz` electron number density changes (electrons per Å³).

Both grids run z fastest. Sample (i,j,k) is at origin + step × (i,j,k).
Grid sites are evaluated directly. Interpolation is a viewer choice.
The potential has a point-charge singularity at every nucleus. The grid
avoids the singular points and does not resolve their neighbourhoods.
The single-point energy includes nuclear repulsion. No bond energies,
forces, orbital occupations or thermal response can be read from this file.

### Direct profile measurements

When the binary header includes `calculationId`, the server can evaluate
the same solved state at 1–64 arbitrary points. Send another JSON POST to
`/v1/subatomic` with the 32 lowercase hexadecimal characters from that
header and xyz coordinates in Å in the original molecular frame. Each
coordinate must be finite and within ±10,000 Å. For the hydrogen example,
the first point is a nucleus and the second is the midpoint.

```json
{
  "schema": "lupine.probes.v1",
  "calculationId": "<calculationId from the binary header>",
  "probes": [[0, 0, 0], [0.37, 0, 0]]
}
```

The response is JSON. It echoes these three fields and adds two arrays in
probe order. `potential` is in volts and is `null` at or within 10⁻⁶ Å of
any nucleus. `deformation` is the electron density change in electrons per
Å³ and remains finite at nuclei in this basis.

The worker reconstructs the orbital basis at the original geometry and uses
the cached molecular and difference density matrices. It evaluates the
electron contribution to the potential directly with the one-electron
Coulomb integrals (`int1e_rinv`). This avoids both display interpolation
and the grid's additional auxiliary fit for the potential. It does not
repeat SCF or generate new grid or cloud samples. The same DF-HF model,
reference atoms and physical limitations apply. A difference from an
interpolated grid value does not by itself imply a physical effect.

The ID stays valid on a cache hit and expires on eviction or server restart.
HTTP 410 means the original state is unavailable. A new calculation gets
its own ID. Treat the ID as private and keep it with the corresponding
response. It does not provide authentication.

## Method and limits

[PySCF](https://pyscf.org/) solves density-fitted RHF for multiplicity 1
and UHF otherwise using all-electron STO-3G. Through Kr, the auxiliary
basis is def2-universal-JKFIT for spaces up to 224 orbitals. Larger spaces
use PySCF's even-tempered auxiliary generation with β = 2 to control the
three-centre tensor size. Rb through I always use even-tempered auxiliaries
with β = 1.6 to resolve the core. The def2 sets for those elements assume
an effective core potential. The header identifies the actual fit. The Coulomb
metric and three-centre integrals used in the SCF also provide the
auxiliary charge expansion for the electronic potential. The positive
nuclear term is analytic. After SCF the auxiliary coefficients are projected
in the Coulomb metric onto the correct total electron count to avoid a
false long-range charge. This correction leaves the energy and density
matrix unchanged. The density change is computed from the molecular
density matrix minus the direct sum of spherical neutral-atom HF density
matrices in the same orbital basis. For a charged molecule the integrated
change is minus its charge. Importance sampling evaluates the molecular
density against a mixture of radial proposals, checks its normalization and
resamples with a fixed seed. The dots have no electron identities.

This is a small-basis visualization for a supplied geometry in vacuum.
It omits correlation, relativity, diffuse and polarization functions. Open shells can
show spin contamination. Always check multiplicity, anions, stretched bonds,
metals and unusual electronic states independently. Convergence checks
and numerical tests do not certify physical accuracy or a ground state.
The solver accepts 1–96 atoms (H–I), up to 300 spherical basis functions,
a 24 Å extent per Cartesian axis, coordinates within ±10,000 Å and
separations at least 0.25 Å. Charge must be integral within ±8 and
multiplicity 1–17 compatible with the orbital space. The method requires
at least one electron and a packed three-centre tensor no larger than
1,100 MiB. No PBC or cropped input is supported.

A failed validation or SCF returns an error, never a substitute field.
Errors use JSON with an `error` string. A busy worker returns HTTP 429.
One disposable process handles each uncached calculation or direct probe
batch, with two OpenMP threads, single-thread BLAS and a 2 GiB Linux
address-space limit. Calculations time out after 180 s (420 s above 224
orbitals) and probes after 30 s. Disconnecting the proxy stops either job.
Results are bounded to 250,000 grid sites and 60,000 samples. Up to eight
successful inputs and packed results stay in memory until eviction or
shutdown. Each entry also holds two float64 density matrices (at most
1,440,000 bytes combined). The matrices stay on the server and the
three-centre integral tensor is discarded. No request or coordinate log
is written by this service.

This listener is for one trust domain. Do not expose it directly. In a
shared deployment isolate the cache per tenant, provide authentication
and quotas, and disable body logging and intermediary caching. Forward
the local Host, the JSON body with a content length, and cancellation.
Do not forward user cookies, credentials or referrers. The payload contains
molecular coordinates even if the file name and account are absent.
