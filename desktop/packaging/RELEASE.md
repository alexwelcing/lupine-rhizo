## Lupine 1.2.0 · Periodic Modes

Can a crystal with small residual forces still have a downhill direction? Open **Periodic Modes** in Lupine Desktop or the WebAssembly app to inspect 102 archived alloy structures. The example starts with AgCu. It runs locally without a GPU or simulation package.

1. On the **2³** grid the lowest sampled signed frequency is +1.318 THz.
2. Select **4³**. The minimum falls to −0.316 THz. A negative value represents an imaginary frequency and indicates a possible instability in this model.
3. Try **8³**. The negative mode remains. Choose **Later AgCu** to compare a subsequent structure. Its sampled minimum is +0.157 THz.
4. Save the mode study and reopen it to check the result against the bundled data.

These grids select wavevectors from stored 8³ calculations with the Foiles embedded-atom model. The replay uses recorded frequencies. A positive sampled minimum leaves open the possibility of an instability between grid points. The calculation alone cannot establish the stability of a material in nature.

### Install and verify

Choose Linux x86-64, macOS Universal, or the Windows x64 portable ZIP or installer. macOS builds are ad hoc signed and not notarized. Windows builds are unsigned. The Linux musl archive includes the command-line tools. The WebAssembly archive contains a Worker configuration and its static assets. The standalone HTML file replays the precision study. Use the desktop app or the WebAssembly bundle for Periodic Modes.

Check the downloaded files against SHA256SUMS. For example, on Linux run `sha256sum --check --ignore-missing SHA256SUMS` from the download directory and confirm the chosen archive appears with an OK result. The desktop source ZIP includes the shared Rust crates and PTX manifest.
