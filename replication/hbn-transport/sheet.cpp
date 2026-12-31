// Specialized, fixed-topology Tersoff dynamics for a defect-free hBN sheet.
// Energy eV, distances Angstrom, masses u. No force cutoff lies in the sampled range.
// Compile without external numerical dependencies. See REPLAY.md.
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <iostream>
#include <iomanip>
#include <random>
#include <stdexcept>
#include <vector>
using namespace std;
constexpr double kb = 8.617333262145e-5;
constexpr double aft =
    1e-5 * sqrt(1.602176634e-19 / 1.66053906660e-27); // fs times this gives internal time
constexpr int W = 32;
struct Vec {
    double x = 0, y = 0, z = 0;
    Vec operator+(Vec u) const { return {x + u.x, y + u.y, z + u.z}; }
    Vec operator-(Vec u) const { return {x - u.x, y - u.y, z - u.z}; }
    Vec operator*(double f) const { return {x * f, y * f, z * f}; }
    double dot(Vec u) const { return x * u.x + y * u.y + z * u.z; }
    double sq() const { return dot(*this); }
};
struct Batch {
    alignas(64) Vec d[3][W], g[3][W];
    alignas(64) double e[W];
};
constexpr double betav = 1.25724e-7, n = .72751, d2 = 4.3484 * 4.3484;
constexpr double gd = betav * 25000. * 25000. / d2;
// Directed site energy U_i = 1/2 sum_j [V_R - b_ij |V_A|].
// Three angular terms, each shared by two outgoing bonds.
void kernel(Batch &b) {
    alignas(64) Vec u[3][W];
    alignas(64) double radial[3][W];
    alignas(64) double inv[3][W], r[3][W], c[3][W], g[3][W], dg[3][W], p[3][W];
    for (int j = 0; j < 3; j++) {
#pragma omp simd
        for (int i = 0; i < W; i++) {
            r[j][i] = sqrt(b.d[j][i].sq());
            inv[j][i] = 1 / r[j][i];
            u[j][i] = b.d[j][i] * inv[j][i];
        }
    }
    for (int j = 0; j < 3; j++) {
        int k = (j + 1) % 3;
#pragma omp simd
        for (int i = 0; i < W; i++) {
            c[j][i] = u[j][i].dot(u[k][i]);
            double v = c[j][i] + .89, t = 1 / (d2 + v * v);
            g[j][i] = betav + gd * v * v * t;
            dg[j][i] = 2 * gd * d2 * v * t * t;
        }
    }
    for (int j = 0; j < 3; j++) {
        int l = (j + 2) % 3;
#pragma omp simd
        for (int i = 0; i < W; i++) {
            double z = g[j][i] + g[l][i], t = pow(z, n);
            double a = 690 * exp(-3.568 * r[j][i]);
            double h = 170 * exp(-2.199 * r[j][i]) * pow(1 + t, -.5 / n);
            b.e[i] = (j ? b.e[i] : 0.) + a - h;
            radial[j][i] = 2.199 * h - 3.568 * a;
            p[j][i] = .5 * h * t / ((1 + t) * z);
        }
    }
    for (int j = 0; j < 3; j++) {
#pragma omp simd
        for (int i = 0; i < W; i++)
            b.g[j][i] = u[j][i] * radial[j][i];
    }
    for (int j = 0; j < 3; j++) {
        int k = (j + 1) % 3;
#pragma omp simd
        for (int i = 0; i < W; i++) {
            double a = (p[j][i] + p[k][i]) * dg[j][i];
            b.g[j][i] = b.g[j][i] + (u[k][i] - u[j][i] * c[j][i]) * (a * inv[j][i]);
            b.g[k][i] = b.g[k][i] + (u[j][i] - u[k][i] * c[j][i]) * (a * inv[k][i]);
        }
    }
}
struct Sheet {
    int nx, ny, N;
    double a;
    vector<Vec> q, v, f;
    vector<array<int, 3>> adj;
    vector<double> m, im;
    vector<int> col, bath;
    Vec edge[3];
    double hess[9][9] = {};
    double distMax = 0, bondMax = 0, minD2 = 1e10;
    // Columns roll by ny/2 at a vertical wrap, giving rectangular periods.
    int id(int i, int j, int sub) const {
        while (j < 0) {
            j += ny;
            i += ny / 2;
        }
        while (j >= ny) {
            j -= ny;
            i -= ny / 2;
        }
        return sub * (N / 2) + j * nx + (i % nx + nx) % nx;
    }
    Sheet(int w, int y, double cell, int width)
        : nx(w), ny(y), N(2 * w * y), a(cell), q(N), v(N), f(N), adj(N), m(N), im(N), col(N),
          bath(N) {
        if (nx % 8 || ny % 8 || nx < 8 || ny < 8 || width < 1 || width * 2 >= nx)
            throw runtime_error("geometry");
        double r = a / sqrt(3.);
        edge[0] = {0, r, 0};
        edge[1] = {a / 2, -r / 2, 0};
        edge[2] = {-a / 2, -r / 2, 0};
        for (int j = 0; j < ny; j++)
            for (int i = 0; i < nx; i++)
                for (int s = 0; s < 2; s++) {
                    int z = id(i, j, s), t = 1 - 2 * s;
                    adj[z] = {id(i, j, 1 - s), id(i, j - t, 1 - s), id(i - t, j - t, 1 - s)};
                    int c = ((2 * i - j + width) % (2 * nx) + 2 * nx) % (2 * nx);
                    col[z] = c / 2;
                    bath[z] = c < 2 * width ? 1 : (c >= nx && c < nx + 2 * width ? -1 : 0);
                }
        for (int i = 0; i < N; i++)
            for (int j = 0; j < 3; j++)
                if (adj[adj[i][j]][j] != i)
                    throw runtime_error("connectivity");
        Batch b;
        constexpr double h = 1e-5;
        for (int i = 0; i < W; i++)
            for (int j = 0; j < 3; j++) {
                b.d[j][i] = edge[j];
                if (i < 18 && i / 6 == j) {
                    double t = i % 2 ? -h : h;
                    b.d[j][i] = b.d[j][i] + Vec{(i / 2) % 3 == 0 ? t : 0, (i / 2) % 3 == 1 ? t : 0,
                                                (i / 2) % 3 == 2 ? t : 0};
                }
            }
        kernel(b);
        for (int k = 0; k < 9; k++)
            for (int j = 0; j < 3; j++) {
                auto diff = (b.g[j][2 * k] - b.g[j][2 * k + 1]) * (.5 / h);
                hess[3 * j][k] = diff.x;
                hess[3 * j + 1][k] = diff.y;
                hess[3 * j + 2][k] = diff.z;
            }
        for (int j = 0; j < 9; j++)
            for (int k = 0; k < j; k++) {
                if (abs(hess[j][k] - hess[k][j]) > 1e-6)
                    throw runtime_error("Hessian");
                hess[k][j] = hess[j][k] = .5 * (hess[j][k] + hess[k][j]);
            }
    }
    double forces(bool linear, bool observe) {
        fill(f.begin(), f.end(), Vec{});
        double e = 0;
        for (int base = 0; base < N; base += W) {
            Batch b;
            double sign = base < N / 2 ? 1. : -1.;
            for (int j = 0; j < 3; j++) {
                Vec u = edge[j] * sign;
                for (int k = 0; k < W; k++) {
                    int i = k + base;
                    auto delta = q[adj[i][j]] - q[i];
                    b.d[j][k] = linear ? delta : delta + u;
                    distMax = max(distMax, delta.sq());
                    bondMax = max(bondMax, (delta + u).sq());
                }
            }
            if (!linear)
                kernel(b);
            else {
                for (int k = 0; k < W; k++) {
                    double a9[9], g9[9] = {};
                    for (int j = 0; j < 3; j++) {
                        auto r = b.d[j][k];
                        a9[3 * j] = r.x;
                        a9[3 * j + 1] = r.y;
                        a9[3 * j + 2] = r.z;
                    }
                    b.e[k] = 0;
                    for (int j = 0; j < 9; j++) {
                        for (int h = 0; h < 9; h++)
                            g9[j] += hess[j][h] * a9[h];
                        b.e[k] += .5 * g9[j] * a9[j];
                    }
                    for (int j = 0; j < 3; j++)
                        b.g[j][k] = {g9[3 * j], g9[3 * j + 1], g9[3 * j + 2]};
                }
            }
            for (int k = 0; k < W; k++) {
                int i = k + base;
                e += b.e[k];
                for (int j = 0; j < 3; j++) {
                    int vj = adj[i][j];
                    auto r = b.g[j][k];
                    f[i] = f[i] + r;
                    f[vj] = f[vj] - r;
                }
            }
        }
        // In-plane radial bound, independent of absolute COM drift. If 2*R
        // cannot exclude a second neighbor, check those distances explicitly.
        // Distance to a nonbonded unlike site starts at 2*a/sqrt(3).
        Vec center;
        for (auto pos : q)
            center = center + pos;
        center = center * (1. / N);
        double radius2 = 0;
        for (auto pos : q) {
            auto d = pos - center;
            radius2 = max(radius2, d.x * d.x + d.y * d.y);
        }
        if (!linear && sqrt(radius2) >= a / sqrt(3.) - 1)
            throw runtime_error("nonlocal bound");
        if (observe || (!linear && sqrt(radius2) >= .5 * (a - 2.1))) {
            // Next neighbors. The bound alone covers all more distant sites.
            for (int i = 0; i < N / 2; i++)
                for (int j = 0; j < 3; j++)
                    for (int k = 0; k < 3; k++)
                        if (j != k) {
                            int other = adj[adj[i][j]][k];
                            for (int offset : {0, N / 2}) {
                                auto d = q[other + offset] - q[i + offset] + (edge[j] - edge[k]);
                                minD2 = min(minD2, d.sq());
                            }
                        }
        }
        if (!linear && (bondMax >= 1.9 * 1.9 || minD2 <= 2.1 * 2.1))
            throw runtime_error("topology");
        return e;
    }
    double ke() const {
        double k = 0;
        for (int i = 0; i < N; i++)
            k += m[i] * v[i].sq();
        return k * .5;
    }
};
int main(int argc, char **argv) {
    if (argc != 13) {
        cerr << "nx ny a width dt_fs damping_fs T_h T_c seed steps_per_block blocks linear\n";
        return 2;
    }
    Sheet s(atoi(argv[1]), atoi(argv[2]), atof(argv[3]), atoi(argv[4]));
    double dt = atof(argv[5]) * aft, tau = atof(argv[6]), th = atof(argv[7]), tc = atof(argv[8]);
    int seed = atoi(argv[9]), steps = atoi(argv[10]), blocks = atoi(argv[11]);
    bool linear = atoi(argv[12]);
    mt19937_64 rng(seed);
    normal_distribution<double> dist;
    auto noise = [&]() { return Vec{dist(rng), dist(rng), dist(rng)}; };
    cout << setprecision(14);
    int N = s.N;
    if (!blocks) {
        for (auto &u : s.q)
            if (!(cin >> u.x >> u.y >> u.z))
                throw runtime_error("missing positions");
        cout << s.forces(linear, true) << "\n";
        for (auto &u : s.f)
            cout << u.x << " " << u.y << " " << u.z << "\n";
        return 0;
    }
    for (int i = 0; i < N; i++) {
        if (!(cin >> s.m[i]) || s.m[i] < 10 || s.m[i] > 15)
            throw runtime_error("bad mass");
        s.im[i] = 1 / s.m[i];
    }
    double mean = .5 * (th + tc);
    Vec p;
    double total = 0;
    vector<int> strip;
    for (int i = 0; i < N; i++) {
        s.v[i] = noise() * sqrt(kb * mean * s.im[i]);
        p = p + s.v[i] * s.m[i];
        total += s.m[i];
        if (s.bath[i])
            strip.push_back(i);
    }
    for (auto &u : s.v)
        u = u - p * (1 / total);
    double scale = sqrt((3 * N - 3) * kb * mean / (2 * s.ke()));
    for (auto &u : s.v)
        u = u * scale;
    double pe = s.forces(linear, true), energy = pe + s.ke();
    int nwidth = atoi(argv[4]);
    if (int(strip.size()) != 4 * nwidth * s.ny)
        throw runtime_error("strip");
    // Start with both reservoirs at the common temperature, then apply the drive.
    // Equal temperatures throughout if th=tc. BAOAB with exact bath step.
    for (int block = 0; block < blocks; block++) {
        bool eq = (block < 2);
        double alpha = exp(-atof(argv[5]) / tau);
        vector<double> variance(N), profile(s.nx);
        for (int i : strip) {
            double t = eq ? mean : (s.bath[i] > 0 ? th : tc);
            variance[i] = sqrt((1 - alpha * alpha) * kb * t * s.im[i]);
        }
        double dh = 0, dc = 0;
        int nobs = 0;
        for (int step = 0; step < steps; step++) {
            for (int i = 0; i < N; i++) {
                s.v[i] = s.v[i] + s.f[i] * (.5 * dt * s.im[i]);
                s.q[i] = s.q[i] + s.v[i] * dt;
            }
            for (int i : strip) {
                auto old = s.v[i], now = old * alpha + noise() * variance[i];
                s.v[i] = now;
                s.q[i] = s.q[i] + (now - old) * (.5 * dt);
                double heat = .5 * s.m[i] * (now.sq() - old.sq());
                if (s.bath[i] > 0)
                    dh += heat;
                else
                    dc += heat;
            }
            pe = s.forces(linear, step % 10 == 0);
            for (int i = 0; i < N; i++)
                s.v[i] = s.v[i] + s.f[i] * (.5 * dt * s.im[i]);
            if (step % 10 == 0) {
                for (int i = 0; i < N; i++)
                    profile[s.col[i]] += s.v[i].sq() * s.m[i];
                nobs++;
            }
        }
        double value = pe + s.ke();
        if (!(abs(value) < 1e7) || abs(value - energy - dh - dc) > 2.)
            throw runtime_error("balance");
        cout << block << " " << dh << " " << dc << " " << value - energy << " " << sqrt(s.distMax)
             << " " << sqrt(s.bondMax) << " " << sqrt(s.minD2);
        for (auto t : profile)
            cout << " " << t / (nobs * 2 * s.ny * 3 * kb);
        cout << endl;
        energy = value;
    }
}
