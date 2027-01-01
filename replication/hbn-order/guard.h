#include <cstdint>
#include <cstring>

// Neighbor coverage is dynamic. Forces may use the fixed three-bond kernel
// only if the list certifies that no other atom enters an outer cutoff.
// Periodic dimensions x, y. The z coordinate is free.
struct Guard {
    struct Pair {
        int i, j;
        double dx, dy;
    };
    struct XY {
        double x, y;
    };
    static constexpr double skin = 1.20;
    static constexpr double eps = 1.e-8;
    vector<Pair> like, unlike;
    vector<Vec> ref;
    double minLike2 = 1.e10, minUnlike2 = 1.e10;
    int builds = 0;
    static bool finite_number(double x) {
        uint64_t u;
        static_assert(sizeof(u) == sizeof(x));
        memcpy(&u, &x, sizeof(u));
        return ((u >> 52) & 2047u) != 2047u;
    }
    static double wrap(double x, double length) {
        double t = x - floor(x / length) * length;
        if (t >= length)
            return 0;
        if (t < 0)
            return t + length;
        return t;
    }
    static double mic(double x, double length) {
        if (x > length / 2)
            return x - length;
        if (x < -length / 2)
            return x + length;
        return x;
    }

    void build(const vector<Vec> &q, const vector<array<int, 3>> &adj, int nx, int ny, double a) {
        const int n = 2 * nx * ny;
        const double lx = nx * a, ly = ny * a * sqrt(3.) / 2;
        const double radius = 2.1 + skin + eps;
        const int bx = int(lx / radius), by = int(ly / radius);
        if (bx < 3 || by < 3 || n != int(q.size()))
            throw runtime_error("box/list size");
        like.clear();
        unlike.clear();
        ref = q;
        vector<XY> pos(n);
        vector<int> head(bx * by, -1), next(n, -1);
        for (int i = 0; i < n; ++i) {
            int u = i % nx, v = (i / nx) % ny, s = i / (n / 2);
            const double x = wrap((u - .5 * v) * a + q[i].x, lx);
            const double y = wrap(v * sqrt(3.) * a / 2 + s * a / sqrt(3.) + q[i].y, ly);
            pos[i] = {x, y};
            const int ix = min(bx - 1, int(bx * x / lx)), iy = min(by - 1, int(by * y / ly));
            const int b = iy * bx + ix;
            // Each pair is visited at most once because we only walk
            // bins already populated by preceding indices.
            for (int yb = iy - 1; yb <= iy + 1; ++yb) {
                const int row = ((yb + by) % by) * bx;
                for (int xb = ix - 1; xb <= ix + 1; ++xb) {
                    for (int j = head[row + (xb + bx) % bx]; j >= 0; j = next[j]) {
                        if (adj[i][0] == j || adj[i][1] == j || adj[i][2] == j)
                            continue;
                        auto dx = mic(x - pos[j].x, lx), dy = mic(y - pos[j].y, ly);
                        bool same = j / (n / 2) == s;
                        const double cutoff = (same ? 2.1 : 2.) + skin + eps;
                        if (dx * dx + dy * dy <= cutoff * cutoff) {
                            // The cached image is the only one that can
                            // reach the physical cutoff before a rebuild.
                            (same ? like : unlike)
                                .push_back({i, j, dx - (q[i].x - q[j].x), dy - (q[i].y - q[j].y)});
                        }
                    }
                }
            }
            next[i] = head[b];
            head[b] = i;
        }
        ++builds;
    }

    static double nearest(const vector<Pair> &pairs, const vector<Vec> &q) {
        double d2 = 1.e10;
        for (const auto &p : pairs) {
            Vec d = q[p.i] - q[p.j];
            d.x += p.dx;
            d.y += p.dy;
            d2 = min(d2, d.sq());
        }
        return d2;
    }

    void verify(const vector<Vec> &q, const vector<array<int, 3>> &adj, int nx, int ny, double a) {
        if (ref.empty())
            ref = q;
        double motion2 = 0;
        for (size_t i = 0; i < q.size(); ++i) {
            const auto &u = q[i];
            if (!finite_number(u.x) || !finite_number(u.y) || !finite_number(u.z) ||
                abs(u.x) > 1.e5 || abs(u.y) > 1.e5 || abs(u.z) > 1.e5)
                throw runtime_error("invalid displacement");
            const auto d = u - ref[i];
            motion2 = max(motion2, d.x * d.x + d.y * d.y);
        }
        if (!builds || motion2 >= .25 * (skin - eps) * (skin - eps))
            build(q, adj, nx, ny, a);
        minLike2 = min(minLike2, nearest(like, q));
        minUnlike2 = min(minUnlike2, nearest(unlike, q));
        if (minLike2 <= (2.1 + eps) * (2.1 + eps) || minUnlike2 <= (2. + eps) * (2. + eps)) {
            cerr << "nonbonded distance A, same " << sqrt(minLike2) << " other " << sqrt(minUnlike2)
                 << endl;
            throw runtime_error("outer cutoff");
        }
    }
};
