# Bounded offline research loop

This ports the round controller in [OpenStriker](https://github.com/Toolbloxindex/OpenStriker/tree/7c0726b8adb92a072ceff1a818054b1e561969bd)
to C++23 for [FTLC](https://github.com/rysana-os/ftlc). The native process
decides when to request a round, check a candidate, retry with feedback or
stop. Python 3.11+ handles local POSIX processes, JSON and file I/O.
See the [upstream MIT notice](LICENSE.OpenStriker).

Use a verified materials question, a separate private workspace outside Git
and **trusted offline adapters**. This runner does not sandbox commands.
They inherit your permissions and environment. No adapter command comes
from a checkpoint, question or model response.

```sh
ftlc -o ../research-loop tools/openstriker/loop/loop.cpp
python3 -I tools/openstriker/loop/run.py --controller ../research-loop \
  --question ../battery-inputs/question.txt --workspace ../battery-work \
  --max-rounds 2 --seconds 30 --agent ../propose.py --verify ../check.py
```

The adapter and checker must be separate files outside the workspace. Use
executables or single Python scripts (launched with `-I`). The agent reads
a UTF-8 prompt from stdin and returns one JSON object of at most 32 KiB.
Choose `continue`, `candidate` or `blocked` and a nonempty handoff of at most
4,000 characters. For example, a missing spin-resolved reference could yield

```json
{"status":"blocked","handoff":"Missing spin-orbit reference. Preserve the abstention."}
```

Each invocation locks the workspace and resumes under a total round cap.
A changed question needs a fresh workspace. Inspect `.research/CURRENT.md`
and `.research/round-*.json`. A candidate stops pending review unless you
supply a checker. The checker reads artifacts in the workspace. Exit 0
records a pass, 1 rejects and returns up to 600 characters of feedback
while rounds remain. Other exits or timeouts abort the run. Checkers
run again on resume because the artifacts may have changed. A passing
`.research/verification.json` records only the local check for that round.
Scientific claims still require independent replay and the existing Rhizo
evidence gates. The loop never changes the registry or schedules a job.

Run the offline tests with FTLC 0.4.28 on Linux. Set `FTLC` to the compiler
path if necessary. The second command also compares pinned questions and
round reports with the upstream scripted demo.

```sh
python3 -I tools/openstriker/loop/test_loop.py -v
OPENSTRIKER=../OpenStriker python3 -I tools/openstriker/loop/test_loop.py -v
```
