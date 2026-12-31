"""Rebuild the transparent typeset math. The included eq/ files are sufficient to render."""

import subprocess as sp
from pathlib import Path
from tempfile import TemporaryDirectory
from PIL import Image

formulas = {
    "det": r"\det[H(u)-L(u)I]>0",
    "levels": r"n_-(H-LI)",
    "shift": r"A(u)=H(u)-L(u)I",
    "phase": r"D(q)=\sum_R A_R\,e^{-2\pi i\, q\cdot(R-R_{\mathrm{src}})}",
    "count": r"n_-(D(q)-\tau I)",
    "schur": r"n_-(C)+n_-(A-BC^{-1}B^*)",
    "site": r"0\preceq\gamma\preceq I,\qquad\mathrm{tr}\,\gamma=3",
    "violate": r"E_0(u)<\mathcal M_u(\gamma)",
    "r": r"r_i=\tfrac38,\qquad B=0",
    "minimum": r"\min_{\gamma}\mathcal M_u(\gamma)=\tfrac98(1+u)-3c",
    "const": r"c=(1+\sqrt{17})/4",
    "a": r"2c\,|q-p/c|^2",
    "b": r"(1-w)\,|p|^2",
    "m": r"(2c-w)\,|m|^2",
    "n": r"2c\,|n|^2",
    "root": r"\sqrt\gamma=\sqrt{\frac{3}{8(1+c^2)}}\,\bigoplus_{k=1}^4\begin{pmatrix}c&1\\1&c\end{pmatrix}",
    "null": r"m=n=0,\quad p=cq,\quad w=1",
    "sat": r"\rho_i=\gamma_{ii}=r_i=\tfrac38",
    "scale": r"S=A(0)^{-1/2},\quad A(0)\succ0",
    "pencil": r"SA(u)S=I+uK",
    "star": r"0.808240087239 < u_\star < 0.808240087240",
    "gap": r"2(\mathcal M_u-L)=\langle s,(P-tI)s\rangle+(\rho-r)^\top W(\rho-r)",
    "pair": r"t=2v-2c,\quad v=\tfrac34(1+u)",
    "gap1": r"2c|q-p/c|^2+(1-w)|p|^2+(2c-w)|m|^2+2c|n|^2",
    "F": r"s=\sqrt{\frac{3}{8(1+c^2)}}\begin{pmatrix}c&1\\1&c\end{pmatrix}\otimes F",
    "spin": r"Q=\frac{1}{\sqrt{65}}\begin{pmatrix}8&1\\1&8\end{pmatrix}",
    "delta": r"\mathcal M_u(\gamma_{\rm row})-L(u)=\frac{3c^2(1-u)}{130(1+c^2)}",
    "bridge": r"4(F+J)=8\mathcal M_u(s^2)",
    "gauge": r"\sum_{\rm cycle}R_{ij}=(-1,0,0)",
}
out = Path(__file__).resolve().parent / "eq"
out.mkdir(exist_ok=True)
with TemporaryDirectory() as tmp:
    path = Path(tmp)
    doc = r"""\documentclass{article}
\usepackage{xcolor,amsmath,amssymb}
\pdfpagewidth=9in\pdfpageheight=1.5in
\setlength{\textwidth}{8.4in}\setlength{\textheight}{1.5in}
\setlength{\hoffset}{-0.8in}\setlength{\voffset}{-1.45in}
\pagestyle{empty}
\begin{document}
"""
    for k, v in formulas.items():
        col = (
            "2E3A87"
            if k in ["pencil", "L", "eq", "gln", "cycle", "schur", "star", "goal"]
            else "16171D"
        )
        doc += (
            r"\color[HTML]{"
            + col
            + r"}\vspace*{15pt}\par\noindent$\displaystyle "
            + v
            + r"$\newpage"
            + "\n"
        )
    (path / "eq.tex").write_text(doc + r"\end{document}")
    sp.run(["pdflatex", "-halt-on-error", "-interaction=batchmode", "eq.tex"], cwd=tmp, check=True)
    sp.run(["pdftocairo", "-png", "-transp", "-r", "480", "eq.pdf", "page"], cwd=tmp, check=True)
    for k, p in zip(formulas, sorted(path.glob("page-*.png")), strict=True):
        im = Image.open(p)
        x, y, u, v = im.getbbox()
        assert x > 0 and y > 0 and u < im.width - 1 and v < im.height - 1
        im.crop((x - 2, y - 2, u + 2, v + 2)).save(out / (k + ".png"))
        print(k, u - x, v - y)
