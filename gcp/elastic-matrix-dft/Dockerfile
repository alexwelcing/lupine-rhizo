# Build from the repository root:
#   docker build -f gcp/elastic-matrix-dft/Dockerfile -t elastic-matrix-dft .
# Same program, library and system as the references already in the matrix: Quantum ESPRESSO 7.6, libxc 5.2.3, Ubuntu 24.04.
FROM ubuntu:24.04 AS build
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates curl git cmake make pkg-config gcc gfortran libopenmpi-dev libopenblas-dev libfftw3-dev libxc-dev \
    && rm -rf /var/lib/apt/lists/*
ARG QE_COMMIT=9f93ddec427d2b9a45bb72d828c6d324f62fcabd
ARG JOBS=8
RUN git clone --depth 1 --branch qe-7.6 https://gitlab.com/QEF/q-e.git /src \
    && test "$(git -C /src rev-parse HEAD)" = "$QE_COMMIT"
RUN cmake -S /src -B /build -DCMAKE_BUILD_TYPE=Release -DCMAKE_Fortran_COMPILER=mpif90 -DCMAKE_C_COMPILER=mpicc \
      -DQE_ENABLE_LIBXC=ON -DQE_ENABLE_OPENMP=OFF -DQE_FFTW_VENDOR=FFTW3 -DBLA_VENDOR=OpenBLAS \
    && cmake --build /build --target pw -j "$JOBS"
COPY gcp/elastic-matrix-dft/potentials.sha256 /qe/sg15/
RUN cd /qe/sg15 && for e in $(sed 's/.*  //; s/\.upf//' potentials.sha256); do \
      curl -fsSL --retry 5 -o "$e.upf" "http://www.quantum-simulation.org/potentials/sg15_oncv/upf/${e}_ONCV_PBE-1.2.upf" || exit 1; \
    done && sha256sum -c potentials.sha256 && cp /build/bin/pw.x /qe/pw.x

FROM ubuntu:24.04
RUN apt-get update && apt-get install -y --no-install-recommends \
      python3-pip openmpi-bin libopenblas0-pthread libfftw3-double3 libxc9 libgfortran5 \
    && rm -rf /var/lib/apt/lists/* \
    && pip install --no-cache-dir --break-system-packages ase==3.30.0 numpy==2.5.5 spglib==2.8.0
COPY --from=build /qe /qe
COPY python/lupine_distill/response /app/response
COPY gcp/elastic-matrix-dft/run_request.py gcp/elastic-matrix-dft/plan.json /app/
COPY gcp/elastic-matrix-dft/start /app/start
WORKDIR /app
ENV PYTHONUNBUFFERED=1 PYTHONPATH=/app
ENTRYPOINT ["python3", "run_request.py"]
