# Production record

[Watch Where the count changes](../Count.mp4) · [Read the transcript](transcript.md) · [Download captions](Count.srt) · [Technical note](../brief.pdf)

Lupine Science prepared this correspondence for technical review. The film addresses Sinan Gökmen directly. A synthetic studio narrator reads the script. Neither Gökmen nor Alex Welcing supplied a voice recording. The narration and original instrumental score were generated with OpenAI Sound and edited into a stereo mix. The account of Lupine’s origin and Alex’s perspective in the research note paraphrases [the launch essay](https://lupine.science/articles/why-lupine-science/) and [his retrospective](https://github.com/alexwelcing/lupine-rhizo/blob/253a461e39fb82b5a3191298799ef0fd2ddc25b2/docs/research_evolution_2026_05_05.md#L7-L32).

## Render the film

From this folder, use a clean Python 3.12 environment with FFmpeg 7 (libx264, AAC) and DejaVu Sans installed. The renderer uses the bundled Newsreader and IBM Plex Mono faces, with DejaVu Sans for unsupported symbols. Existing artwork and mathematical notation are included. For a quick inspection run the first two commands. Full rendering streams the frames into FFmpeg.

```sh
python -m pip install -r requirements.txt
python -B film.py --frames 11 18 38 58 78 91 96 113 117
python -B film.py --out Rebuilt.mp4
```

The master is 120 seconds, 1,920 × 1,080, 24 frames per second. Audio targets −16 LUFS. The edit list uses six 20-second chapters. The renderer copies the final audio from the adjacent distributed film. To substitute a recording, use `--audio new.m4a` with 120 seconds of stereo AAC. Use `--clean` to omit open captions. The script writes Count.srt on a full render and stills to stills/ for sampled frames. New output files are outside the evidence manifest. Work in a copy if changing any inputs.

## Reconstruct the figures

Run the scientific replay first from the enclosing folder. In the same numerical environment use `python -B media/models.py .` to recreate the signed squared frequencies, adaptive boxes and periodic pore cutout from the underlying records. It checks the manifest before replacing models.json. The thin count-one strips in the film come from the actual accepted boxes. `levels.py` reconstructs the spectrum with adjacent hopping partners. The displayed matrix sparsity and integer decisions use the independent spin-first implementation in `energy/crosscheck.py`.

From the research folder run `python -B media/make_lab.py --check` to compare embedded values with direct spectra, framework results and pivot traces. Append `--check-js` to run the interactive calculation tests with Node.js. Without `--check` the script replaces the embedded records. The standalone figures read those records directly. No server or external dependencies are required for viewing the extracted package.

## Rebuild the printed note

From this folder run `python -B plates.py` using the rendering environment to redraw the cover and cage. For typesetting, install ReportLab 4.4.9 alongside NumPy and Pillow, then run `python -B paper.py`. This replaces ../brief.pdf. `formulas.py` regenerates eq/ with pdfLaTeX, amsmath, amssymb, xcolor and pdftocairo. Inkscape exported assets/mark.png at a width of 512 pixels from the accompanying SVG. See [typography and source notices](assets/SOURCES.md).

## Attribution

The simulation inputs, rules, and principal sources are described in [sources.md](../sources.md). IRMOF-1 geometry follows RASPA2 and retains [its notice](../framework/LICENSE-RASPA2). Lupine Science’s first-party [code](assets/LICENSE), [data](assets/LICENSE-DATA.md) and [content](assets/LICENSE-CONTENT.md) have separate terms. Third-party sources retain their own terms.
