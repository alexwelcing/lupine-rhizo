// Lennard-Jones liquid and vapour in a cubic periodic box, started from a random lattice gas so that
// the shape of the liquid region is not imposed. Langevin (BAOAB) dynamics, truncated-shifted
// potential (rc = 2.5), Verlet list, reduced units.
//
//   g++ -O3 -march=native -ffast-math -o lj lj.cpp
//   ./lj LIQUID_FRACTION BOX_SIDE TEMPERATURE STEPS SEED OUTPUT      e.g. ./lj 0.24 20 0.75 400000 1 traj_0.24_1.txt
//
// Writes 20 frames, each "FRAME step atoms side energy_per_atom" followed by wrapped positions.
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <random>
#include <vector>
using std::vector;

int main(int argc, char** argv) {
  if (argc != 7) { fprintf(stderr, "usage: lj fraction side temperature steps seed output\n"); return 2; }
  const double fraction = atof(argv[1]), L = atof(argv[2]), T = atof(argv[3]);
  const long steps = atol(argv[4]);
  const double rho_liquid = 0.79, rho_vapour = 0.006;  // approximate coexistence densities at T = 0.75
  const double rc = 2.5, skin = 0.4, dt = 0.005, friction = 0.5;
  const double rc2 = rc * rc, list2 = (rc + skin) * (rc + skin);
  const int n = (int)std::lround(L * L * L * (rho_liquid * fraction + rho_vapour * (1 - fraction)));
  std::mt19937_64 gen(atoi(argv[5]));
  std::normal_distribution<double> normal(0, 1);
  vector<double> x(3 * n), p(3 * n), f(3 * n), built(3 * n);

  const int m = (int)L;  // sites per side, about one sigma apart
  vector<int> site(m * m * m);
  for (size_t i = 0; i < site.size(); i++) site[i] = (int)i;
  std::shuffle(site.begin(), site.end(), gen);
  for (int i = 0; i < n; i++) {
    const int q = site[i];
    x[3 * i] = L / m * (q % m); x[3 * i + 1] = L / m * (q / m % m); x[3 * i + 2] = L / m * (q / m / m);
  }
  for (double& q : p) q = std::sqrt(T) * normal(gen);

  auto image = [&](double d) { return d - L * std::nearbyint(d / L); };
  auto wrap = [&](double y) { return y - L * std::floor(y / L); };

  vector<int> start, neighbour;
  auto build_list = [&] {
    built = x; start.assign(1, 0); neighbour.clear();
    const int k = (int)(L / (rc + skin));
    vector<vector<int>> cell(k * k * k);
    vector<int> id(n);
    auto index = [&](double y) { return std::min(k - 1, (int)(wrap(y) / L * k)); };
    for (int i = 0; i < n; i++) {
      id[i] = index(x[3 * i]) + k * (index(x[3 * i + 1]) + k * index(x[3 * i + 2]));
      cell[id[i]].push_back(i);
    }
    for (int i = 0; i < n; i++) {
      const int cx = id[i] % k, cy = id[i] / k % k, cz = id[i] / k / k;
      for (int dx = -1; dx <= 1; dx++) for (int dy = -1; dy <= 1; dy++) for (int dz = -1; dz <= 1; dz++)
        for (int j : cell[(cx + dx + k) % k + k * ((cy + dy + k) % k + k * ((cz + dz + k) % k))]) {
          if (j <= i) continue;
          double r2 = 0;
          for (int d = 0; d < 3; d++) { const double e = image(x[3 * i + d] - x[3 * j + d]); r2 += e * e; }
          if (r2 < list2) neighbour.push_back(j);
        }
      start.push_back((int)neighbour.size());
    }
  };

  const double s6 = 1 / (rc2 * rc2 * rc2), shift = 4 * (s6 * s6 - s6);
  double energy = 0;
  auto forces = [&] {
    std::fill(f.begin(), f.end(), 0.0); energy = 0;
    for (int i = 0; i < n; i++) for (int q = start[i]; q < start[i + 1]; q++) {
      const int j = neighbour[q];
      double e[3], r2 = 0;
      for (int d = 0; d < 3; d++) { e[d] = image(x[3 * i + d] - x[3 * j + d]); r2 += e[d] * e[d]; }
      if (r2 >= rc2) continue;
      const double i2 = 1 / std::max(r2, 0.55), i6 = i2 * i2 * i2, g = 48 * i2 * i6 * (i6 - 0.5);
      energy += 4 * (i6 * i6 - i6) - shift;
      for (int d = 0; d < 3; d++) { f[3 * i + d] += g * e[d]; f[3 * j + d] -= g * e[d]; }
    }
  };

  const double keep = std::exp(-friction * dt), kick = std::sqrt((1 - keep * keep) * T);
  build_list(); forces();
  FILE* out = fopen(argv[6], "w");
  if (!out) { perror(argv[6]); return 1; }
  for (long t = 1; t <= steps; t++) {
    for (int i = 0; i < 3 * n; i++) {
      p[i] += 0.5 * dt * f[i]; x[i] += 0.5 * dt * p[i];
      p[i] = keep * p[i] + kick * normal(gen); x[i] += 0.5 * dt * p[i];
    }
    double moved = 0;
    for (int i = 0; i < n; i++) {
      double r2 = 0;
      for (int d = 0; d < 3; d++) { const double e = x[3 * i + d] - built[3 * i + d]; r2 += e * e; }
      moved = std::max(moved, r2);
    }
    if (moved > 0.25 * skin * skin) build_list();
    forces();
    for (int i = 0; i < 3 * n; i++) p[i] += 0.5 * dt * f[i];
    if (t % (steps / 20) == 0) {
      fprintf(out, "FRAME %ld %d %.6f %.6f\n", t, n, L, energy / n);
      for (int i = 0; i < n; i++) fprintf(out, "%.4f %.4f %.4f\n", wrap(x[3 * i]), wrap(x[3 * i + 1]), wrap(x[3 * i + 2]));
      fflush(out);
    }
  }
}
